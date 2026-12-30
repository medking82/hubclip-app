//! What the command line asks of the running HubClip.
use anyhow::{Context, Result, bail, ensure};
use hubclip_core::clipboard::{Content, Entry, MAX_IMAGE};
use hubclip_core::local::{Request, State};
use hubclip_core::setup::{Ask, Digits, Item, Step, Trouble, View};
use hubclip_core::socket;
use hubclip_core::update::Status;
use serde_json::{Value, json};
use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io, thread};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Letters of an id that people see and type.
const SHORT: usize = 8;
const LOOK: Duration = Duration::from_millis(300);
/// Longer than the updater waits before it says that the new version did not start.
const RESTART: Duration = Duration::from_secs(90);

/// False if there is no such command.
pub fn run(command: &str, args: &[String]) -> Result<bool> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match (command, args.as_slice()) {
        ("copy", ["--file", file]) => {
            add(fs::read(file).with_context(|| format!("reading {file}"))?)?
        }
        ("copy", []) => {
            ensure!(
                !io::stdin().is_terminal(),
                "say what to copy, or pipe it in: hubclip copy <text>"
            );
            let mut bytes = Vec::new();
            io::stdin()
                .take(MAX_IMAGE as u64 + 1)
                .read_to_end(&mut bytes)?;
            add(bytes)?;
        }
        ("copy", words) => {
            let words = words.strip_prefix(&["--"]).unwrap_or(words);
            ask(&Request::Add(words.join(" ")))?;
        }
        ("paste", []) => {
            let state = ask(&Request::State)?;
            paste(
                &state,
                state.entries.first().context("the history is empty")?,
            )?;
        }
        ("paste", [id]) => {
            let state = ask(&Request::State)?;
            paste(&state, find(&state, id)?)?;
        }
        ("list", options) => list(options)?,
        ("pin", [id]) => change(id, |id| Request::Pin(id, true))?,
        ("unpin", [id]) => change(id, |id| Request::Pin(id, false))?,
        ("remove", [id]) => change(id, Request::Remove)?,
        ("clear", []) => {
            let state = ask(&Request::Clear)?;
            if state.linked == Some(false) {
                println!("Cleared here. The other computer follows once it is connected.");
            }
        }
        ("update", []) => update()?,
        ("link", []) => show_digits()?,
        ("link", digits) => join(&digits.concat())?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// The running HubClip does the work, and is a newer one afterwards.
fn update() -> Result<()> {
    let old = ask(&Request::State)?;
    ensure!(
        old.update.is_some(),
        "this HubClip was built from source; build it again to update it"
    );
    eprintln!("Looking for a new version. Downloading one can take a minute…");
    let mut state = ask(&Request::Update)?;
    let new = loop {
        match state.update {
            Some(Status::Newest) => {
                println!("HubClip {} is the newest version.", state.version);
                return Ok(());
            }
            Some(Status::Failed(why)) => bail!("not updated: {why}"),
            Some(Status::Installing(new)) => break new,
            _ => thread::sleep(LOOK),
        }
        // It may be replaced between two looks.
        match ask(&Request::State) {
            Ok(now) => state = now,
            Err(_) => break String::new(),
        }
        if state.version != old.version {
            break state.version;
        }
    };
    eprintln!("Installing HubClip {new}…");
    let until = Instant::now() + RESTART;
    while Instant::now() < until {
        if let Ok(now) = ask(&Request::State) {
            if now.version != old.version {
                println!("HubClip is now {}.", now.version);
                return Ok(());
            }
            if let Some(Status::Failed(why)) = now.update {
                bail!("not updated: {why}");
            }
        }
        thread::sleep(LOOK);
    }
    bail!("the new version did not answer; open HubClip and look at its version")
}

pub fn ask(request: &Request) -> Result<State> {
    socket::ask(&socket::path()?, request)
}

/// Goes on without HubClip, since the hub and the TV can be asked directly.
pub fn status() -> String {
    match ask(&Request::State) {
        Ok(state) => format!("{}, {}", linked(&state), count(&state)),
        Err(e) => format!("{e:#}"),
    }
}

pub fn linked(state: &State) -> &'static str {
    match state.linked {
        Some(true) => "linked",
        Some(false) => "the other computer is not reached",
        None => "no other computer is linked",
    }
}

fn count(state: &State) -> String {
    match state.entries.len() {
        1 => "1 entry".into(),
        n => format!("{n} entries"),
    }
}

/// The entry whose id begins like this.
pub fn find<'a>(state: &'a State, id: &str) -> Result<&'a Entry> {
    let mut found = state.entries.iter().filter(|e| e.id.starts_with(id));
    let first = found.next().filter(|_| !id.is_empty());
    let first = first.with_context(|| format!("no entry {id}; see hubclip list"))?;
    ensure!(
        found.next().is_none(),
        "more than one entry begins with {id}"
    );
    Ok(first)
}

/// Where the picture of an entry is.
pub fn picture(state: &State, entry: &Entry) -> PathBuf {
    state.folder.join(format!("{}.png", entry.id))
}

fn change(id: &str, request: impl Fn(String) -> Request) -> Result<()> {
    let id = find(&ask(&Request::State)?, id)?.id.clone();
    ask(&request(id)).map(drop)
}

fn add(bytes: Vec<u8>) -> Result<()> {
    if !bytes.starts_with(PNG) {
        let text = String::from_utf8(bytes).ok();
        let text = text.context("only text and PNG pictures can be copied")?;
        return ask(&Request::Add(text)).map(drop);
    }
    // The service reads the picture itself, whatever it was piped from.
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(&bytes)?;
    ask(&Request::AddImage(file.path().into())).map(drop)
}

fn paste(state: &State, entry: &Entry) -> Result<()> {
    let mut out = io::stdout().lock();
    let done = match &entry.content {
        Content::Text(text) => {
            let end = if out.is_terminal() && !text.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            write!(out, "{text}{end}").and_then(|()| out.flush())
        }
        Content::Image { .. } => {
            ensure!(
                !out.is_terminal(),
                "it is a picture; save it with: hubclip paste {} > picture.png",
                short(&entry.id)
            );
            let png = fs::read(picture(state, entry)).context("reading the picture")?;
            out.write_all(&png).and_then(|()| out.flush())
        }
    };
    unless_closed(done)
}

pub fn print(text: &str) -> Result<()> {
    unless_closed(io::stdout().lock().write_all(text.as_bytes()))
}

/// Whoever reads the output may stop early, as `head` does.
fn unless_closed(done: io::Result<()>) -> Result<()> {
    match done {
        Err(e) if e.kind() != ErrorKind::BrokenPipe => Err(e.into()),
        _ => Ok(()),
    }
}

fn list(options: &[&str]) -> Result<()> {
    let (mut most, mut as_json) = (usize::MAX, false);
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match *option {
            "--json" => as_json = true,
            "-n" => {
                let n = options.next().and_then(|n| n.parse().ok());
                most = n.context("-n needs a number")?;
            }
            other => bail!("hubclip list does not know {other}"),
        }
    }
    let state = ask(&Request::State)?;
    let entries = state.entries.iter().take(most);
    let text = if as_json {
        let all: Vec<_> = entries.map(|e| describe(&state, e, usize::MAX)).collect();
        serde_json::to_string_pretty(&all)? + "\n"
    } else {
        let now = now();
        entries.map(|e| row(e, now)).collect()
    };
    print(&text)
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |t| t.as_millis() as u64)
}

fn row(e: &Entry, now: u64) -> String {
    let what = match &e.content {
        Content::Text(text) => preview(text, 60),
        Content::Image { width, height } => format!("[picture, {width} × {height}]"),
    };
    format!(
        "{} {} {:>4}  {}  {what}\n",
        short(&e.id),
        if e.pinned { '*' } else { ' ' },
        ago(now.saturating_sub(e.copied) / 1000),
        preview(&e.source, 20),
    )
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

pub fn short(id: &str) -> &str {
    id.get(..SHORT).unwrap_or(id)
}

/// One line. Control characters could change the terminal it is shown in.
fn preview(text: &str, most: usize) -> String {
    let words: Vec<_> = text.split_whitespace().take(most).collect();
    let line = words.join(" ");
    let mut letters = line.chars().filter(|c| !c.is_control());
    let mut shown: String = letters.by_ref().take(most).collect();
    if letters.next().is_some() {
        shown.push('…');
    }
    shown
}

/// An entry for programs, with at most `most` letters of its text.
pub fn describe(state: &State, e: &Entry, most: usize) -> Value {
    let mut about = json!({
        "id": e.id,
        "source": e.source,
        "copied_ms": e.copied,
        "pinned": e.pinned,
    });
    match &e.content {
        Content::Text(text) => {
            let shown: String = text.chars().take(most).collect();
            about["kind"] = "text".into();
            if shown.len() < text.len() {
                about["letters"] = text.chars().count().into();
            }
            about["text"] = shown.into();
        }
        Content::Image { width, height } => {
            about["kind"] = "image".into();
            about["width"] = (*width).into();
            about["height"] = (*height).into();
            about["file"] = picture(state, e).to_string_lossy().into();
        }
    }
    about
}

fn wizard(ask: Ask) -> Result<View> {
    socket::ask_setup(&socket::path()?, ask)
}

/// Shows digits until the other computer has typed them.
fn show_digits() -> Result<()> {
    let mut view = wizard(Ask::Open(Some(Item::Peer)))?;
    let mut shown = false;
    loop {
        if view.step == Step::Check {
            return linked_with(&view);
        }
        ensure!(
            view.step == Step::Code,
            "HubClip's window went on with setup"
        );
        if let Some(Digits(digits)) = view.digits.as_ref().filter(|_| !shown) {
            println!("{digits}");
            eprintln!(
                "Type these digits in HubClip on the other computer, or run there:\n  \
                 hubclip link {digits}\nThey last ten minutes. Waiting…"
            );
            shown = true;
        }
        match view.trouble {
            None | Some(Trouble::WrongDigits { .. }) => {}
            Some(trouble) => bail!(explain(trouble)),
        }
        thread::sleep(LOOK);
        view = wizard(Ask::Look)?;
    }
}

fn join(digits: &str) -> Result<()> {
    ensure!(
        digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()),
        "type the six digits the other computer shows"
    );
    wizard(Ask::Open(None))?;
    let mut view = wizard(Ask::JoinOnly(Digits(digits.into())))?;
    loop {
        if view.step == Step::Check {
            return linked_with(&view);
        }
        if let Some(trouble) = view.trouble {
            bail!(explain(trouble));
        }
        ensure!(view.joining, "HubClip's window went on with setup");
        thread::sleep(LOOK);
        view = wizard(Ask::Look)?;
    }
}

fn linked_with(view: &View) -> Result<()> {
    wizard(Ask::Close)?;
    let peer = view.peer.as_deref().unwrap_or("the other computer");
    eprintln!("Linked with {}.", preview(peer, 120));
    Ok(())
}

fn explain(trouble: Trouble) -> String {
    match trouble {
        Trouble::WrongDigits { tries_left } => format!("wrong digits, {tries_left} tries left"),
        Trouble::DigitsOver => "these digits no longer count; get new ones".into(),
        Trouble::NoPeer => "no computer on this network shows digits".into(),
        Trouble::CouldNotSave => "the link could not be saved".into(),
        _ => "linking did not work; HubClip's log may say why".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_one_line_that_cannot_change_the_terminal() {
        let entry = Entry {
            id: "0123456789abcdef".into(),
            content: Content::Text("a\n\tb \u{1b}[31mred".into()),
            source: "PC\u{7}".into(),
            copied: 1_000,
            pinned: true,
            received: false,
        };
        assert_eq!(row(&entry, 62_000), "01234567 *   1m  PC  a b [31mred\n");
        assert_eq!(preview("会议三点开始", 2), "会议…");
    }
}
