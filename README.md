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

There is no ready-made download yet, so you build it. You need [Rust](https://rustup.rs). On a Mac you also need Xcode. On Ubuntu you need either Docker or the packages `libgtk-4-dev` and `libadwaita-1-dev`.

1. On each computer, get the code:

   ```bash
   git clone https://github.com/medking82/hubclip-app.git
   cd hubclip-app
   ```

2. Create `~/.config/hubclip/config.toml`:

   ```toml
   [tv]
   host = "tv.local"   # the TV's name or address
   hdmi = 2            # the input this computer is plugged into
   ```

   Without a TV, add `enabled = false` below `hdmi`.

3. On a Mac, run `macos/create-signing-identity.sh` once, in Terminal. It makes a signing certificate for HubClip on your Mac, so macOS keeps your permissions when you update.

4. Build and install. HubClip then starts whenever you log in:

   ```bash
   packaging/install.sh
   ```

5. With a TV, pair each computer and choose Allow on the TV:

   ```bash
   ~/.local/bin/hubclip pair
   ```

`packaging/uninstall.sh` removes the program and keeps your settings and history.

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

- HubClip has no account, no server and no usage statistics. It talks only to your TV and your other computer.
- What travels between the computers is encrypted, and only a computer with your key can join.
- **The history on disk is not encrypted.** Its files can be read only by your own account.
- Copies that a password manager marks as private are not recorded. A password copied from anywhere else is recorded like any text.

## Known limits

- Windows is not ready.
- Copied files are skipped; only text and pictures are kept.
- On Ubuntu the button works only after you have logged in.
- On Ubuntu, pasting into a terminal may not work, because terminals usually paste with Ctrl+Shift+V.
- If the TV or the other computer is off, the picture stays as it is.

## Taking part

Reports and ideas are welcome as issues. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you write code, and [docs/DEVELOPING.md](docs/DEVELOPING.md) for how it works.

## Licence

[GPL-3.0](LICENSE) only. You may use, change and share HubClip. If you pass on a changed version, you must offer its source under the same licence.

HubClip is an independent project. It is not connected to or approved by UGREEN, LG or any other maker. Their names are used only to say what it works with.
