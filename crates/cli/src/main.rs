use anyhow::{Result, bail, ensure};
use hubclip_core::{Event, config, follow, hub, once, screen, sync, update};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod share;
#[cfg(target_os = "linux")]
mod tray;

const USAGE: &str = "usage: hubclip run | pair | status | show | new-clipboard-key | --version";

fn main() -> Result<()> {
    let command = std::env::args().nth(1).unwrap_or_default();
    let c = match command.as_str() {
        "--version" => {
            println!("{}", update::VERSION);
            return Ok(());
        }
        "run" | "pair" | "status" | "show" => config::load()?,
        "new-clipboard-key" => {
            let path = config::save_clipboard_key(&sync::new_key()?)?;
            println!("Copy {} to the other computer.", path.display());
            return Ok(());
        }
        _ => bail!(USAGE),
    };
    match command.as_str() {
        "run" => {
            ensure!(once::claim()?, "HubClip is already running");
            run(c)
        }
        "pair" => {
            println!("If the TV asks, choose Allow.");
            follow::pair(&c.tv.host)?;
            println!("Paired with {}.", c.tv.host);
        }
        "status" => {
            println!("hub: {:?}", hub::current_side(&c.hub)?);
            let app = screen::connect(&c.tv.host)?.on_screen()?;
            println!(
                "tv: showing {app:?}, this computer is on HDMI {}",
                c.tv.hdmi
            );
        }
        _ => println!("{:?}", screen::connect(&c.tv.host)?.show(c.tv.hdmi)?),
    }
    Ok(())
}

/// Each module has its own thread and restarts by itself.
fn run(c: config::Config) {
    #[cfg(target_os = "linux")]
    let status = hubclip_core::service::Status::default();
    let report = |event: Event| {
        eprintln!("{event}");
        #[cfg(target_os = "linux")]
        status.note(&event);
    };
    std::thread::scope(|s| {
        #[cfg(target_os = "linux")]
        s.spawn(|| share::run(&c, &status));
        if c.tv.enabled {
            s.spawn(|| follow::run(&c, &report));
        }
    });
}
