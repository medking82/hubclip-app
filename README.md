**English** | [简体中文](README.zh-CN.md)

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-en-dark.webp">
  <img src="docs/images/hero-en-light.webp" alt="HubClip: press the hub, the TV follows. Two computers, one keyboard, mouse and TV. Copy on one, paste on the other.">
</picture></p>

# HubClip

Two computers, one keyboard and mouse: press the button on your USB hub and the TV switches along with them. Text and pictures you copy on one computer can be pasted on the other.

<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-arm64.dmg"><img src="docs/images/download-mac-en.png" height="48" alt="Download for Mac"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x86_64.AppImage"><img src="docs/images/download-ubuntu-en.png" height="48" alt="Download for Ubuntu"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x64-Setup.exe"><img src="docs/images/download-windows-en.png" height="48" alt="Download for Windows (beta)"></a>

Free, no account, and it keeps itself up to date. The Windows version is still a beta; [what has and hasn't been tried](#what-it-works-with) is listed below.

## One press moves everything

<p><picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/flow-en-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/flow-en-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/flow-en-dark-moving.webp">
  <img src="docs/images/flow-en-light-moving.webp" alt="Animation: one press of the hub moves keyboard and mouse from computer A to computer B, and the TV then switches to computer B by itself">
</picture></p>

- Only the hub's button switches the TV. Starting a computer, plugging in a cable or waking from sleep does not.
- HubClip only watches which USB devices change. It sends nothing to the hub.

## Copy on one, paste on the other

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/share-en-dark.webp">
  <img src="docs/images/share-en-light.webp" alt="A picture copied on a PC goes to the Mac over a direct, encrypted link and can be found and pasted from HubClip there">
</picture></p>

It works right away: copy as usual, then press **Control+Command+V** on a Mac or **Ctrl+Alt+V** on Ubuntu and Windows to find the text and pictures you copied earlier.

It keeps up to 200 recent items. Text and pictures work today; files do not yet.

There is also a [command for the terminal](docs/GUIDE.md#use-it-from-the-terminal), which works on an [Ubuntu computer without a desktop](docs/GUIDE.md#ubuntu-without-a-desktop) too, and an [MCP server](docs/GUIDE.md#let-an-ai-tool-use-the-clipboard) for AI tools such as Claude, Codex and Cursor.

## Set up in a few steps

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/setup-en-dark.webp">
  <img src="docs/images/setup-en-light.webp" alt="The four steps of the setup wizard: find the TV, learn the hub button, link the other computer with six digits, start using it">
</picture></p>

The setup wizard opens by itself the first time, and you can open it again from HubClip's settings. If you only want the clipboard, there is nothing to set up. [More in the guide](docs/GUIDE.md#set-up-with-the-wizard)

## Performance

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/perf-en-dark.webp">
  <img src="docs/images/perf-en-light.webp" alt="Performance chart. Median time from the hub signal to the TV answering: Mac 0.28 seconds over 45 switches, Ubuntu 0.39 over 19, Windows beta 0.21 over 14. Below it: download size, memory, CPU and sync time.">
</picture></p>

Of 78 real switches, the TV answered 73 within half a second. The slowest took 1.3 seconds.

<details>
<summary>How this was measured</summary>

- **Switching:** times come from HubClip's log, from the first USB change the computer receives until the TV answers the command. They leave out the time from the press to that first change, and the time the TV itself stays black. One LG TV and one UGREEN CM691, with version 0.4.0 and earlier; on Windows, only early candidates of 0.4.0. Switches that did not succeed are not in these logs, so the numbers are not a success rate.
- **Download:** the 0.4.0 installers are 5.7 MB for the Mac, 6.7 MB for Ubuntu and 7.6 MB for Windows.
- **Memory and CPU:** version 0.4.0, 7 to 9 minutes after it started. Ubuntu used 12.8 MB (PSS of the background service, window closed) and the Mac 27 MB (footprint). The two methods differ, so don't compare them with each other. Over 60 seconds, CPU use was about 0.02% of one core on Ubuntu and 0.07% on the Mac. Windows was not measured.
- **Syncing:** two copies of HubClip on one Linux computer. Forty copies of about 200 bytes of text, both ways, took 1 to 9 ms; ten 3 MB pictures took 23 to 56 ms. Between two real computers, add the network. The Mac looks at its clipboard every 0.25 seconds, so copying there can add up to that much.

</details>

## Compared with other ways

<p><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/steps-en-dark.webp">
  <img src="docs/images/steps-en-light.webp" alt="Without HubClip: press the hub, find the remote, open the inputs, pick the other HDMI. With HubClip: press the hub, and keyboard, mouse and TV move together.">
</picture></p>

| | HubClip | [display-switch](https://github.com/haimgel/display-switch) | [SimpleKVM](https://github.com/fiddyschmitt/SimpleKVM) | [Deskflow](https://github.com/deskflow/deskflow) |
|---|---|---|---|---|
| What it does | Screen follows a USB switch, and the clipboard is shared | Monitor follows a USB switch | Monitor follows a USB switch or a hotkey | Shares keyboard and mouse over the network, without a switch |
| Switches an LG TV | Yes | Not stated | Not stated | Does not switch screens |
| Switches ordinary monitors | Experimental | Yes | Yes | Does not switch screens |
| Shared clipboard | Text and pictures | Not stated | Not stated | Yes |
| Systems | macOS, Ubuntu, Windows (beta) | macOS, Windows, Linux | Windows, macOS | Windows, macOS, Linux, BSD |

If you only have ordinary monitors, display-switch or SimpleKVM suits you better today. HubClip cannot transfer files; UGREEN sells a similar switch [listed with file sync and cross-screen drag](https://www.amazon.com/UGREEN-Cross-Screen-Computers-Switcher-Controller/dp/B0DPQPN72X).

The table follows each project's own page as of November 2026. "Not stated" does not mean that it cannot be done. We have not measured their speed, so this compares features only.

## What it works with

| | Works with | Tried on |
|---|---|---|
| Mac | Apple silicon, macOS 14 or later | macOS 27.3 |
| Ubuntu | 24.04 or later | 26.04 |
| Windows (beta) | 64-bit Windows 11 | One computer: setup wizard, switching the TV, sharing the clipboard |
| Hub | UGREEN CM691 | CM691 |
| TV | LG TVs with webOS | One OLED from 2025 |

On Windows, switching away and back within a few seconds used to leave the TV behind. This is fixed in 0.4.0, and the fix passed a test with simulated hub presses on a Windows computer. If the two computers are not connected in HubClip, the TV may still stay behind when you come back after about 2 seconds. Starting by itself after a login has not been tried on Windows yet.

Without such a hub or TV, you can still use the clipboard.

## Install

Do this on both computers.

### Mac with Apple silicon

1. Open the download and drag HubClip into Applications.
2. Open HubClip. macOS says it cannot check the app, because HubClip is not registered with Apple yet. Choose Done.
3. Open System Settings, then Privacy & Security. Scroll down to HubClip and choose Open Anyway. You do this only once.

### Ubuntu

1. Right-click the download, choose Properties, and turn on Executable as Program.
2. Double-click it. HubClip is now installed.

If it does not open, see the [guide](docs/GUIDE.md#ubuntu-does-not-open-the-download).

### Windows (beta)

1. Open the download. The installer is not signed, so Windows may say that it protected your PC. Choose More info, then Run anyway.
2. Choose Install.

If your browser or Windows still stops it, see the [guide](docs/GUIDE.md#windows-stops-the-download).

## Ordinary monitors

Ordinary monitors can follow the hub button on all three systems. This is experimental and hasn't been tried on a real monitor yet. On a Mac it needs Apple silicon, and some built-in HDMI ports may not pass the commands on. Turn on DDC/CI in the monitor's own menu, then set it up in the HubClip wizard once on each computer. Some monitors only take commands from the computer they're showing. HubClip then asks the other computer to switch the input, so keep both computers running and linked, with the same version of HubClip.

## Privacy

HubClip has no account and no server. What you copy travels only between your own computers, encrypted. The history stays on your computers and is not encrypted there, so a password you copied may be in it until it is cleared. HubClip clears it after each login or restart, and Clear does so at any time on both computers; pinned items stay. [More about privacy](docs/GUIDE.md#privacy)

## More

[Guide](docs/GUIDE.md) · [Report a problem](https://github.com/medking82/hubclip-app/issues) · [Taking part](CONTRIBUTING.md) · [Build it yourself](docs/DEVELOPING.md#build-it-yourself)

**Licence:** [GPL-3.0-only](LICENSE). You may use, change and share HubClip for free; if you pass on HubClip or a changed version, provide its source code under the same licence.

HubClip is an independent project. It is not connected to or approved by UGREEN, LG or any other maker.
