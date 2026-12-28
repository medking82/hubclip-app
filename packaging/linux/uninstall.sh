#!/bin/sh
# Removes what install.sh put in place. Settings and history stay.
set -eu
from=$(dirname "$(readlink -f "$0")")
systemctl --user disable --now hubclip.service || true
rm -f "$HOME/.config/systemd/user/hubclip.service"
systemctl --user daemon-reload
"$from/shortcut.sh" remove
rm -f "$HOME"/.local/bin/hubclip "$HOME"/.local/bin/hubclip.previous \
	"$HOME"/.local/bin/hubclip-window "$HOME"/.local/bin/hubclip-window.previous \
	"$HOME/.local/share/applications/com.medking82.HubClip.desktop" \
	"$HOME"/.local/share/icons/hicolor/*/apps/com.medking82.HubClip*.svg
