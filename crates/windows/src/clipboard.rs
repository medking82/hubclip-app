//! The clipboard on Windows, through a window nobody sees.
use crate::picture;
use anyhow::{Context, Error, Result, anyhow, ensure};
use hubclip_core::clipboard::MAX_IMAGE;
use hubclip_core::service::{Board, Copied, Keep};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::{CF_BITMAP, CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ANSWER: Duration = Duration::from_secs(5);
/// Something waits in the queue.
const QUEUED: u32 = WM_APP;

/// What to put there, or None to empty it.
type Job = (Option<Copied>, Option<Sender<Result<()>>>);

/// Puts things on the clipboard from another thread, and waits until they are.
pub struct Setter {
    queue: Sender<Job>,
    window: usize,
}

impl Board for Setter {
    fn set(&self, content: Copied) -> Result<()> {
        let (done, answer) = mpsc::channel();
        self.enqueue((Some(content), Some(done)))?;
        answer
            .recv_timeout(ANSWER)
            .context("the clipboard does not answer")?
    }

    fn offer(&self, content: Copied) -> Result<()> {
        self.enqueue((Some(content), None))
    }

    fn clear(&self) -> Result<()> {
        self.enqueue((None, None))
    }
}

impl Setter {
    fn enqueue(&self, job: Job) -> Result<()> {
        self.queue
            .send(job)
            .ok()
            .context("the clipboard's window is gone")?;
        // SAFETY: a window that is gone only makes this fail.
        unsafe { PostMessageW(self.window as HWND, QUEUED, 0, 0) };
        Ok(())
    }
}

thread_local!(static CHANGED: Cell<bool> = const { Cell::new(false) });

/// Notes a change; it is read outside, where a failure does no harm.
unsafe extern "system" fn on_message(w: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if message == WM_CLIPBOARDUPDATE {
        CHANGED.set(true);
        return 0;
    }
    // SAFETY: the arguments are the ones Windows gave.
    unsafe { DefWindowProcW(w, message, a, b) }
}

struct Formats {
    png: u32,
    /// Its presence asks clipboard tools to look away.
    private: [u32; 2],
    /// Holds 0 for the same purpose.
    recordable: u32,
}

struct Clipboard {
    window: HWND,
    formats: Formats,
    skips_private: Arc<AtomicBool>,
}

/// Calls `reading` before it reads what another program copied, and gives the
/// result what it read. Returns why it ended.
pub fn run<'a>(
    skips_private: Arc<AtomicBool>,
    reading: &dyn Fn() -> Keep<'a>,
    ready: impl FnOnce(Setter),
) -> Error {
    match Clipboard::open(skips_private) {
        Ok(clipboard) => {
            let (queue, jobs) = mpsc::channel();
            ready(Setter {
                queue,
                window: clipboard.window as usize,
            });
            clipboard.serve(&jobs, reading)
        }
        Err(e) => e,
    }
}

impl Clipboard {
    fn open(skips_private: Arc<AtomicBool>) -> Result<Self> {
        let class = wide("HubClipClipboard");
        // SAFETY: the names outlive the calls, and the window is used only on
        // this thread, apart from posting messages to it.
        let window = unsafe {
            let program = GetModuleHandleW(null());
            let mut c: WNDCLASSW = std::mem::zeroed();
            c.lpfnWndProc = Some(on_message);
            c.hInstance = program;
            c.lpszClassName = class.as_ptr();
            RegisterClassW(&c); // Fails if it is there from an earlier run.
            let w = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                program,
                null(),
            );
            ensure!(!w.is_null(), system("making the clipboard's window"));
            w
        };
        let clipboard = Clipboard {
            window,
            formats: Formats {
                png: format("PNG"),
                private: [
                    format("ExcludeClipboardContentFromMonitorProcessing"),
                    format("Clipboard Viewer Ignore"),
                ],
                recordable: format("CanIncludeInClipboardHistory"),
            },
            skips_private,
        };
        // SAFETY: the window is ours and open.
        let watching = unsafe { AddClipboardFormatListener(window) };
        ensure!(watching != 0, system("watching the clipboard"));
        Ok(clipboard)
    }

    fn serve<'a>(&self, jobs: &Receiver<Job>, reading: &dyn Fn() -> Keep<'a>) -> Error {
        loop {
            // SAFETY: `message` is there for the calls to fill in and read.
            unsafe {
                let mut message = std::mem::zeroed();
                if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                    return anyhow!("the clipboard's window ended");
                }
                DispatchMessageW(&message);
            }
            let keep = reading();
            while let Ok((content, done)) = jobs.try_recv() {
                let result = self.write(content);
                if let Some(done) = done {
                    let _ = done.send(result);
                } else if let Err(e) = result {
                    hubclip_core::log!("clipboard: {e:#}");
                }
            }
            if CHANGED.take() {
                match self.read() {
                    Ok(Some(content)) => keep(content),
                    Ok(None) => {}
                    Err(e) => hubclip_core::log!("clipboard: not read: {e:#}"),
                }
            }
        }
    }

    fn read(&self) -> Result<Option<Copied>> {
        let open = Open::new(self.window)?;
        // SAFETY: only asks for the owner, which is this window after `write`.
        if unsafe { GetClipboardOwner() } == self.window {
            return Ok(None);
        }
        // Copied files may also offer their names or a picture.
        if has(CF_HDROP.into()) {
            return Ok(None);
        }
        if self.skips_private.load(Ordering::Relaxed) {
            let f = &self.formats;
            let hidden = has(f.recordable)
                && open
                    .bytes(f.recordable, 4)
                    .is_ok_and(|b| b.starts_with(&[0; 4]));
            if hidden || f.private.into_iter().any(has) {
                return Ok(None);
            }
        }
        if has(CF_UNICODETEXT.into()) {
            let bytes = open.bytes(CF_UNICODETEXT.into(), MAX_IMAGE)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .take_while(|u| *u != 0)
                .collect();
            if !units.is_empty() {
                // The other computers end lines without the \r.
                let text = String::from_utf16_lossy(&units).replace("\r\n", "\n");
                return Ok(Some(Copied::Text(text)));
            }
        }
        // As the program made it, with what shows through.
        if has(self.formats.png)
            && let Ok(png) = open.bytes(self.formats.png, MAX_IMAGE)
            && png.starts_with(b"\x89PNG")
        {
            return Ok(Some(Copied::Png(png)));
        }
        if has(CF_BITMAP.into()) {
            let (width, height, pixels) = open.bitmap()?;
            drop(open); // Others may use it while this is packed.
            return Ok(Some(Copied::Png(picture::to_png(width, height, &pixels)?)));
        }
        Ok(None)
    }

    fn write(&self, content: Option<Copied>) -> Result<()> {
        let parts: Vec<(u32, Vec<u8>)> = match content {
            None => vec![],
            Some(Copied::Text(t)) => {
                let t = t.replace("\r\n", "\n").replace('\n', "\r\n");
                let units = t.encode_utf16().chain([0]);
                vec![(
                    CF_UNICODETEXT.into(),
                    units.flat_map(u16::to_le_bytes).collect(),
                )]
            }
            Some(Copied::Png(png)) => {
                let dib = picture::to_dib(&png)?;
                vec![(self.formats.png, png), (CF_DIB.into(), dib)]
            }
        };
        let _open = Open::new(self.window)?;
        // SAFETY: the clipboard is open. It takes over each block it accepts.
        unsafe {
            ensure!(EmptyClipboard() != 0, system("emptying the clipboard"));
            for (format, bytes) in parts {
                let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                ensure!(!block.is_null(), system("making room for a copy"));
                let to = GlobalLock(block);
                if !to.is_null() {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
                    GlobalUnlock(block);
                }
                if to.is_null() || SetClipboardData(format, block as HANDLE).is_null() {
                    let error = system("filling the clipboard");
                    GlobalFree(block);
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: made by this thread; nothing uses it after this.
        unsafe { DestroyWindow(self.window) };
    }
}

/// The clipboard while it is open, which keeps every other program out.
struct Open;

impl Open {
    fn new(window: HWND) -> Result<Self> {
        for _ in 0..25 {
            // SAFETY: the window is open.
            if unsafe { OpenClipboard(window) } != 0 {
                return Ok(Open);
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(system("another program keeps the clipboard"))
    }

    fn bytes(&self, format: u32, limit: usize) -> Result<Vec<u8>> {
        // SAFETY: the block belongs to the clipboard, which stays open; it is
        // locked while copied and no longer than its own size.
        unsafe {
            let block = GetClipboardData(format);
            ensure!(!block.is_null(), system("reading the clipboard"));
            let size = GlobalSize(block);
            ensure!(size <= limit, "too large");
            let from = GlobalLock(block);
            ensure!(!from.is_null(), system("reading the clipboard"));
            let bytes = std::slice::from_raw_parts(from.cast::<u8>(), size).to_vec();
            GlobalUnlock(block);
            Ok(bytes)
        }
    }

    /// Width, height and pixels as `picture::to_png` takes them. Windows turns
    /// every other kind of bitmap into this one.
    fn bitmap(&self) -> Result<(u32, u32, Vec<u8>)> {
        // SAFETY: the bitmap belongs to the open clipboard, and `pixels` has
        // room for as many rows as asked for.
        unsafe {
            let handle = GetClipboardData(CF_BITMAP.into());
            ensure!(!handle.is_null(), system("reading the picture"));
            let mut about: BITMAP = std::mem::zeroed();
            let size = size_of::<BITMAP>() as i32;
            ensure!(
                GetObjectW(handle, size, (&raw mut about).cast()) != 0,
                "not a picture"
            );
            let (width, height) = (about.bmWidth, about.bmHeight.abs());
            ensure!(width > 0 && height > 0, "an empty picture");
            let room = width as usize * height as usize * 4;
            ensure!(room <= 1 << 30, "too large");
            let mut pixels = vec![0u8; room];
            let mut wanted: BITMAPINFO = std::mem::zeroed();
            wanted.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            wanted.bmiHeader.biWidth = width;
            wanted.bmiHeader.biHeight = -height; // From the top down.
            wanted.bmiHeader.biPlanes = 1;
            wanted.bmiHeader.biBitCount = 32;
            wanted.bmiHeader.biCompression = BI_RGB;
            let screen = GetDC(null_mut());
            let rows = GetDIBits(
                screen,
                handle as HBITMAP,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut wanted,
                DIB_RGB_COLORS,
            );
            ReleaseDC(null_mut(), screen);
            ensure!(rows == height, "the picture could not be read");
            Ok((width as u32, height as u32, pixels))
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened it.
        unsafe { CloseClipboard() };
    }
}

fn has(format: u32) -> bool {
    // SAFETY: only asks.
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

fn format(name: &str) -> u32 {
    // SAFETY: the name outlives the call.
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn system(what: &'static str) -> Error {
    Error::from(std::io::Error::last_os_error()).context(what)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::RecvTimeoutError;
    use windows_sys::Win32::System::StationsAndDesktops::*;

    /// Moves this process to a window station of its own. Each has its own
    /// clipboard, so the one of the desktop stays as it is.
    fn leave_the_desktop() {
        const ALL: u32 = 0x000F_037F;
        // SAFETY: nothing in this process has a window yet.
        unsafe {
            let station = CreateWindowStationW(null(), 0, ALL, null());
            assert!(!station.is_null(), "{}", system("station"));
            assert!(SetProcessWindowStation(station) != 0);
            let desktop = CreateDesktopW(
                wide("hubclip").as_ptr(),
                null(),
                null(),
                0,
                0x1000_0000, // Everything.
                null(),
            );
            assert!(!desktop.is_null(), "{}", system("desktop"));
        }
    }

    fn start(name: &'static str, seen: &Sender<(&'static str, Copied)>) -> Setter {
        let (tx, rx) = mpsc::channel();
        let seen = seen.clone();
        thread::spawn(move || {
            let reading = || -> Keep { Box::new(|c| seen.send((name, c)).unwrap()) };
            let skip = Arc::new(AtomicBool::new(true));
            panic!("{:#}", run(skip, &reading, |s| tx.send(s).unwrap()));
        });
        rx.recv_timeout(ANSWER).expect("it starts")
    }

    #[test]
    fn hands_content_to_another_program_whole() {
        leave_the_desktop();
        let (tx, rx) = mpsc::channel();
        let (a, b) = (start("a", &tx), start("b", &tx));
        let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let quiet = || {
            let end = rx.recv_timeout(Duration::from_millis(300));
            assert!(matches!(end, Err(RecvTimeoutError::Timeout)));
        };

        a.set(Copied::Text("会议 3 点\n第二行 🎧".into())).unwrap();
        assert!(matches!(next(), ("b", Copied::Text(t)) if t == "会议 3 点\n第二行 🎧"));
        quiet(); // Neither records what it put there itself.

        let pixels: Vec<u8> = (0..640 * 360 * 4).map(|i| (i % 251) as u8).collect();
        let png = picture::to_png(640, 360, &pixels).unwrap();
        b.set(Copied::Png(png.clone())).unwrap();
        assert!(matches!(next(), ("a", Copied::Png(p)) if p == png));
        quiet();

        // A program that knows only bitmaps, such as an old screenshot tool.
        put(&[(CF_DIB.into(), picture::to_dib(&png).unwrap())]);
        for _ in 0..2 {
            let (_, Copied::Png(p)) = next() else {
                panic!("not a picture")
            };
            assert_eq!(picture::to_dib(&p).unwrap(), picture::to_dib(&png).unwrap());
        }

        let text = |t: &str| {
            let bytes = wide(t).into_iter().flat_map(u16::to_le_bytes).collect();
            (CF_UNICODETEXT.into(), bytes)
        };
        put(&[
            text("password"),
            (format("Clipboard Viewer Ignore"), vec![1]),
        ]);
        put(&[
            text("password"),
            (format("CanIncludeInClipboardHistory"), vec![0; 4]),
        ]);
        put(&[text("a file"), (CF_HDROP.into(), vec![0; 32])]);
        quiet();
        put(&[
            text("plain"),
            (format("CanIncludeInClipboardHistory"), vec![1, 0, 0, 0]),
        ]);
        assert!(matches!(next().1, Copied::Text(t) if t == "plain"));
    }

    /// Copies as another program would.
    fn put(parts: &[(u32, Vec<u8>)]) {
        // SAFETY: as in `write`.
        unsafe {
            let class = wide("STATIC");
            let w = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            );
            {
                let _open = Open::new(w).unwrap();
                EmptyClipboard();
                for (format, bytes) in parts {
                    let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr(),
                        GlobalLock(block).cast(),
                        bytes.len(),
                    );
                    GlobalUnlock(block);
                    assert!(!SetClipboardData(*format, block as HANDLE).is_null());
                }
            }
            thread::sleep(Duration::from_millis(100));
            DestroyWindow(w);
        }
    }
}
