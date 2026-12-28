# Developing HubClip

The Rust core (`crates/core`) is shared by every system. `crates/cli` is the command line and the Linux service, `crates/ffi` joins the core to the SwiftUI app in `macos/`, `linux/` is the GTK 4 window, a separate program so the service runs on without it, and `crates/windows` with `windows/` is the Windows app, WPF on the .NET Framework that Windows contains. What the Linux and Windows clipboards share is `crates/core/src/service.rs`.

## What counts as a button press

While the hub serves the other computer it leaves a small data-link device on this one. A press removes that device and brings the whole hub up within about half a second. HubClip acts only on that sequence. Starting the computer, plugging in a cable, or waking from sleep only sets a new baseline. See `crates/core/src/detector.rs`.

Each computer switches the TV only to its own input. If the computer you switch to is off, or the TV is off, the picture stays as it is.

## Build it yourself

You need [Rust](https://rustup.rs). On a Mac you also need Xcode; run `macos/create-signing-identity.sh` once, in Terminal, so that macOS keeps your permissions when you install again. On Ubuntu you need either Docker or the packages `libgtk-4-dev` and `libadwaita-1-dev`.

```bash
git clone https://github.com/medking82/hubclip-app.git
cd hubclip-app
packaging/install.sh
```

`packaging/uninstall.sh` removes it again. A copy you built does not update itself. On Windows, install Rust and the Visual Studio Build Tools and run `windows\build.ps1`; the setup program is then in `windows\build`.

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

## One copy at a time

`crates/core/src/once.rs` locks `~/.config/hubclip/running.lock` while HubClip runs. The system releases it when the program ends, so neither a crash nor the restart after an update is held up.

- **Mac.** A second copy asks the first to open its panel and quits. A new version also ends a running 0.2.0 or older, which takes no lock.
- **Ubuntu.** A second `hubclip run` stops with a message. GTK keeps the window to one: starting it again brings it to the front, or closes it if it is already in use, which is how Ctrl+Alt+V works. The installer ends a window left over from the old version.

## Icon

The icon is one drawing fitted to each system: `macos/icon.svg`, `icons/linux.svg` and `icons/windows.svg`, with `icons/small.svg` for 16 to 32 pixels and `icons/symbolic.svg` in one colour. `icons/draw.py` makes `windows.ico` from them.

## Planned: computer monitors

Only LG webOS TVs work today. The part that switches the picture is behind the `Screen` trait (`crates/core/src/screen.rs`), so other TVs and monitors can be added without touching the button detection.

How it will work:

- Switch the input over the video cable with DDC/CI (VCP code `0x60`).
- Before sending a switch command, read the monitor's capabilities and its current input. Send nothing if either read fails.
- Test against a simulated monitor that works, one that never answers, and one that does not support switching.
- Label it experimental until it has been tried on a real monitor.
