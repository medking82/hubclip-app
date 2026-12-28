**English** | [简体中文](README.zh-CN.md)

# HubClip

Two computers, one keyboard and mouse: press the button on your USB hub and the TV switches along with them. Text and pictures you copy on one computer can be pasted on the other.

![Press the hub's button, and keyboard, mouse and TV move to the other computer; the text and pictures you copied are on both](docs/images/overview-en.png)

## Download

<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-arm64.dmg"><img src="docs/images/download-mac-en.png" height="48" alt="Download for Mac"></a>
<a href="https://github.com/medking82/hubclip-app/releases/latest/download/HubClip-x86_64.AppImage"><img src="docs/images/download-ubuntu-en.png" height="48" alt="Download for Ubuntu"></a>

Free, no account, and it keeps itself up to date. A Windows version is being worked on and cannot be downloaded yet.

**What it works with today:**

- **Computers:** a Mac with Apple silicon (macOS 14 or later), or Ubuntu 24.04 or later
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

## Start using it

It works right away: copy as usual, then press **Control+Command+V** on a Mac or **Ctrl+Alt+V** on Ubuntu to find the text and pictures you copied earlier.

The other two features need setting up once. For now that means editing a text file and typing a few commands; the guide takes you through it:

- [Let the TV follow the button](docs/GUIDE.md#let-the-tv-follow-the-button)
- [Share the clipboard between the computers](docs/GUIDE.md#share-the-clipboard-between-the-computers)

## Privacy

HubClip has no account and no server. What you copy travels only between your own computers, encrypted. The history stays on your computers and is not encrypted there, so a password you copied may be in it. [More about privacy](docs/GUIDE.md#privacy)

## More

[Guide](docs/GUIDE.md) · [Report a problem](https://github.com/medking82/hubclip-app/issues) · [Taking part](CONTRIBUTING.md) · [Build it yourself](docs/DEVELOPING.md#build-it-yourself) · [GPL-3.0 licence](LICENSE)

HubClip is an independent project. It is not connected to or approved by UGREEN, LG or any other maker.
