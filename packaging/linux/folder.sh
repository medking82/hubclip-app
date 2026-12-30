#!/bin/sh
# Gathers everything Linux needs in one folder.
# usage: packaging/linux/folder.sh <hubclip> <hubclip-window> <folder>
set -eu
root=$(dirname "$(readlink -f "$0")")/../..
rm -rf "$3"
mkdir -p "$3"
cp "$1" "$3/hubclip"
cp "$2" "$3/hubclip-window"
cp "$root"/packaging/linux/install.sh "$root"/packaging/linux/uninstall.sh \
	"$root"/packaging/linux/shortcut.sh "$root"/packaging/linux/hubclip.service \
	"$root"/packaging/linux/hubclip-headless.service \
	"$root"/packaging/linux/com.medking82.HubClip.desktop "$3"
while read -r size drawing name; do
	mkdir -p "$3/icons/$size/apps"
	cp "$root/icons/$drawing.svg" "$3/icons/$size/apps/com.medking82.HubClip$name.svg"
done <<END
scalable linux
symbolic symbolic -symbolic
symbolic tray-hub -tray-hub-symbolic
symbolic tray-here -tray-here-symbolic
symbolic tray-away -tray-away-symbolic
16x16 small
24x24 small
32x32 small
END
