//! HubClip's core as the Windows app sees it: a few C functions that speak the
//! same JSON as the Linux window.
#![cfg(windows)]
mod clipboard;
mod picture;

use anyhow::{Context, Result};
use hubclip_core::clipboard::Content;
use hubclip_core::local::{Request, State};
use hubclip_core::service::{Service, Status};
use hubclip_core::{Event, config, follow};
use std::ffi::{CStr, CString, c_char};
use std::os::windows::io::IntoRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use std::{env, fs, thread};
use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};

/// More text than this is cut in what the window gets; pasting uses it all.
const SHOWN: usize = 20_000;
const LOG: u64 = 1 << 20;

static APP: OnceLock<(Arc<Service>, Arc<Status>)> = OnceLock::new();

/// Starts everything; it runs until the program ends. `changed` is called from
/// other threads whenever the state may be different. Returns null, or what
/// went wrong, for `hubclip_free`. Call it once.
#[unsafe(no_mangle)]
pub extern "C" fn hubclip_start(changed: extern "C" fn()) -> *mut c_char {
    match start(changed) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => {
            eprintln!("start: {e:#}");
            give(format!("{e:#}"))
        }
    }
}

/// Answers a `Request` with a `Result<State, String>`, both in JSON. May block
/// while the TV answers.
///
/// # Safety
/// `request` must be a string that ends in a null byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hubclip_ask(request: *const c_char) -> *mut c_char {
    // SAFETY: promised by the caller.
    let request = unsafe { CStr::from_ptr(request) };
    let answer = ask(request).map_err(|e| format!("{e:#}"));
    give(serde_json::to_string(&answer).unwrap_or_default())
}

/// Whether one of the windows is open. An update waits until none is.
#[unsafe(no_mangle)]
pub extern "C" fn hubclip_used(open: bool) {
    if let Some((service, _)) = APP.get() {
        service.used(open);
    }
}

/// # Safety
/// `text` must come from one of the functions here, and only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hubclip_free(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: `give` made it, as the caller promises.
        drop(unsafe { CString::from_raw(text) });
    }
}

fn give(text: String) -> *mut c_char {
    CString::new(text.replace('\0', " "))
        .unwrap_or_default()
        .into_raw()
}

fn start(changed: extern "C" fn()) -> Result<()> {
    let base = env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    let folder = PathBuf::from(base).join("HubClip");
    fs::create_dir_all(&folder)?;
    log_to(&folder.join("hubclip.log"))?;

    let config = config::load()?;
    let name = env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
    let service = Service::open(
        folder.join("Clipboard"),
        name,
        config.tv.clone(),
        move || changed(),
    )?;
    let (service, status) = (Arc::new(service), Arc::new(Status::default()));
    APP.set((service.clone(), status.clone()))
        .ok()
        .context("HubClip has already started")?;

    // Each module has its own thread and restarts by itself.
    let watched = service.clone();
    thread::spawn(move || {
        loop {
            let copied = |c| watched.keep(c);
            let error = clipboard::run(watched.skips_private(), &copied, |board| {
                watched.set_board(Box::new(board))
            });
            eprintln!("clipboard: {error:#}; trying again in 5 s");
            thread::sleep(Duration::from_secs(5));
        }
    });
    service.share(&config.clipboard);
    let (updated, seen) = (service.clone(), status.clone());
    thread::spawn(move || updated.update(&seen));
    if config.tv.enabled {
        thread::spawn(move || {
            follow::run(&config, &|event: Event| {
                eprintln!("{event}");
                status.note(&event);
                changed();
            })
        });
    }
    Ok(())
}

fn ask(request: &CStr) -> Result<State> {
    let request: Request = serde_json::from_slice(request.to_bytes())?;
    let (service, status) = APP.get().context("HubClip has not started")?;
    let mut state = service.answer(request, status)?;
    for entry in &mut state.entries {
        if let Content::Text(text) = &mut entry.content {
            text.truncate(text.floor_char_boundary(SHOWN));
        }
    }
    Ok(state)
}

/// A program with a window has nowhere to print, so messages go to a file.
fn log_to(file: &Path) -> Result<()> {
    if fs::metadata(file).is_ok_and(|m| m.len() > LOG) {
        let _ = fs::rename(file, file.with_extension("old.log"));
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    // SAFETY: the handle is never closed, so it stays valid for good.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, log.into_raw_handle()) };
    Ok(())
}
