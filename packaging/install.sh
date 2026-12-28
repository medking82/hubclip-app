#!/bin/sh
# Builds HubClip, installs it for this user and starts it at login.
set -eu
cd "$(dirname "$0")/.."
case "$(uname)" in
Darwin)
	app="$HOME/Applications/HubClip.app"
	plist="$HOME/Library/LaunchAgents/com.medking82.hubclip.plist"
	macos/build.sh
	cargo build --release --locked -p hubclip
	mkdir -p "$HOME/.local/bin"
	# Replace by rename: the old program may be running.
	cp target/release/hubclip "$HOME/.local/bin/hubclip.new"
	mv "$HOME/.local/bin/hubclip.new" "$HOME/.local/bin/hubclip"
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
	cargo build --release --locked -p hubclip
	linux/build.sh
	packaging/linux/folder.sh target/release/hubclip linux/target/release/hubclip-window target/hubclip-linux
	target/hubclip-linux/install.sh
	;;
esac
