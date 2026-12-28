//! Presses Ctrl+V in the app in front, through the desktop's own permission.
//!
//! GNOME asks once and gives a token for later. The session lasts only for the
//! key press, because GNOME shows a sign while one is open.
use anyhow::{Context, Result};
use ashpd::desktop::PersistMode;
use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};
use std::path::PathBuf;
use std::{env, fs};

// Linux key codes.
const CTRL: i32 = 29;
const V: i32 = 47;

pub async fn press() -> Result<()> {
    let portal = RemoteDesktop::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let options = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(fs::read_to_string(token_file()?).ok().as_deref());
    portal.select_devices(&session, options).await?;
    let started = portal.start(&session, None, Default::default()).await?;
    // Each token works once and brings the next.
    if let Some(token) = started.response()?.restore_token() {
        save(token)?;
    }
    for (key, state) in [
        (CTRL, KeyState::Pressed),
        (V, KeyState::Pressed),
        (V, KeyState::Released),
        (CTRL, KeyState::Released),
    ] {
        portal
            .notify_keyboard_keycode(&session, key, state, Default::default())
            .await?;
    }
    session.close().await?;
    Ok(())
}

/// Whether the user has allowed it before.
pub fn allowed() -> bool {
    token_file().is_ok_and(|f| f.exists())
}

fn token_file() -> Result<PathBuf> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".local/share/hubclip/paste-permission"))
}

fn save(token: &str) -> Result<()> {
    hubclip_core::config::write_private(&token_file()?, token.as_bytes())
}
