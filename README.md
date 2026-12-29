**English** | [简体中文](README.zh-CN.md)

# HubClip

Two computers, one keyboard and mouse: press the button on your USB hub and the TV switches along with them. Text and pictures you copy on one computer can be pasted on the other.

![Press the hub's button, and keyboard, mouse and TV move to the other computer; the text and pictures you copied are on both](docs/images/overview-en.png)

## Download

<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-arm64.dmg"><img src="docs/images/download-mac-en.png" height="48" alt="Download for Mac"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x86_64.AppImage"><img src="docs/images/download-ubuntu-en.png" height="48" alt="Download for Ubuntu"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x64-Setup.exe"><img src="docs/images/download-windows-en.png" height="48" alt="Download for Windows (beta)"></a>

Free, no account, and it keeps itself up to date.

**The Windows version is a beta.** The setup wizard, switching the TV with the hub and sharing the clipboard have been tried on one Windows 11 computer with one TV, one hub and a Mac. Going away and back within a few seconds has only been simulated, and starting with Windows has not been tried after a real login yet.

**What it works with today:**

- **Computers:** a Mac with Apple silicon (macOS 14 or later), Ubuntu 24.04 or later, or 64-bit Windows 11 (beta)
- **Hub:** tried only with the UGREEN CM691
- **TV:** LG TVs with webOS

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

## Start using it

It works right away: copy as usual, then press **Control+Command+V** on a Mac or **Ctrl+Alt+V** on Ubuntu and Windows to find the text and pictures you copied earlier.

The other two features need setting up once. On a new computer the setup wizard opens by itself and takes you through it: it finds the TV and its HDMI input, learns the hub's button and links your other computer with six digits. You can skip any step, and open the wizard again from HubClip's settings. More in the guide:

- [Let the TV follow the button](docs/GUIDE.md#let-the-tv-follow-the-button)
- [Share the clipboard between the computers](docs/GUIDE.md#share-the-clipboard-between-the-computers)

## Ordinary monitors

Ordinary monitors can follow the hub button on Ubuntu. This is experimental and hasn't been tried on a real monitor yet. Turn on DDC/CI in the monitor's own menu, then set it up in the HubClip wizard once on each computer. Some monitors only take commands from the computer they're showing. HubClip then asks the other computer to switch the input, so keep both computers running and linked. For now the other computer has to run Ubuntu too.

## Privacy

HubClip has no account and no server. What you copy travels only between your own computers, encrypted. The history stays on your computers and is not encrypted there, so a password you copied may be in it until it is cleared. HubClip clears it after each login or restart, and Clear does so at any time on both computers; pinned items stay. [More about privacy](docs/GUIDE.md#privacy)

## More

[Guide](docs/GUIDE.md) · [Report a problem](https://github.com/medking82/hubclip-app/issues) · [Taking part](CONTRIBUTING.md) · [Build it yourself](docs/DEVELOPING.md#build-it-yourself) · [GPL-3.0 licence](LICENSE)

HubClip is an independent project. It is not connected to or approved by UGREEN, LG or any other maker.
