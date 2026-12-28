**English** | [简体中文](GUIDE.zh-CN.md) | [Back to the start](../README.md)

# HubClip guide

- [Open and paste](#open-and-paste)
- [Let the TV follow the button](#let-the-tv-follow-the-button)
- [Share the clipboard between the computers](#share-the-clipboard-between-the-computers)
- [Permissions you are asked for](#permissions-you-are-asked-for)
- [Privacy](#privacy)
- [Updating and removing](#updating-and-removing)
- [If something does not work](#if-something-does-not-work)
- [What it works with](#what-it-works-with)

## Open and paste

| | Mac | Ubuntu | Windows (beta) |
|---|---|---|---|
| Open | Control+Command+V, or the menu bar icon | Ctrl+Alt+V, or the icon in the top bar | Ctrl+Alt+V, or the icon near the clock |
| Paste the selected one | Return or double-click | Return or double-click | Enter or double-click |
| Paste one of the first nine | Command+1 to 9 | Ctrl+1 to 9 | Ctrl+1 to 9 |
| Several in order | yes | not yet | yes |

The last 5 to 200 copies are kept; choose how many in the settings. Pinned ones always stay.

To have HubClip start with your Mac, turn on Open at login in its settings. On Ubuntu it does so by itself; to stop that, turn off Open at Login in its settings. On Windows you choose when you install it, and can change it in the settings.

![HubClip on a Mac, in light and dark](images/mac-en.png)

![HubClip on Ubuntu, in light and dark](images/ubuntu-en.png)

## Before you set up: the terminal and the settings file

Both features below need the terminal and a settings file. Each computer has its own settings file.

1. Open Terminal. On a Mac it is in Applications, Utilities; on Ubuntu it is in the app list.
2. Paste this and press Return. It creates the settings file, leaves an existing one as it is, and opens it in a text editor.

   Mac:

   ```bash
   mkdir -p ~/.config/hubclip && touch ~/.config/hubclip/config.toml && open -e ~/.config/hubclip/config.toml
   ```

   Ubuntu:

   ```bash
   mkdir -p ~/.config/hubclip && touch ~/.config/hubclip/config.toml && xdg-open ~/.config/hubclip/config.toml
   ```

Changes count once you save the file and restart HubClip. On a Mac, quit HubClip and open it again. On Ubuntu, run `systemctl --user restart hubclip` in the terminal.

**On Windows** you need no terminal. Right-click the HubClip icon near the clock, choose Settings, then Open Settings Folder. If there is no file called `config.toml`, create it with Notepad; choose All files when you save, so that it does not become `config.toml.txt`. To restart HubClip, right-click the icon, choose Quit HubClip, and open it again from the Start menu. Both features below are untested on Windows.

## Let the TV follow the button

Do this on both computers.

1. Add these lines to the settings file, with your TV's name or IP address and the HDMI input this computer is plugged into. The TV shows its IP address in its network settings.

   ```toml
   [tv]
   host = "tv.local"   # the TV's name or IP address
   hdmi = 2            # the input this computer is plugged into
   ```

2. Turn the TV on, run this in the terminal, and choose Allow on the TV.

   Mac:

   ```bash
   /Applications/HubClip.app/Contents/MacOS/hubclip-command pair
   ```

   Ubuntu:

   ```bash
   ~/.local/bin/hubclip pair
   ```

   Windows: restart HubClip, open its settings and choose Pair Again under TV.

3. Restart HubClip and try the button on the hub.

## Share the clipboard between the computers

The computers recognise each other by a key file that both have. **Anyone with this file can join your clipboard**, so do not send it by mail or chat.

1. On one computer, run this in the terminal. It creates the key file `~/.config/hubclip/clipboard-key`.

   Mac:

   ```bash
   /Applications/HubClip.app/Contents/MacOS/hubclip-command new-clipboard-key
   ```

   Ubuntu:

   ```bash
   ~/.local/bin/hubclip new-clipboard-key
   ```

   The Windows version cannot create the key yet, so do this on the Mac or the Ubuntu computer.

2. Copy the file to the same place on the other computer, with a USB stick or `scp`. Delete it from the stick afterwards. `.config` is a hidden folder: press Command+Shift+. in the Mac's Finder, or Ctrl+H in Ubuntu's Files, to see it. On Windows the file belongs in the settings folder, `%APPDATA%\HubClip`.
3. On only one of the two, add the other computer's name or IP address to the settings file:

   ```toml
   [clipboard]
   peer = "pc.local"
   ```

4. Restart HubClip on both. Copy on one and paste on the other to try it.

The computer without `peer` waits for the other one. If its firewall is on, let in TCP port 47815.

To stop sharing, write `sync = false` below `[clipboard]`.

## Permissions you are asked for

- **Mac:** allow the local network, and allow reading what you copy. To paste for you, HubClip needs System & App Protection Override from macOS 27.3 (allow all apps), or Accessibility before that.
- **Ubuntu:** the first paste asks whether HubClip may control the keyboard.
- **Windows:** nothing for pasting.

Without the paste permission HubClip only copies, and you press the paste shortcut yourself.

## Privacy

- HubClip has no account, no server and no usage statistics. It talks only to your TV and your other computer, and to GitHub when it looks for a new version.
- What travels between the computers is encrypted, and only a computer with your key can join.
- **The history on disk is not encrypted.** Its files can be read only by your own account.
- Copies that a password manager marks as private are not recorded. A password copied from anywhere else is recorded like any text.

## Updating and removing

HubClip looks for new versions and installs them by itself, while you are not using it. It installs only versions that carry HubClip's signature. Settings, history and permissions stay. You can turn this off in the settings.

To remove it:

- **Mac:** quit HubClip and move it to the Trash.
- **Ubuntu:** in the terminal, go to the folder with the download and run `./HubClip-x86_64.AppImage uninstall`. If you deleted the file, download it again.
- **Windows:** open Settings, Apps, Installed apps, and uninstall HubClip there. It asks whether to delete your settings and history too.

On a Mac and on Ubuntu your settings and history stay on the computer.

## If something does not work

### Ubuntu does not open the download

In the terminal, go to your downloads folder and run:

```bash
chmod +x HubClip-x86_64.AppImage
./HubClip-x86_64.AppImage
```

If it says that GTK or libadwaita is missing, the system is too old. HubClip needs Ubuntu 24.04 or later.

### Windows stops the download

HubClip's Windows installer is not signed yet, so Windows does not know who made it. Continue only with a file from [HubClip's release page](https://github.com/medking82/hubclip-app/releases/latest).

- **The browser holds the file back:** open the list of downloads and choose to keep the file.
- **"Windows protected your PC":** choose More info, then Run anyway.
- **Smart App Control blocks it:** there is no way to allow a single app, so HubClip cannot be installed on that computer for now.

### The TV does not follow the button

- If the TV or the computer you switch to is off, the picture stays as it is.
- On Ubuntu the button works only after you have logged in.
- `hubclip status` in the terminal shows where the hub is and what the TV shows. Use the full command from pairing above, with `status` in place of `pair`. With `show` it switches the TV to this computer.

### Something is missing or does not paste

- Copied files are skipped; only text and pictures are kept.
- On Ubuntu, pasting into a terminal may not work, because terminals usually paste with Ctrl+Shift+V.
- On Windows, HubClip cannot paste into programs that run as administrator.

## What it works with

| | |
|---|---|
| Mac | Apple silicon, macOS 14 or later. Tried only on macOS 27.3. |
| Linux | Ubuntu 24.04 or later. Tried only on 26.04. Other GNOME desktops need GTK 4.14 and libadwaita 1.5. |
| Windows | Beta. 64-bit Windows 11, tried on one laptop, without a hub, a TV or a second computer. |
| Hub | Tried only with the UGREEN CM691. Another hub that switches the same way may work once its model is described in the settings file; see [Other hubs](DEVELOPING.md#other-hubs). |
| TV | LG TVs with webOS, tried on one, an OLED from 2025. Other TVs and computer monitors do not work yet. |
