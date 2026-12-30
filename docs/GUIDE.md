**English** | [简体中文](GUIDE.zh-CN.md) | [Back to the start](../README.md)

# HubClip guide

- [Open and paste](#open-and-paste)
- [Set up with the wizard](#set-up-with-the-wizard)
- [Let the TV follow the button](#let-the-tv-follow-the-button)
- [Let a monitor follow the button](#let-a-monitor-follow-the-button)
- [Share the clipboard between the computers](#share-the-clipboard-between-the-computers)
- [Use it from the terminal](#use-it-from-the-terminal)
- [Let an AI tool use the clipboard](#let-an-ai-tool-use-the-clipboard)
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

**Clear** empties the history and what is on the clipboard right now, on both computers and without asking first. If the other computer is not connected, it is cleared once it is. It needs HubClip 0.4.0 or newer on both. Pinned items stay on the computer where you pinned them.

After each login or restart the history on that computer starts empty, apart from pinned items. Nothing copied before comes back from the other computer, which keeps its own history. Locking the screen, or HubClip updating itself, clears nothing. To keep the history, turn off Clear at login in the settings.

To have HubClip start with your Mac, turn on Open at login in its settings. On Ubuntu it does so by itself; to stop that, turn off Open at Login in its settings. On Windows you choose when you install it, and can change it in the settings.

![HubClip on a Mac, in light and dark](images/mac-en.webp)

![HubClip on Ubuntu, in light and dark](images/ubuntu-en.webp)

## Set up with the wizard

The wizard opens by itself on a computer where nothing is set up yet. To open it later, choose Open next to Setup in HubClip's settings. You can skip any step.

1. **On the first computer,** have the TV on and its remote at hand. HubClip lists the screens it finds; keep the ones that should follow the button. Choose Allow on the TV, then confirm the HDMI input. If the TV is not found, type its address, which its network settings show.
2. Press the hub's button four times when asked, so that HubClip knows it. Both computers must be on and joined to the hub.
3. The wizard then shows six digits. They work once, for ten minutes.
4. **On the other computer,** open HubClip, choose Join the other computer and type the digits. The TV and button settings come along, and both start sharing the clipboard. The TV asks once more; choose Allow.

Both computers need HubClip 0.4.0 or later and must be in the same network. If Windows asks whether HubClip may use the network, choose Allow.

The sections below describe the same setup by hand, with a text file. You do not need them if the wizard worked.

## Setting up by hand: the terminal and the settings file

Setting up by hand needs the terminal and a settings file. Each computer has its own settings file.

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

**On Windows** you need no terminal. Right-click the HubClip icon near the clock, choose Settings, then Open Settings Folder. If there is no file called `config.toml`, create it with Notepad; choose All files when you save, so that it does not become `config.toml.txt`. To restart HubClip, right-click the icon, choose Quit HubClip, and open it again from the Start menu.

## Let the TV follow the button

The [wizard](#set-up-with-the-wizard) does this for you. By hand, do this on both computers.

1. Add these lines to the settings file, with your TV's name or IP address and the HDMI input this computer is plugged into. The TV shows its IP address in its network settings.

   ```toml
   [tv]
   host = "tv.local"   # the TV's name or IP address
   hdmi = 2            # the input this computer is plugged into
   ```

2. Turn the TV on, run this in the terminal, and choose Allow on the TV.

   ```bash
   hubclip pair
   ```

   If the terminal does not know `hubclip`, see [Use it from the terminal](#use-it-from-the-terminal).

   Windows: restart HubClip, open its settings and choose Pair Again under Screens.

3. Restart HubClip and try the button on the hub.

## Let a monitor follow the button

Ordinary monitors can follow the hub button on all three systems. This is experimental and hasn't been tried on a real monitor yet. On a Mac it needs Apple silicon, and some built-in HDMI ports may not pass the commands on. Turn on DDC/CI in the monitor's own menu, then set it up in the HubClip wizard once on each computer. Some monitors only take commands from the computer they're showing. HubClip then asks the other computer to switch the input, so keep both computers running and linked, with the same version of HubClip. To find it again, open HubClip's settings and choose Search next to Add a Screen. Once a monitor is set up, HubClip 0.3.2 and older no longer start with that settings file; remove the monitor in the settings before going back to one of them.

## Share the clipboard between the computers

The computers recognise each other by a key file that both have. **Anyone with this file can join your clipboard**, so do not send it by mail or chat.

The [wizard](#set-up-with-the-wizard) does this for you with six digits.

If one computer starts either of two systems, such as Ubuntu and Windows, link each of them once with the wizard. For the second one, click Add Another in the settings under Clipboard to get new digits, and type them on the other system. HubClip remembers both and connects to the one that is running. It keeps the four computers or systems linked last. Press Clear while one of them is off, and that one is cleared when it next connects. This needs HubClip 0.4.0 or newer on the computer that remembers them.

By hand:

1. On one computer, run this in the terminal. It creates the key file `~/.config/hubclip/clipboard-key`.

   ```bash
   hubclip new-clipboard-key
   ```

   If the terminal does not know `hubclip`, see [Use it from the terminal](#use-it-from-the-terminal).

   On Windows there is no command for this. Use the wizard, or do this step on the Mac or the Ubuntu computer.

2. Copy the file to the same place on the other computer, with a USB stick or `scp`. Delete it from the stick afterwards. `.config` is a hidden folder: press Command+Shift+. in the Mac's Finder, or Ctrl+H in Ubuntu's Files, to see it. On Windows the file belongs in the settings folder, `%APPDATA%\HubClip`.
3. On only one of the two, add the other computer's name or IP address to the settings file:

   ```toml
   [clipboard]
   peer = "pc.local"
   ```

4. Restart HubClip on both. Copy on one and paste on the other to try it.

The computer without `peer` waits for the other one. If its firewall is on, let in TCP port 47815.

### Firewalls

If you link with the six digits and only one of the two computers has a firewall, you need not open anything: HubClip connects from the side that can. If both have one, let in TCP ports 47815 and 47816 on one of them. The first is for the clipboard, the second only for linking. HubClip 0.5.1 and newer use it; with older versions, turn off one of the firewalls while you link. The computers find each other by mDNS, UDP port 5353, which Ubuntu's firewall lets in by itself.

A port that refuses a connection is no fault by itself. HubClip opens 47816 only while it links, and 47815 only on the one computer that waits for the other.

To stop sharing, write `sync = false` below `[clipboard]`.

## Use it from the terminal

HubClip has a command for the clipboard on all three systems. It talks to the HubClip that is running, so HubClip must be open; on Ubuntu its service is enough.

Type `hubclip` and one of the commands below. If the terminal does not know it:

- **Mac:** run this line once and open a new terminal window. It gives the command its short name and needs no password.

  ```bash
  echo 'alias hubclip=/Applications/HubClip.app/Contents/MacOS/hubclip-command' >> ~/.zshrc
  ```

  If HubClip is in the Applications folder inside your home folder, write `~/Applications` in place of `/Applications`.

- **Ubuntu:** log out and in once after the first installation.
- **Windows:** this works with HubClip 0.5.1 and newer, in a new terminal window.

Scripts, and AI tools in particular, may need the full path:

| | Full path |
|---|---|
| Mac | `/Applications/HubClip.app/Contents/MacOS/hubclip-command` |
| Ubuntu | `~/.local/bin/hubclip` |
| Windows | `%LOCALAPPDATA%\Programs\HubClip\hubclip-command.exe` |

| Command | What it does |
|---|---|
| `hubclip copy "text"` | copies a text, here and on the linked computers |
| `cat notes.txt \| hubclip copy` | copies what is piped in, a text or a PNG |
| `hubclip copy --file picture.png` | copies what is in a text file or a PNG |
| `hubclip paste` | prints the newest entry; `hubclip paste > picture.png` saves a picture |
| `hubclip list` | shows the history with an id for each entry; `--json` for scripts, `-n 10` for the newest ten |
| `hubclip paste 1a2b` | prints the entry whose id begins with `1a2b` |
| `hubclip pin 1a2b`, `unpin`, `remove` | pins, unpins or removes that entry |
| `hubclip clear` | clears the history on this and the linked computers, except pinned entries |
| `hubclip link` | shows six digits to type on the other computer; `hubclip link 123456` joins one that shows them |
| `hubclip update` | looks for a new version now and installs it; HubClip starts again by itself |
| `hubclip connect` | connects the [AI tools](#let-an-ai-tool-use-the-clipboard) on this computer |
| `hubclip status` | shows where the clipboard, the hub and the TV stand |

In Windows PowerShell 5.1, text piped to the command loses Chinese and other letters outside English. Give the text in quotes or use `--file` there.

### Ubuntu without a desktop

A server or any other Ubuntu computer without a screen can share the clipboard too. It needs neither a hub nor a TV. You copy and paste there with the commands above.

1. Download the AppImage there and install it without the window:

   ```bash
   chmod +x HubClip-x86_64.AppImage
   ./HubClip-x86_64.AppImage install --headless
   ```

   If it says that FUSE is missing, put `APPIMAGE_EXTRACT_AND_RUN=1 ` in front of the second line.

2. HubClip should go on after you log out. If the installer could not arrange that by itself, it prints this command; run it once:

   ```bash
   sudo loginctl enable-linger $USER
   ```

3. Link the two computers. On the other computer, open the [wizard](#set-up-with-the-wizard) until it shows six digits, then type them on this one:

   ```bash
   hubclip link 123456
   ```

   If this computer does not know `hubclip` yet, log out and in once.

   Or run `hubclip link` here and type its digits on the other computer, in the wizard or in its terminal with `hubclip link 123456`. Both computers must be on the same network.

4. Try it: copy something on the other computer, then run `hubclip paste` here. The other way works too: `echo hello | hubclip copy` here, then paste over there.

[About firewalls](#firewalls), if the two do not find each other. The history is cleared after each restart of the computer. It can also be cleared when HubClip starts again after a new login, for example over SSH; pinned entries stay. To add the window later, run the AppImage with `install --desktop`.

## Let an AI tool use the clipboard

HubClip has an MCP server, so that Claude, Codex, Cursor and other AI tools that support MCP can use the clipboard. It is part of the command above and starts nothing on the network. The AI tool must run on a computer with HubClip; one that runs only on a website or in the cloud cannot reach it.

### Choose from a list

```bash
hubclip connect
```

It lists the AI tools on this computer. Choose one with the arrow keys and press Enter; Esc ends it. Then start the tool again. In a script, or when an AI tool does it for you, give the names: `hubclip connect claude codex`. It knows Claude Code, Codex, Hermes Agent, OpenCode, Qwen Code, Gemini CLI, GitHub Copilot CLI and Antigravity, and needs HubClip 0.5.1 or newer.

### Tools with a command

`hubclip connect` runs these lines for you. To do it by hand, run the line for your tool once. These lines are for Ubuntu. On a Mac, write `/Applications/HubClip.app/Contents/MacOS/hubclip-command` in place of `~/.local/bin/hubclip`; in PowerShell on Windows, write `"$env:LOCALAPPDATA\Programs\HubClip\hubclip-command.exe"`.

| Tool | Command | Tried |
|---|---|---|
| Claude Code | `claude mcp add -s user hubclip -- ~/.local/bin/hubclip mcp` | connected |
| Codex | `codex mcp add hubclip -- ~/.local/bin/hubclip mcp` | connected |
| Hermes Agent | `hermes mcp add hubclip --command ~/.local/bin/hubclip --args mcp` | connected |
| OpenCode | `opencode mcp add hubclip -- ~/.local/bin/hubclip mcp` | connected |
| Qwen Code | `qwen mcp add hubclip ~/.local/bin/hubclip mcp` | connected |
| Gemini CLI | `gemini mcp add -s user hubclip ~/.local/bin/hubclip mcp` | connected |
| GitHub Copilot CLI | `copilot mcp add hubclip -- ~/.local/bin/hubclip mcp` | saved, connecting not tried |
| Antigravity | `agy mcp add hubclip -- ~/.local/bin/hubclip mcp` | not tried |

"Connected" means that the tool reached HubClip and saw its functions, tried on Linux in December 2026; Codex was tried on a Mac too.

- The Codex command also covers the ChatGPT desktop app and Codex in an editor, which share its settings.
- Run the OpenCode command in your home folder, so that it applies everywhere.
- Gemini CLI starts HubClip only in folders you have told it to trust.
- Hermes Agent asks whether to enable the tools. Answer with Y; nothing is saved otherwise. In a script, put `yes |` in front of the command.
- If Hermes Agent says that the MCP package is missing, install it with `pip install 'hermes-agent[mcp]'` and add HubClip again.

### Tools with a settings file

Add this to the tool's file and start the tool again. The path is the Mac's. Always write the full path; `~` does not work here. On Ubuntu it is `/home/your-name/.local/bin/hubclip`, on Windows `C:\\Users\\your-name\\AppData\\Local\\Programs\\HubClip\\hubclip-command.exe`, with doubled backslashes.

```json
{
  "mcpServers": {
    "hubclip": {
      "command": "/Applications/HubClip.app/Contents/MacOS/hubclip-command",
      "args": ["mcp"]
    }
  }
}
```

| Tool | File | Tried |
|---|---|---|
| Claude Desktop | Settings, Developer, Edit Config | not tried |
| Cursor, Grok Build | `~/.cursor/mcp.json` | not tried |
| Windsurf, Devin | `~/.config/devin/mcp_config.json`; on Windows `%APPDATA%\devin\mcp_config.json` | not tried |
| Antigravity | `~/.gemini/config/mcp_config.json` | not tried |

**VS Code:** open the Command Palette, run **MCP: Add Server**, choose **Command (stdio)**, and enter the full path followed by `mcp`. Not tried.

### An AI tool on another computer

**Connect the tool to the HubClip on its own computer**, as above. Once the two computers are linked, that HubClip has the new copies of both, and what the tool copies reaches both. An AI tool on your Mac can so read what was copied on a server without a desktop, and the other way round.

Only if the tool's computer has no HubClip, SSH can carry the connection to one that has. You must be able to log in there with a key, without typing a password, and each session of the tool opens an SSH connection of its own. HubClip opens no network port for AI tools, so there is no way without SSH. Write your own computer in place of `server`; the path is Ubuntu's.

| Tool | Command |
|---|---|
| Claude Code | `claude mcp add -s user hubclip-server -- ssh -o BatchMode=yes -T server .local/bin/hubclip mcp` |
| Codex | `codex mcp add hubclip-server -- ssh -o BatchMode=yes -T server .local/bin/hubclip mcp` |
| Hermes Agent | `hermes mcp add hubclip-server --command ssh --args -o BatchMode=yes -T server .local/bin/hubclip mcp` |

All three connected in December 2026.

### Any other tool

If it supports MCP, look for a way to add a local or stdio server. The command is HubClip's full path, and the only argument is `mcp`. The places above are from the makers' own guides in December 2026 and may move.

### What the tool can do

The tool can list, search and read the history, copy a text, copy an earlier entry again, pin or unpin entries, look at the status, and switch the TV to this computer. It cannot remove entries, clear the history or link computers.

**It can read everything in the history, also a password you copied**, and what it reads goes to the maker of the AI tool. Clear the history first if that matters, and connect only tools you trust.

## Permissions you are asked for

- **Mac:** allow the local network, and allow reading what you copy. To paste for you, HubClip needs System & App Protection Override from macOS 27.3 (allow all apps), or Accessibility before that.
- **Ubuntu:** the first paste asks whether HubClip may control the keyboard.
- **Windows:** nothing for pasting.

Without the paste permission HubClip only copies, and you press the paste shortcut yourself.

## Privacy

- HubClip has no account, no server and no usage statistics. It talks only to your TV and your other computer, and to GitHub when it looks for a new version.
- What travels between the computers is encrypted, and only a computer with your key can join.
- An [AI tool you connect](#let-an-ai-tool-use-the-clipboard) can read the history. None is connected unless you do it.
- **The history on disk is not encrypted.** Its files can be read only by your own account. It is cleared when HubClip starts after a login, so while the computer is off it is still on the disk; press Clear before you shut down if that matters. Pinned items are never cleared by themselves, so do not pin a password.
- Copies that a password manager marks as private are not recorded. A password copied from anywhere else is recorded like any text, until the history is cleared.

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
| Linux | Ubuntu 24.04 or later. Tried only on 26.04. Other GNOME desktops need GTK 4.14 and libadwaita 1.5. Without a desktop it has been tried on one server, linked with a Mac. |
| Windows | Beta. 64-bit Windows 11, tried on two computers, one of them with a hub, a TV and a Mac beside it. Going away and back within a few seconds works since 0.4.0, tested with simulated hub presses on a Windows computer. If the two computers are not connected in HubClip, the TV may still stay behind when you come back after about 2 seconds. |
| Hub | Tried only with the UGREEN CM691. Another hub that switches the same way may work once its model is described in the settings file; see [Other hubs](DEVELOPING.md#other-hubs). |
| TV | LG TVs with webOS, tried on one, an OLED from 2025. Other TVs do not work yet. |
