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
Linux)
	systemctl --user disable --now hubclip.service || true
	rm -f "$HOME/.config/systemd/user/hubclip.service"
	systemctl --user daemon-reload
	packaging/shortcut.sh remove
	rm -f "$HOME/.local/bin/hubclip-window" \
		"$HOME/.local/share/applications/com.medking82.HubClip.desktop" \
		"$HOME"/.local/share/icons/hicolor/*/apps/com.medking82.HubClip*.svg
	;;
esac
rm -f "$HOME/.local/bin/hubclip"
