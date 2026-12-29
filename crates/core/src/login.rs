//! Which login this is, to tell a new one from HubClip merely starting again,
//! as it does after an update or a crash. Locking the screen changes nothing.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    /// Different after each start of the computer.
    pub boot: String,
    /// Different for each login since then. None outside the desktop.
    pub session: Option<String>,
}

impl Login {
    /// None if the system does not say.
    pub fn current() -> Option<Self> {
        system::login()
    }

    pub fn is_after(&self, last: &Self) -> bool {
        self.boot != last.boot
            || matches!((&self.session, &last.session), (Some(now), Some(then)) if now != then)
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::Login;
    use std::fs;
    use std::process::{Command, Stdio};

    pub fn login() -> Option<Login> {
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        Some(Login {
            boot: boot.trim().into(),
            session: session(),
        })
    }

    /// The desktop's session. The service itself belongs to none.
    fn session() -> Option<String> {
        // SAFETY: only returns a number.
        let user = unsafe { libc::getuid() }.to_string();
        let answer = Command::new("loginctl")
            .args(["show-user", &user, "--property=Display", "--value"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let name = String::from_utf8(answer.stdout).ok()?;
        let name = name.trim();
        (answer.status.success() && !name.is_empty()).then(|| name.into())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::Login;
    use std::ffi::CStr;
    use std::ptr::null_mut;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SessionGetInfo(session: u32, id: *mut u32, attributes: *mut u32) -> i32;
    }
    const CALLER: u32 = u32::MAX;
    /// `sessionHasGraphicAccess`; a login over SSH lacks it.
    const DESKTOP: u32 = 0x10;

    pub fn login() -> Option<Login> {
        Some(Login {
            boot: boot()?,
            session: session().map(|id| id.to_string()),
        })
    }

    fn boot() -> Option<String> {
        let mut id = [0u8; 64];
        let mut size = id.len();
        // SAFETY: the name ends in a null byte and `size` is the buffer's.
        let failed = unsafe {
            libc::sysctlbyname(
                c"kern.bootsessionuuid".as_ptr(),
                id.as_mut_ptr().cast(),
                &mut size,
                null_mut(),
                0,
            )
        };
        let id = CStr::from_bytes_until_nul(&id).ok()?.to_str().ok()?;
        (failed == 0 && !id.is_empty()).then(|| id.into())
    }

    fn session() -> Option<u32> {
        let (mut id, mut attributes) = (0, 0);
        // SAFETY: both are there for the call to fill in.
        let failed = unsafe { SessionGetInfo(CALLER, &mut id, &mut attributes) };
        (failed == 0 && attributes & DESKTOP != 0).then_some(id)
    }
}

#[cfg(windows)]
mod system {
    use super::Login;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::RemoteDesktop::*;

    /// The time of the login differs after a restart too, so it is all there is
    /// to know. Unlocking keeps it, and so does running as administrator.
    pub fn login() -> Option<Login> {
        let (mut buffer, mut size) = (null_mut(), 0);
        // SAFETY: Windows fills the buffer with a WTSINFOW, which is copied
        // before it is given back.
        let info = unsafe {
            let done = WTSQuerySessionInformationW(
                null_mut(),
                WTS_CURRENT_SESSION,
                WTSSessionInfo,
                &mut buffer,
                &mut size,
            );
            if done == 0 || buffer.is_null() {
                return None;
            }
            let info = (size as usize >= size_of::<WTSINFOW>())
                .then(|| buffer.cast::<WTSINFOW>().read_unaligned());
            WTSFreeMemory(buffer.cast());
            info?
        };
        (info.LogonTime != 0).then(|| Login {
            boot: String::new(),
            session: Some(info.LogonTime.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_twice_in_one_login_gives_the_same() {
        let login = Login::current().unwrap();
        assert_eq!(Login::current().as_ref(), Some(&login));
        assert!(!login.is_after(&login));
    }
}
