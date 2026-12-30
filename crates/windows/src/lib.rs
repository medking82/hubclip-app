//! HubClip's core as the Windows app sees it: a few C functions that speak the
//! same JSON as the Linux window.
#![cfg(any(windows, test))]
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod picture;
mod setup;

use anyhow::{Context, Result};
use hubclip_core::clipboard::Content;
use hubclip_core::local::{Answer, Request};
use hubclip_core::service::{Service, Status};
use hubclip_core::setup::View;
use serde_json::Value;
use std::ffi::{CStr, CString, c_char};
use std::sync::{Arc, OnceLock};

/// More text than this is cut in what the window gets; pasting uses it all.
const SHOWN: usize = 20_000;

static APP: OnceLock<(Arc<Service>, Arc<Status>)> = OnceLock::new();

/// Starts everything; it runs until the program ends. `changed` is called from
/// other threads whenever the state may be different. Returns null, or what
/// went wrong, for `hubclip_free`. Call it once.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn hubclip_start(changed: extern "C" fn()) -> *mut c_char {
    match start(changed) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => {
            hubclip_core::log!("start: {e:#}");
            give(format!("{e:#}"))
        }
    }
}

/// Answers a `Request` with a JSON `Result` holding state or a wizard view. May block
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

/// Answers with a made-up wizard view for pictures, even before the core starts.
///
/// # Safety
/// `request` must be a string that ends in a null byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hubclip_example(request: *const c_char) -> *mut c_char {
    // SAFETY: promised by the caller.
    let request = unsafe { CStr::from_ptr(request) };
    let answer = example(request).map_err(|e| format!("{e:#}"));
    give(serde_json::to_string(&answer).unwrap_or_default())
}

fn example(request: &CStr) -> Result<View> {
    let mut request: Value =
        serde_json::from_slice(request.to_bytes()).context("reading the wizard example request")?;
    let step = serde_json::from_value(request.get_mut("step").map(Value::take).unwrap_or_default())
        .context("choosing the wizard example step")?;
    let monitors = request.get_mut("monitors").map(Value::take);
    let peer = request["peer"]
        .as_str()
        .context("give the example computer's name")?;
    let tv = request["tv"].as_str().context("give the example TV's name");
    if let Some(monitors) = monitors {
        let monitors: Vec<_> =
            serde_json::from_value(monitors).context("reading the example monitors")?;
        let tv = match request.get("tv") {
            Some(Value::Null) => None,
            _ => Some(tv?),
        };
        return Ok(View::example_with_monitors(step, tv, &monitors, peer));
    }
    let joined = request["joined"]
        .as_bool()
        .context("say whether the example has joined")?;
    Ok(View::example(step, joined, tv?, peer))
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

/// The whole name, by which Windows is found on the network. COMPUTERNAME is
/// the old kind, which ends after 15 letters.
#[cfg(windows)]
fn computer_name() -> Option<String> {
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNamePhysicalDnsHostname, GetComputerNameExW,
    };
    let mut name = [0u16; 256];
    let mut len = name.len() as u32;
    // SAFETY: Windows writes at most `len` letters and says how many.
    let done =
        unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, name.as_mut_ptr(), &mut len) };
    let name = String::from_utf16(name.get(..len as usize)?).ok()?;
    (done != 0 && !name.is_empty()).then_some(name)
}

#[cfg(windows)]
fn start(changed: extern "C" fn()) -> Result<()> {
    use hubclip_core::{Event, config, follow, live::Live};
    use std::path::PathBuf;
    use std::time::Duration;
    use std::{env, fs, thread};

    let base = env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    let folder = PathBuf::from(base).join("HubClip");
    fs::create_dir_all(&folder)?;
    log_to(&folder.join("hubclip.log"))?;

    let settings_dir = config::dir()?;
    let live = Arc::new(Live::open(&settings_dir)?);
    let name = computer_name()
        .or_else(|| env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "PC".into());
    let service = Service::open(folder.join("Clipboard"), name, live.clone(), move || {
        changed()
    })?;
    let (service, status) = (Arc::new(service), Arc::new(Status::default()));
    APP.set((service.clone(), status.clone()))
        .ok()
        .context("HubClip has already started")?;

    // Each module has its own thread and restarts by itself.
    let watched = service.clone();
    thread::spawn(move || {
        loop {
            let error = clipboard::run(watched.skips_private(), &|| watched.reading(), |board| {
                watched.set_board(Some(Box::new(board)))
            });
            hubclip_core::log!("clipboard: {error:#}; trying again in 5 s");
            thread::sleep(Duration::from_secs(5));
        }
    });
    let sharing = service.clone();
    let watched_settings = live.clone();
    let sharing_dir = settings_dir.clone();
    thread::spawn(move || sharing.share(&sharing_dir));
    // The command line and the window may both change the history.
    let (asked, seen) = (service.clone(), status.clone());
    thread::spawn(move || {
        hubclip_core::socket::keep_serving(&|request| {
            let looks = matches!(request, Request::State | Request::Setup(_));
            asked.asked();
            let answer = asked.answer(request, &seen);
            if !looks {
                changed();
            }
            answer
        })
    });
    let watched_dir = settings_dir.clone();
    thread::spawn(move || watched_settings.watch(&watched_dir));
    let (updated, seen) = (service.clone(), status.clone());
    thread::spawn(move || updated.update(&seen));
    thread::spawn(move || {
        follow::run(&live, &settings_dir, &|event: Event| {
            hubclip_core::log!("{event}");
            status.note(&event);
            changed();
        })
    });
    Ok(())
}

fn ask(request: &CStr) -> Result<Answer> {
    let request: Request = serde_json::from_slice(request.to_bytes())?;
    let (service, status) = APP.get().context("HubClip has not started")?;
    let mut answer = service.answer(request, status)?;
    if let Answer::State(state) = &mut answer {
        for entry in &mut state.entries {
            if let Content::Text(text) = &mut entry.content {
                text.truncate(text.floor_char_boundary(SHOWN));
            }
        }
    }
    Ok(answer)
}

/// A program with a window has nowhere to print, so messages go to a file.
#[cfg(windows)]
fn log_to(file: &std::path::Path) -> Result<()> {
    use std::fs;
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};

    const LOG: u64 = 1 << 20;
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

#[cfg(test)]
mod tests {
    use super::*;
    use hubclip_core::setup::Step;
    use serde_json::json;

    fn picture(request: &CStr) -> std::result::Result<View, String> {
        // SAFETY: the request is null-terminated and the DLL owns the answer.
        unsafe {
            let answer = hubclip_example(request.as_ptr());
            let json = serde_json::from_slice(CStr::from_ptr(answer).to_bytes());
            hubclip_free(answer);
            json.unwrap()
        }
    }

    #[test]
    fn an_example_answers_before_the_service_starts() {
        assert!(APP.get().is_none());
        let answer = picture(
            c"{\"step\":\"Code\",\"joined\":true,\"tv\":\"Sample TV\",\"peer\":\"Sample PC\"}",
        );
        assert_eq!(
            answer.unwrap(),
            View::example(Step::Code, true, "Sample TV", "Sample PC")
        );
        let answer = picture(
            c"{\"step\":\"Unknown\",\"joined\":false,\"tv\":\"Sample TV\",\"peer\":\"Sample PC\"}",
        );
        assert!(answer.unwrap_err().contains("wizard example step"));
        assert!(APP.get().is_none());
    }

    #[test]
    fn the_example_can_show_each_monitor_step_without_a_tv() {
        let monitor = json!({
            "screen":{"Monitor":{"maker":"XYZ","model":27,"serial":0,"serial_text":null,"name":null}},
            "name":"Sample display", "input":27, "enabled":true
        });
        for (name, step) in [
            ("TvFound", Step::TvFound),
            ("MonitorAllow", Step::MonitorAllow),
            ("MonitorInput", Step::MonitorInput),
            ("MonitorPick", Step::MonitorPick),
            ("MonitorSilent", Step::MonitorSilent),
            ("Check", Step::Check),
        ] {
            let request = json!({
                "step":name, "joined":false, "tv":null, "peer":"Sample peer",
                "monitors":[monitor]
            });
            let view = picture(&CString::new(request.to_string()).unwrap()).unwrap();
            assert_eq!(view.step, step);
            assert_eq!(view.tv, None);
            assert!(!view.done.tv);
            assert_eq!(view.monitors, ["Sample display"]);
            if step == Step::Check {
                assert_eq!(
                    serde_json::to_value(view.screens).unwrap(),
                    request["monitors"]
                );
            }
        }
    }

    #[test]
    fn the_window_can_send_each_screen_back_unchanged() {
        let view = picture(cr#"{
            "step":"Check", "joined":false, "tv":"Sample TV", "peer":"Sample peer",
            "monitors":[{
                "screen":{"Monitor":{"maker":"XYZ","model":12,"serial":3,"serial_text":"Unit A","name":null}},
                "name":"Sample display", "input":15, "enabled":true
            }]
        }"#).unwrap();
        assert_eq!(view.screens.len(), 2);
        for screen in view.screens {
            let row = serde_json::to_value(&screen).unwrap();
            let id = &row["screen"];
            let enable = json!({"EnableScreen":[id, false]});
            let remove = json!({"RemoveScreen":id});
            let Request::EnableScreen(enabled, false) = serde_json::from_value(enable).unwrap()
            else {
                panic!("expected to turn a screen off");
            };
            let Request::RemoveScreen(removed) = serde_json::from_value(remove).unwrap() else {
                panic!("expected to remove a screen");
            };
            assert_eq!(enabled, screen.screen);
            assert_eq!(removed, screen.screen);
        }
    }

    #[test]
    fn an_invalid_monitor_or_tv_is_an_error() {
        for request in [
            cr#"{"step":"Check","tv":null,"monitors":[{}],"peer":"Sample peer"}"#,
            cr#"{"step":"Check","tv":12,"monitors":[],"peer":"Sample peer"}"#,
            cr#"{"step":"Check","tv":null,"joined":false,"peer":"Sample peer"}"#,
        ] {
            assert!(picture(request).is_err());
        }
    }
}
