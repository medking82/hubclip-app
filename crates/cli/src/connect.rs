//! Connects the AI tools on this computer to the clipboard. Each tool saves
//! the connection with its own command, so its settings stay its own.
//!
//! In a terminal the arrow keys choose and Enter connects. With names, or
//! without a terminal, nothing waits for a key.
use anyhow::{Context, Result, bail, ensure};
use crossterm::cursor::{Hide, MoveToColumn, MoveUp, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::Stylize;
use crossterm::terminal::{self, Clear, ClearType};
use crossterm::{execute, queue};
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

const NAME: &str = "hubclip";
/// Stands for this program in `Tool::add`.
const THIS: &str = "{}";

struct Tool {
    name: &'static str,
    /// Its command, which is also what people type to choose it.
    program: &'static str,
    add: &'static [&'static str],
    /// Where in the home folder it keeps connections, and how one looks.
    settings: &'static [&'static str],
    saved: Saved,
}

enum Saved {
    /// In JSON, below this key.
    Json(&'static str),
    /// A line that begins like this.
    Line(&'static str),
}

const TOOLS: [Tool; 8] = [
    Tool {
        name: "Claude Code",
        program: "claude",
        add: &["mcp", "add", "-s", "user", NAME, "--", THIS, "mcp"],
        settings: &[".claude.json"],
        saved: Saved::Json("mcpServers"),
    },
    Tool {
        name: "Codex",
        program: "codex",
        add: &["mcp", "add", NAME, "--", THIS, "mcp"],
        settings: &[".codex/config.toml"],
        saved: Saved::Line("[mcp_servers.hubclip]"),
    },
    Tool {
        name: "Hermes Agent",
        program: "hermes",
        add: &["mcp", "add", NAME, "--command", THIS, "--args", "mcp"],
        settings: &[".hermes/config.yaml"],
        saved: Saved::Line("  hubclip:"),
    },
    Tool {
        name: "OpenCode",
        program: "opencode",
        add: &["mcp", "add", NAME, "--", THIS, "mcp"],
        settings: &[
            ".config/opencode/opencode.json",
            ".config/opencode/opencode.jsonc",
        ],
        saved: Saved::Json("mcp"),
    },
    Tool {
        name: "Qwen Code",
        program: "qwen",
        add: &["mcp", "add", "-s", "user", NAME, THIS, "mcp"],
        settings: &[".qwen/settings.json"],
        saved: Saved::Json("mcpServers"),
    },
    Tool {
        name: "Gemini CLI",
        program: "gemini",
        add: &["mcp", "add", "-s", "user", NAME, THIS, "mcp"],
        settings: &[".gemini/settings.json"],
        saved: Saved::Json("mcpServers"),
    },
    Tool {
        name: "GitHub Copilot CLI",
        program: "copilot",
        add: &["mcp", "add", NAME, "--", THIS, "mcp"],
        settings: &[".copilot/mcp-config.json"],
        saved: Saved::Json("mcpServers"),
    },
    Tool {
        name: "Antigravity",
        program: "agy",
        add: &["mcp", "add", NAME, "--", THIS, "mcp"],
        settings: &[".gemini/config/mcp_config.json"],
        saved: Saved::Json("mcpServers"),
    },
];

/// A tool that is installed here.
struct Found {
    tool: &'static Tool,
    program: PathBuf,
    state: State,
}

#[derive(Clone, PartialEq)]
enum State {
    New,
    Connecting,
    Connected,
    Failed(String),
}

pub fn run(names: &[String]) -> Result<()> {
    let home = env::home_dir().context("this user has no home folder")?;
    let path = env::var_os("PATH").unwrap_or_default();
    let mut found: Vec<Found> = TOOLS
        .iter()
        .filter_map(|tool| {
            Some(Found {
                tool,
                program: find(tool.program, &path)?,
                state: if tool.is_connected(&home) {
                    State::Connected
                } else {
                    State::New
                },
            })
        })
        .collect();
    if !names.is_empty() {
        return connect_named(names, &mut found, &home);
    }
    ensure!(
        !found.is_empty(),
        "no AI tool that hubclip knows is installed here; the guide lists how to connect others"
    );
    if io::stdin().is_terminal() && io::stderr().is_terminal() {
        return choose(&mut found, &home);
    }
    for f in &found {
        let state = if f.state == State::Connected {
            "connected"
        } else {
            "not connected"
        };
        println!("{:<10}{:<20}{state}", f.tool.program, f.tool.name);
    }
    eprintln!("Connect one with: hubclip connect <name>");
    Ok(())
}

fn connect_named(names: &[String], found: &mut [Found], home: &Path) -> Result<()> {
    // All names are checked before anything is changed.
    for name in names {
        ensure!(
            TOOLS.iter().any(|t| t.program == name),
            "hubclip does not know {name}; it knows {}",
            TOOLS.map(|t| t.program).join(", ")
        );
        ensure!(
            found.iter().any(|f| f.tool.program == name),
            "{name} is not installed here"
        );
    }
    let mut failed = false;
    for f in found
        .iter_mut()
        .filter(|f| names.iter().any(|n| n == f.tool.program))
    {
        f.connect(home);
        match &f.state {
            State::Failed(why) => {
                failed = true;
                eprintln!("{}: {why}", f.tool.name);
            }
            _ => println!("{} is connected. Start it again to use it.", f.tool.name),
        }
    }
    ensure!(!failed, "not every tool was connected");
    Ok(())
}

impl Tool {
    fn is_connected(&self, home: &Path) -> bool {
        self.settings.iter().any(|file| {
            let text = fs::read_to_string(home.join(file)).unwrap_or_default();
            match self.saved {
                Saved::Json(key) => match serde_json::from_str::<serde_json::Value>(&text) {
                    Ok(all) => all[key].get(NAME).is_some(),
                    // It may have comments.
                    Err(_) => text.contains(&format!("\"{NAME}\": {{")),
                },
                Saved::Line(start) => text.lines().any(|line| line.starts_with(start)),
            }
        })
    }
}

impl Found {
    fn connect(&mut self, home: &Path) {
        if self.state == State::Connected {
            return;
        }
        self.state = match self.add(home) {
            Ok(()) => State::Connected,
            Err(e) => State::Failed(format!("{e:#}")),
        };
    }

    fn add(&self, home: &Path) -> Result<()> {
        let this = this(home)?;
        let mut child = Command::new(&self.program)
            .args(self.tool.add.iter().map(|&arg| {
                if arg == THIS {
                    this.as_os_str()
                } else {
                    OsStr::new(arg)
                }
            }))
            // Some save the connection only for the folder they run in.
            .current_dir(home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("it did not start")?;
        // Hermes asks whether to enable what it found. The user chose that here.
        let _ = child.stdin.take().unwrap().write_all(b"y\n");
        let out = child.wait_with_output()?;
        if out.status.success() && self.tool.is_connected(home) {
            return Ok(());
        }
        let said = [out.stderr, out.stdout].concat();
        bail!("{}", last_line(&String::from_utf8_lossy(&said)))
    }
}

/// What a tool said last, which is usually why it failed.
fn last_line(said: &str) -> String {
    let line = said.lines().map(str::trim).rfind(|line| !line.is_empty());
    let line = line.unwrap_or("it did not save the connection");
    line.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// The path of this program that stays the same after an update.
fn this(home: &Path) -> Result<PathBuf> {
    let installed = home.join(".local/bin/hubclip");
    if cfg!(target_os = "linux") && installed.exists() {
        return Ok(installed);
    }
    env::current_exe().context("finding this program")
}

fn find(program: &str, path: &OsStr) -> Option<PathBuf> {
    // npm makes .cmd files on Windows, which are not found without their ending.
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    env::split_paths(path)
        .flat_map(|dir| {
            endings
                .iter()
                .map(move |end| dir.join(format!("{program}{end}")))
        })
        .find(|file| file.is_file())
}

/// Gives the terminal back as it was, however the choosing ends.
struct Raw;

impl Raw {
    fn new() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let raw = Raw;
        execute!(io::stderr(), Hide)?;
        Ok(raw)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        let _ = execute!(io::stderr(), Show);
        let _ = terminal::disable_raw_mode();
    }
}

fn choose(found: &mut [Found], home: &Path) -> Result<()> {
    eprintln!(
        "{}\n\
         A connected tool can read the whole history, including copied passwords.\n",
        "Connect AI tools to the clipboard".bold()
    );
    let first = found.iter().position(|f| f.state != State::Connected);
    let mut at = first.unwrap_or(0);
    let mut drawn = 0;
    let mut raw = Raw::new()?;
    loop {
        draw(found, Some(at), &mut drawn)?;
        let key = next_key()?;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => at = at.checked_sub(1).unwrap_or(found.len() - 1),
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => at = (at + 1) % found.len(),
            KeyCode::Enter | KeyCode::Char(' ') if found[at].state != State::Connected => {
                found[at].state = State::Connecting;
                draw(found, Some(at), &mut drawn)?;
                // In its usual mode the terminal lets Control-C end this.
                drop(raw);
                found[at].connect(home);
                raw = Raw::new()?;
            }
            KeyCode::Esc | KeyCode::Char('q') => break,
            KeyCode::Char('c' | 'd') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            _ => {}
        }
    }
    draw(found, None, &mut drawn)?;
    drop(raw);
    if found.iter().any(|f| f.state == State::Connected) {
        eprintln!("\nStart a connected tool again to use it.");
    }
    Ok(())
}

fn next_key() -> Result<KeyEvent> {
    loop {
        match event::read()? {
            // Windows also reports when a key is let go.
            Event::Key(key) if key.kind != KeyEventKind::Release => return Ok(key),
            _ => {}
        }
    }
}

/// Draws over what it drew before. `at` is None once the choosing is over.
fn draw(found: &[Found], at: Option<usize>, drawn: &mut u16) -> Result<()> {
    let mut out = io::stderr().lock();
    if *drawn > 0 {
        queue!(out, MoveUp(*drawn))?;
    }
    queue!(out, MoveToColumn(0), Clear(ClearType::FromCursorDown))?;
    let width = terminal::size().map_or(80, |(columns, _)| usize::from(columns).max(20)) - 1;
    let names = found.iter().map(|f| f.tool.name.len()).max().unwrap_or(0);
    *drawn = 0;
    for (i, f) in found.iter().enumerate() {
        let here = at == Some(i);
        let row = format!("{} {:<names$}", if here { '>' } else { ' ' }, f.tool.name);
        let state = match &f.state {
            State::New => "",
            State::Connecting => "connecting…",
            State::Connected => "connected",
            State::Failed(why) => why,
        };
        // A line that wraps would not be drawn over.
        let state: String = state
            .chars()
            .take(width.saturating_sub(names + 5))
            .collect();
        let state = match f.state {
            State::Connected => state.dark_green(),
            State::Failed(_) => state.dark_red(),
            _ => state.dim(),
        };
        let row = if here { row.bold() } else { row.stylize() };
        write!(out, "{row}   {state}\r\n")?;
        *drawn += 1;
    }
    if let Some(at) = at {
        let enter = if found[at].state == State::Connected {
            ""
        } else {
            "Enter  connect     "
        };
        let keys: String = format!("↑ ↓  choose     {enter}Esc  done");
        let keys: String = keys.chars().take(width).collect();
        write!(out, "\r\n{}\r\n", keys.dim())?;
        *drawn += 2;
    }
    Ok(out.flush()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_connection_is_recognised() {
        let home = tempfile::tempdir().unwrap();
        for tool in &TOOLS {
            let file = home.path().join(tool.settings.last().unwrap());
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let (without, with) = match tool.saved {
                Saved::Json(key) => (
                    format!(r#"{{"{key}":{{"other":{{}}}},"said":"hubclip"}}"#),
                    format!(r#"{{"{key}":{{"hubclip":{{}}}}}}"#),
                ),
                Saved::Line(start) => ("# hubclip\n".into(), format!("a: 1\n{start}\n")),
            };
            assert!(!tool.is_connected(home.path()));
            fs::write(&file, without).unwrap();
            assert!(!tool.is_connected(home.path()), "{}", tool.name);
            fs::write(&file, with).unwrap();
            assert!(tool.is_connected(home.path()), "{}", tool.name);
            fs::remove_file(&file).unwrap();
        }
    }

    #[test]
    fn the_reason_is_one_line_that_cannot_change_the_terminal() {
        assert_eq!(last_line("one\n\u{1b}[31mtwo\n\n"), "[31mtwo");
        assert_eq!(last_line(" \n"), "it did not save the connection");
    }
}
