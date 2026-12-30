use anyhow::{Result, bail, ensure};
use hubclip_core::{Event, config, follow, hub, live::Live, once, screen, sync, update};
use std::sync::Arc;
mod client;
mod connect;
#[cfg(target_os = "linux")]
mod linux;
mod mcp;
#[cfg(target_os = "linux")]
mod share;
#[cfg(target_os = "linux")]
mod tray;

const USAGE: &str = "\
usage: hubclip <command>

The clipboard, while HubClip runs:
  copy [text]          copies the text, or what is piped in; also a PNG
  copy --file <file>   copies what is in a text file or a PNG
  paste [id]           prints the newest entry, or the one with this id
  list [--json] [-n N] shows the history, newest first
  pin <id>, unpin <id>, remove <id>
  clear                forgets all but pinned entries, on linked computers too
  link                 shows six digits to type on the other computer
  link <digits>        links with the computer that shows these digits

AI tools:
  connect [tool...]    connects the AI tools on this computer to the clipboard
  mcp                  what a connected tool runs: MCP on stdio

The hub and the TV:
  status               where the clipboard, the hub and the TV stand
  pair                 asks the TV for permission
  show                 switches the TV to this computer

  update               looks for a new version now and installs it
  run                  runs HubClip itself, as the Linux service does
  new-clipboard-key    makes a key file for linking by hand
  --version";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = match args.split_first() {
        Some((command, rest)) => (command.as_str(), rest),
        None => bail!(USAGE),
    };
    match command {
        "--version" => println!("{}", update::VERSION),
        "--help" | "-h" | "help" => println!("{USAGE}"),
        "run" => {
            let dir = config::dir()?;
            let live = Arc::new(Live::open(&dir)?);
            ensure!(once::claim()?, "HubClip is already running");
            run(live, &dir);
        }
        "new-clipboard-key" => {
            let path = config::save_clipboard_key(&sync::new_key()?)?;
            println!("Copy {} to the other computer.", path.display());
        }
        "pair" => {
            let c = config::load()?;
            println!("If the TV asks, choose Allow.");
            follow::pair(&c.tv.host)?;
            println!("Paired with {}.", c.tv.host);
        }
        "status" => client::print(&status()?)?,
        "show" => {
            let c = config::load()?;
            println!("{:?}", screen::connect(&c.tv.host)?.show(c.tv.hdmi)?);
        }
        "mcp" => mcp::run()?,
        "connect" => connect::run(rest)?,
        _ => {
            if !client::run(command, rest)? {
                bail!(USAGE);
            }
        }
    }
    Ok(())
}

fn status() -> Result<String> {
    let c = config::load()?;
    let hub = hub::current_side(&c.hub).map_or_else(|e| format!("{e:#}"), |s| format!("{s:?}"));
    let mut text = format!("clipboard: {}\nhub: {hub}\n", client::status());
    if !c.tv.host.is_empty() {
        // What is known without the TV should show even if it is off.
        let shows = screen::connect(&c.tv.host).and_then(|mut tv| tv.on_screen());
        text += &match shows {
            Ok(app) => format!(
                "tv: showing {app:?}, this computer is on HDMI {}\n",
                c.tv.hdmi
            ),
            Err(e) => format!("tv: {e:#}\n"),
        };
    }
    Ok(text)
}

/// Each module has its own thread and restarts by itself.
fn run(live: Arc<Live>, dir: &std::path::Path) {
    #[cfg(target_os = "linux")]
    let status = hubclip_core::service::Status::default();
    let report = |event: Event| {
        hubclip_core::log!("{event}");
        #[cfg(target_os = "linux")]
        status.note(&event);
    };
    std::thread::scope(|s| {
        #[cfg(target_os = "linux")]
        s.spawn(|| share::run(&live, dir, &status));
        s.spawn(|| live.watch(dir));
        s.spawn(|| follow::run(&live, dir, &report));
    });
}
