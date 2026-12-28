#!/bin/sh
# Puts HubClip's files in place for this user and starts it at login, unless
# the user turned that off. Runs from the folder packaging/linux/folder.sh
# makes, also inside the AppImage.
set -eu
from=$(dirname "$(readlink -f "$0")")
bin="$HOME/.local/bin"
share="$HOME/.local/share"

# Do not replace a working version by one that cannot run here.
"$from/hubclip" --version >/dev/null
if ldd "$from/hubclip-window" | grep -q "not found"; then
	why="HubClip needs GTK 4.14 and libadwaita 1.5, which come with Ubuntu 24.04 and later."
	notify-send -a HubClip HubClip "$why" 2>/dev/null || true
	echo "$why" >&2
	exit 1
fi

[ -e "$bin/hubclip-window" ] && first= || first=1
mkdir -p "$bin" "$share/applications" "$HOME/.config/systemd/user"
# Replace by rename: the old programs may be running.
for program in hubclip hubclip-window; do
	[ ! -e "$bin/$program" ] || cp -p "$bin/$program" "$bin/$program.previous"
	rm -f "$bin/$program.new"
	install -m 755 "$from/$program" "$bin/$program.new"
	mv "$bin/$program.new" "$bin/$program"
done
# A window of the old version would keep answering in place of the new one.
pkill -x -u "$(id -u)" hubclip-window || true
cp -r "$from/icons/." "$share/icons/hicolor/" 2>/dev/null || {
	mkdir -p "$share/icons/hicolor"
	cp -r "$from/icons/." "$share/icons/hicolor/"
}
# A running desktop looks for new icons only if this folder changed.
touch "$share/icons/hicolor"
gtk-update-icon-cache -qt "$share/icons/hicolor" 2>/dev/null || true
sed "s|@HOME@|$HOME|g" "$from/com.medking82.HubClip.desktop" >"$share/applications/com.medking82.HubClip.desktop"
# Only once: whoever removes the shortcut does not want it back.
[ -z "$first" ] || "$from/shortcut.sh" add
# Asked before the new file, which must not turn it on again.
login=$(systemctl --user is-enabled hubclip.service 2>/dev/null) || true
cp "$from/hubclip.service" "$HOME/.config/systemd/user/"
systemctl --user daemon-reload
[ "$login" = disabled ] || systemctl --user -q reenable hubclip.service
# An update runs inside the service, which this stops.
systemctl --user --no-block restart hubclip.service
