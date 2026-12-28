#!/bin/sh
# Stops HubClip and removes it. Settings in ~/.config/hubclip stay.
set -eu
cd "$(dirname "$0")/.."
case "$(uname)" in
Darwin)
	launchctl bootout "gui/$(id -u)/com.medking82.hubclip" 2>/dev/null || true
	rm -f "$HOME/Library/LaunchAgents/com.medking82.hubclip.plist"
	rm -rf "$HOME/Applications/HubClip.app"
	;;
Linux) packaging/linux/uninstall.sh ;;
esac
rm -f "$HOME/.local/bin/hubclip"
