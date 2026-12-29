#!/bin/sh
# Removes what install.sh put in place. Settings and history stay.
set -eu
from=$(dirname "$(readlink -f "$0")")
if [ -e /etc/udev/rules.d/60-hubclip-monitors.rules ] ||
    [ -e /etc/modules-load.d/hubclip-i2c-dev.conf ]; then
    pkexec /bin/sh -c '
        set -eu
        PATH=/usr/sbin:/usr/bin:/sbin:/bin
        export PATH
        rm -f /etc/udev/rules.d/60-hubclip-monitors.rules /etc/modules-load.d/hubclip-i2c-dev.conf
        udevadm control --reload
        # Access already given stays on a device until it is cleared. The trigger
        # gives back what other rules allow.
        ! command -v setfacl >/dev/null || for bus in /dev/i2c-*; do
            [ ! -c "$bus" ] || setfacl -b "$bus"
        done
        udevadm trigger --subsystem-match=i2c-dev --action=change
        udevadm settle --timeout=10
    ' || case $? in
        126) printf '%s\n' 'Administrator prompt dismissed. HubClip left the monitor permission files in place.' >&2 ;;
        *) printf '%s\n' 'Monitor permission cleanup did not finish. The rule, module-load file or active permission may remain.' >&2 ;;
    esac
fi
systemctl --user disable --now hubclip.service || true
rm -f "$HOME/.config/systemd/user/hubclip.service"
systemctl --user daemon-reload
"$from/shortcut.sh" remove
rm -f "$HOME"/.local/bin/hubclip "$HOME"/.local/bin/hubclip.previous \
	"$HOME"/.local/bin/hubclip-window "$HOME"/.local/bin/hubclip-window.previous \
	"$HOME/.local/share/applications/com.medking82.HubClip.desktop" \
	"$HOME"/.local/share/icons/hicolor/*/apps/com.medking82.HubClip*.svg
