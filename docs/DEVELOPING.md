# Developing HubClip

The Rust core (`crates/core`) is shared by every system. `crates/cli` is the command line and the Linux service, `crates/ffi` joins the core to the SwiftUI app in `macos/`, and `linux/` is the GTK 4 window, a separate program so the service runs on without it.

## What counts as a button press

While the hub serves the other computer it leaves a small data-link device on this one. A press removes that device and brings the whole hub up within about half a second. HubClip acts only on that sequence. Starting the computer, plugging in a cable, or waking from sleep only sets a new baseline. See `crates/core/src/detector.rs`.

Each computer switches the TV only to its own input. If the computer you switch to is off, or the TV is off, the picture stays as it is.

## Building and testing

- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.
- The Linux clipboard, away from your desktop: `xvfb-run -a cargo test -p hubclip -- --ignored`.
- `macos/build.sh` builds the Mac app on a Mac with Xcode and Rust. `swift build -c debug` adds `HubClip --snapshot folder`, which draws the interface with sample content.
- `linux/build.sh` builds the window, in a container if the GTK headers are missing.

## Icon

The icon is one drawing fitted to each system: `macos/icon.svg`, `icons/linux.svg` and `icons/windows.svg`, with `icons/small.svg` for 16 to 32 pixels and `icons/symbolic.svg` in one colour. `icons/draw.py` makes `windows.ico` from them.

## Planned: computer monitors

Only LG webOS TVs work today. The part that switches the picture is behind the `Screen` trait (`crates/core/src/screen.rs`), so other TVs and monitors can be added without touching the button detection.

How it will work:

- Switch the input over the video cable with DDC/CI (VCP code `0x60`).
- Before sending a switch command, read the monitor's capabilities and its current input. Send nothing if either read fails.
- Test against a simulated monitor that works, one that never answers, and one that does not support switching.
- Label it experimental until it has been tried on a real monitor.
