**English** | [简体中文](README.zh-CN.md)

# HubClip

One app for two computers that share a USB hub with a switch button.

- **The TV follows the button.** Press the button on the hub and the TV switches to the HDMI input of the computer that now has your keyboard and mouse.
- **One clipboard for both computers.** Copy text or a picture on one, paste it on the other. The last 5 to 200 copies are kept, with search and pins.

![HubClip on Ubuntu, in light and dark](docs/images/ubuntu-en.png)

![HubClip on a Mac, in light and dark](docs/images/mac-en.png)

## What it works with

| | |
|---|---|
| Computers | Ubuntu with GNOME (tried on 26.04), and Mac (tried on macOS 27.3; built for 14 and later). Windows is not ready. |
| Hub | Tried only with the UGREEN CM691. Another hub can be described in the settings if it behaves the same way. |
| TV | LG TVs with webOS (tried on one, an OLED from 2025). Other TVs and computer monitors do not work yet. |

You can use the clipboard without a TV, and the TV without the clipboard.

## Install

Download the newest version from [Releases](https://github.com/medking82/hubclip-app/releases/latest). It updates itself afterwards; you can turn that off in the settings.

### Ubuntu

1. Download `HubClip-x86_64.AppImage`, allow it to run and open it:

   ```bash
   chmod +x HubClip-x86_64.AppImage
   ./HubClip-x86_64.AppImage
   ```

2. That installs HubClip for you, without a password, and starts it whenever you log in. You can delete the download.

It needs Ubuntu 24.04 or later, or another GNOME desktop with GTK 4.14 and libadwaita 1.5. To remove it, run the AppImage with `uninstall`. Your settings and history stay.

### Mac with Apple silicon

1. Open `HubClip-arm64.dmg` and drag HubClip into Applications.
2. Open HubClip. macOS says that it cannot check the app, because HubClip is not registered with Apple. Choose Done.
3. Open System Settings, then Privacy & Security. Scroll down to the line about HubClip, choose Open Anyway and confirm. You do this only once.
4. In HubClip's settings, turn on Open at login.

To remove it, quit HubClip and move it to the Trash.

## Set up

Without any settings HubClip keeps a clipboard history on each computer. The rest goes into `~/.config/hubclip/config.toml`, a file you create. Restart HubClip after changing it.

The commands below are written for Ubuntu, where the program is `~/.local/bin/hubclip`. On a Mac it is `/Applications/HubClip.app/Contents/MacOS/hubclip-command`.

### Let the TV follow the button

1. Do this on each computer:

   ```toml
   [tv]
   host = "tv.local"   # the TV's name or address
   hdmi = 2            # the input this computer is plugged into
   ```

2. Pair, and choose Allow on the TV:

   ```bash
   hubclip pair
   ```

### Share the clipboard

1. On one computer, run `hubclip new-clipboard-key`. Copy `~/.config/hubclip/clipboard-key` to the same place on the other, over a safe path such as `scp`. Anyone with this file can join your clipboard.
2. On one of the two, add the other's name to `config.toml`:

   ```toml
   [clipboard]
   peer = "pc.local"
   ```

3. Restart HubClip on both. The computer without `peer` waits on TCP port 47815, so its firewall must let that in.

To stop sharing, set `sync = false` below `[clipboard]`.

### Permissions

- **Mac:** allow the local network, and allow reading what you copy. To paste for you, HubClip needs System & App Protection Override from macOS 27.3 (allow all apps), or Accessibility before that.
- **Ubuntu:** the first paste asks whether HubClip may control the keyboard.

Without the paste permission HubClip only copies, and you press the paste shortcut yourself.

## Use

| | Ubuntu | Mac |
|---|---|---|
| Open | Ctrl+Alt+V | Control-Command-V, or the menu bar icon |
| Paste | Return or double-click | Return or double-click |
| Paste one of the first nine | Ctrl+1 to 9 | Command-1 to 9 |
| Several in order | not yet | yes |

`hubclip status` shows where the hub is and what the TV shows. `hubclip show` switches the TV to this computer.

## Privacy

- HubClip has no account, no server and no usage statistics. It talks only to your TV and your other computer, and to GitHub when it looks for a new version.
- What travels between the computers is encrypted, and only a computer with your key can join.
- **The history on disk is not encrypted.** Its files can be read only by your own account.
- Copies that a password manager marks as private are not recorded. A password copied from anywhere else is recorded like any text.

## Updates

HubClip looks for a new version a minute after it starts and then every six hours. It installs one only if it carries HubClip's signature, and waits until its window is closed and the hub has been left alone for a minute. Settings, history and permissions stay.

## Known limits

- Windows is not ready.
- Copied files are skipped; only text and pictures are kept.
- On Ubuntu the button works only after you have logged in.
- On Ubuntu, pasting into a terminal may not work, because terminals usually paste with Ctrl+Shift+V.
- If the TV or the other computer is off, the picture stays as it is.

## Build it yourself

You need [Rust](https://rustup.rs). On a Mac you also need Xcode; run `macos/create-signing-identity.sh` once, in Terminal, so that macOS keeps your permissions when you install again. On Ubuntu you need either Docker or the packages `libgtk-4-dev` and `libadwaita-1-dev`.

```bash
git clone https://github.com/medking82/hubclip-app.git
cd hubclip-app
packaging/install.sh
```

`packaging/uninstall.sh` removes it again. A copy you built does not update itself.

## Taking part

Reports and ideas are welcome as issues. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you write code, and [docs/DEVELOPING.md](docs/DEVELOPING.md) for how it works.

## Licence

[GPL-3.0](LICENSE) only. You may use, change and share HubClip. If you pass on a changed version, you must offer its source under the same licence.

HubClip is an independent project. It is not connected to or approved by UGREEN, LG or any other maker. Their names are used only to say what it works with.
