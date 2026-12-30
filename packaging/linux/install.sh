#!/bin/sh
# Puts HubClip's files in place for this user and starts it at login, unless
# the user turned that off. Runs from the folder packaging/linux/folder.sh
# makes, also inside the AppImage.
#
# usage: install.sh [--headless | --desktop]
# --headless is for a computer without a desktop: only the command line and the
# service, which then runs from the start of the computer. An update keeps it so.
set -eu
from=$(dirname "$(readlink -f "$0")")
bin="$HOME/.local/bin"
share="$HOME/.local/share"

unit="$HOME/.config/systemd/user/hubclip.service"
headless=
case "${1-}" in
--headless) headless=1 ;;
--desktop) ;;
"") ! grep -qs '^WantedBy=default.target' "$unit" || headless=1 ;;
*)
	echo "usage: install [--headless | --desktop]" >&2
	exit 2
	;;
esac

# Do not replace a working version by one that cannot run here.
"$from/hubclip" --version >/dev/null
if [ -z "$headless" ] && ldd "$from/hubclip-window" | grep -q "not found"; then
	why="HubClip needs GTK 4.14 and libadwaita 1.5, which come with Ubuntu 24.04 and later."
	notify-send -a HubClip HubClip "$why" 2>/dev/null || true
	echo "$why" >&2
	exit 1
fi

[ -e "$bin/hubclip-window" ] && first= || first=1
[ -n "$headless" ] && window= || window=hubclip-window
mkdir -p "$bin" "$share/applications" "$HOME/.config/systemd/user"
# Replace by rename: the old programs may be running.
for program in hubclip $window; do
	[ ! -e "$bin/$program" ] || cp -p "$bin/$program" "$bin/$program.previous"
	rm -f "$bin/$program.new"
	install -m 755 "$from/$program" "$bin/$program.new"
	mv "$bin/$program.new" "$bin/$program"
done
if [ -z "$headless" ]; then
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
fi
# Asked before the new file, which must not turn it on again.
login=$(systemctl --user is-enabled hubclip.service 2>/dev/null) || true
cp "$from/hubclip${headless:+-headless}.service" "$unit"
systemctl --user daemon-reload
[ "$login" = disabled ] || systemctl --user -q reenable hubclip.service
# An update runs inside the service, which this stops.
systemctl --user --no-block restart hubclip.service
if [ -n "$headless" ] && [ "$(loginctl show-user "$(id -u)" --property=Linger --value 2>/dev/null)" != yes ]; then
	# Otherwise the service ends with the last login.
	loginctl enable-linger 2>/dev/null ||
		echo "To keep HubClip running after you log out: sudo loginctl enable-linger $(id -un)" >&2
fi
# Ubuntu adds the folder at login, if it exists by then.
case ":$PATH:" in
*":$bin:"*) ;;
*) [ -z "$headless" ] || echo "Log out and in once; then the command is: hubclip" >&2 ;;
esac
