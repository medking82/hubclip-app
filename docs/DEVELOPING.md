# Developing HubClip

The Rust core (`crates/core`) is shared by every system. `crates/cli` is the command line and the Linux service, `crates/ffi` joins the core to the SwiftUI app in `macos/`, `linux/` is the GTK 4 window, a separate program so the service runs on without it, and `crates/windows` with `windows/` is the Windows app, WPF on the .NET Framework that Windows contains. What the Linux and Windows clipboards share is `crates/core/src/service.rs`.

## What counts as a button press

While the hub serves the other computer it leaves a small data-link device on this one. A press removes that device and brings the whole hub up within about half a second. HubClip acts only on that sequence. Someone who presses again within a few seconds can be faster than the link device, above all on Windows. So each computer tells the other over the clipboard link when the hub has left it, and a hub that then arrives counts as a press too. Without that link such a quick return does not switch the TV. Starting the computer, plugging in a cable, or waking from sleep only sets a new baseline. See `crates/core/src/detector.rs`.

Each computer switches the TV only to its own input. If the computer you switch to is off, or the TV is off, the picture stays as it is.

## Build it yourself

You need [Rust](https://rustup.rs). On a Mac you also need Xcode; run `macos/create-signing-identity.sh` once, in Terminal, so that macOS keeps your permissions when you install again. On Ubuntu you need either Docker or the packages `libgtk-4-dev` and `libadwaita-1-dev`.

```bash
git clone https://github.com/medking82/hubclip-app.git
cd hubclip-app
packaging/install.sh
```

`packaging/uninstall.sh` removes it again. A copy you built does not update itself. On Windows, install Rust and the Visual Studio Build Tools and run `windows\build.ps1`; the setup program is then in `windows\build`.

## Licences

HubClip is `GPL-3.0-only`. `THIRD-PARTY.txt` lists what else is in the packages, with every licence text, and all three packages carry it with `LICENSE`. After changing a dependency or updating Rust, run `packaging/notices.py`, which needs Python 3.11 and the `rust-docs` component. A release build stops if the list lacks a dependency or was made with another version of Rust.

## Other hubs

HubClip knows a hub by its USB numbers. These are the UGREEN CM691's; another hub that also leaves a data-link device on the computer it does not serve can be described in `~/.config/hubclip/config.toml` in the same way. This has not been tried with another hub.

```toml
[hub]
vendor = 0x05e3
hub_products = [0x0610, 0x0625]  # the hub itself, its USB 2 and USB 3 halves
hub_version = 0x6604             # the hub's device version (bcdDevice)
link_product = 0x0627            # the data-link device
```

## Building and testing

- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.
- The Linux clipboard, away from your desktop: `xvfb-run -a cargo test -p hubclip -- --ignored`.
- `macos/build.sh` builds the Mac app on a Mac with Xcode and Rust. `swift build -c debug` adds `HubClip --snapshot folder`, which draws the interface with sample content.
- `linux/build.sh` builds the window, in a container if the GTK headers are missing.
- `windows/build.ps1` builds the Windows app and its setup, with Rust and the Visual Studio Build Tools. `HubClip.exe --snapshot folder` draws the interface with sample content.

## Updates and packages

`crates/core/src/update.rs` looks for `update.json` in the newest release. Its first line is an Ed25519 signature of the rest, which gives each system's file, size and SHA-256. An older or equal version is never installed. The public key is `crates/core/update-key.pub`. HubClip looks a minute after it starts and then every six hours, and installs once its window is closed and the hub has been left alone for a minute.

- **Ubuntu.** `packaging/linux/appimage.sh` compiles on Ubuntu 24.04 in Docker. The AppImage is an installer: it puts the same files in place as `packaging/install.sh`, using the system's GTK. An update runs its `install`, and the programs it replaced stay beside the new ones as `*.previous`.
- **Mac.** `macos/dmg.sh` runs on a Mac, in Terminal. The app replaces itself and is started again. macOS ties permissions to the bundle identifier and the signing certificate, so every release must be signed with the same one.
- **Windows.** `windows/build.ps1 -Release` puts `HubClip-x64-Setup.exe` in `dist`. An update runs it with `/quiet`: it asks the app to quit, replaces it, and starts it again. If that fails the old version goes on.

Only builds with `HUBCLIP_RELEASE` set update themselves; the two scripts set it. To try updating without publishing, also set `HUBCLIP_UPDATE_SOURCE` to a local web server and `HUBCLIP_UPDATE_KEY` to a test key when building.

## The command line and MCP

`crates/cli/src/client.rs` and `mcp.rs` ask the running HubClip through `crates/core/src/socket.rs`, one line of JSON each way, as the Linux window does. On a Mac and on Linux that is a Unix socket only the user can open. Windows has a port on 127.0.0.1 instead; the file `command-port` in the settings folder holds the port and a secret, which both sides prove to know. In the Mac app `crates/ffi/src/command.rs` answers, on Windows `crates/windows/src/lib.rs`, on Linux the service.

- **Without a desktop** the service has no system clipboard: what arrives is only kept in the history. `install.sh --headless` installs `hubclip-headless.service`, which starts with the computer instead of the desktop, and an update sees from the installed unit which kind it is. Without Avahi the service answers for its own `.local` name and looks up others itself.
- **MCP** is written by hand on stdio. It speaks 2026-07-28, which has no handshake, and the versions with `initialize` back to 2024-11-05. It has no tool that removes, clears or links, because text on the clipboard can come from anywhere and could talk a model into it.

## Linking and its ports

Both computers of a pair advertise themselves by mDNS and dial each other; the first connection that completes is used. Whichever side dialled then keeps the other's name as `peer` and connects to its TCP port 47815, so one firewall is never in the way. Linking itself listens on 47816 while the digits are shown, or on any free port if that one is taken, and the advertisement says which.

## Questions in the terminal

Nobody has to type yes or no. Where there is a choice, the arrow keys choose, Enter confirms and Esc leaves. Every choice can also be given as an argument, and without a terminal the command never waits for a key, so that scripts and AI tools can use it. `crates/cli/src/connect.rs` is the example.

## One copy at a time

`crates/core/src/once.rs` locks `~/.config/hubclip/running.lock` while HubClip runs. The system releases it when the program ends, so neither a crash nor the restart after an update is held up.

- **Mac.** A second copy asks the first to open its panel and quits. A new version also ends a running 0.2.0 or older, which takes no lock.
- **Ubuntu.** A second `hubclip run` stops with a message. GTK keeps the window to one: starting it again brings it to the front, or closes it if it is already in use, which is how Ctrl+Alt+V works. `hubclip-window --open`, `--settings` and `--quit` are what the menu of the icon in the top bar asks for; `crates/cli/src/tray.rs` puts it there from the service, so it stays when the window closes. Quit ends the service too, and opening the window starts it again. The installer ends a window left over from the old version.

## Clearing the history

`History::clear` in `crates/core/src/clipboard.rs` keeps pinned entries, deletes the others with their pictures, and writes the time to `cleared`. Nothing copied up to that time is taken from the other computer afterwards. If the clock turns out to have been ahead, `cleared` also notes when that was found: copies from then on count as new, and anything dated later than the present is still refused.

A copy may be on its way into the history while it is cleared. So whoever watches the clipboard calls `Service::reading` first, then looks for a queued `Board::clear`, then reads. What was read before clearing is dropped.

- **Clear** also empties the system's clipboard and has the other computer do the same, through the message `Clear` in `sync.rs`. Until that computer confirms, the file `links` says that it still owes this, so it survives a broken link and a restart. Each linked computer has its own entry, so one that is off is asked when it next connects. Versions without the capability `hubclip:clear:1` are not asked until they are updated.
- **After a login** only this computer is cleared, when HubClip starts. `crates/core/src/login.rs` says which login it is: on Ubuntu the boot and logind's desktop session, on the Mac the boot and the security session, on Windows the time of the login. The file `login` holds the last one seen. An update, a crash or unlocking the screen changes none of them. The first start of a version that has this only notes the login.

## Starting at login on the Mac

`LoginItem.swift` has one switch for two ways of starting, and only one is ever on. A copy installed by `packaging/install.sh` has the LaunchAgent `com.medking82.hubclip`; the switch edits `RunAtLoad` and `KeepAlive` in its file. launchd reads the file at the next login, so the running copy goes on and is still restarted after a crash. Without that file, HubClip is a login item of macOS. Running `packaging/install.sh` again turns starting at login back on.

## Size on screen

One rule for every system. It counts logical pixels (points on the Mac, effective pixels on Windows), after the system's scaling, and only the part of the screen that menu bars, docks and taskbars leave free. `W` and `H` are that part's width and height.

| | Rule | 1280×626 | 1920×986 | 2560×1326 | 3840×2046 |
|---|---|---|---|---|---|
| Panel width | 0.21 `W`, from 360 to 400 | 360 | 400 | 400 | 400 |
| Panel height | 0.46 `H`, from 400 to 560, never over 0.7 `H` | 400 | 454 | 560 | 560 |
| Settings height | its content, up to 640 and 0.7 `H`; the rest scrolls | 438 | 640 | 640 | 640 |

- The columns are what 720p, 1080p, 1440p and 4K leave free at 100%. A 4K screen at 200% counts as 1920×1080, and at 150% as 2560×1440.
- Text and controls keep their size. A larger screen shows more entries, up to the limit, and not larger ones. Pictures in the list are a quarter of the panel's height.
- While opacity is being changed the panel shows next to the settings, 12 away on the roomier side and level with their top. If there is no room it goes behind them, never in front.

On the Mac this is `macos/Sources/HubClip/Fit.swift`, and `--snapshot` draws these four screens. On Windows it is `windows/src/Fit.cs`, the settings height includes the title bar, and `--snapshot` draws 1080p, 1440p and 4K at 100, 150 and 200%.

Ubuntu's window has two columns, so it is wider: 0.38 of the screen's width, from 640 to 760. This is `linux/src/fit.rs`. Wayland tells a program neither the free part nor which screen its window will open on, so it subtracts GNOME's top bar and suits the smallest screen connected. Settings open inside the window, which stays in sight around them while opacity changes. Pictures in the list keep their size, because the right column shows the chosen one large.

## Icon

The icon is one drawing fitted to each system: `macos/icon.svg`, `icons/linux.svg` and `icons/windows.svg`, with `icons/small.svg` for 16 to 32 pixels and `icons/symbolic.svg` in one colour. `icons/tray-*.svg` are the hub and its lights for Ubuntu's top bar, used where a TV follows the hub. `icons/draw.py` makes `windows.ico` from them.

## Ordinary monitors

HubClip switches a monitor's input over the video cable with DDC/CI (VCP code `0x60`). Monitors and the LG TV are both a `Screen` (`crates/core/src/screen.rs`), so the button detection knows nothing of either. `crates/core/src/monitor` finds monitors on each system and holds the only code that talks to them.

- It reads the current input before it sends a switch command, and sends nothing if that read fails.
- It reads only the current input, the capabilities string and the EDID, and sets nothing but the input.
- The tests use simulated monitors: one that works, one that never answers, one that does not support switching.
- It stays labelled experimental until it has been tried on a real monitor.
