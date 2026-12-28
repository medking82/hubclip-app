#!/bin/sh
# Builds HubClip, installs it for this user and starts it at login.
set -eu
cd "$(dirname "$0")/.."
mkdir -p "$HOME/.local/bin"
# Replace by rename: the old program may be running.
install_command() {
	cargo build --release --locked -p hubclip
	rm -f "$HOME/.local/bin/hubclip.new"
	cp target/release/hubclip "$HOME/.local/bin/hubclip.new"
	mv "$HOME/.local/bin/hubclip.new" "$HOME/.local/bin/hubclip"
}
case "$(uname)" in
Darwin)
	app="$HOME/Applications/HubClip.app"
	plist="$HOME/Library/LaunchAgents/com.medking82.hubclip.plist"
	macos/build.sh
	install_command
	launchctl bootout "gui/$(id -u)/com.medking82.hubclip" 2>/dev/null || true
	mkdir -p "$HOME/Applications"
	rm -rf "$app"
	cp -R macos/build/HubClip.app "$app"
	/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
	sed "s|@HOME@|$HOME|g" packaging/com.medking82.hubclip.plist >"$plist"
	# The old service may take a moment to go.
	for _ in 1 2 3 4 5; do
		launchctl bootstrap "gui/$(id -u)" "$plist" 2>/dev/null && exit 0
		sleep 1
	done
	launchctl bootstrap "gui/$(id -u)" "$plist"
	;;
Linux)
	install_command
	linux/build.sh
	rm -f "$HOME/.local/bin/hubclip-window.new"
	cp linux/target/release/hubclip-window "$HOME/.local/bin/hubclip-window.new"
	mv "$HOME/.local/bin/hubclip-window.new" "$HOME/.local/bin/hubclip-window"
	share="$HOME/.local/share"
	mkdir -p "$share/applications"
	while read -r folder drawing name; do
		mkdir -p "$share/icons/hicolor/$folder/apps"
		cp "icons/$drawing.svg" "$share/icons/hicolor/$folder/apps/com.medking82.HubClip$name.svg"
	done <<-END
		scalable linux
		symbolic symbolic -symbolic
		16x16 small
		24x24 small
		32x32 small
	END
	gtk-update-icon-cache -qt "$share/icons/hicolor" 2>/dev/null || true
	sed "s|@HOME@|$HOME|g" packaging/com.medking82.HubClip.desktop >"$share/applications/com.medking82.HubClip.desktop"
	packaging/shortcut.sh add
	mkdir -p "$HOME/.config/systemd/user"
	cp packaging/hubclip.service "$HOME/.config/systemd/user/"
	systemctl --user daemon-reload
	systemctl --user reenable hubclip.service
	systemctl --user restart hubclip.service
	;;
esac
