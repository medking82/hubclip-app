#!/bin/sh
# Adds or removes GNOME's custom shortcut Ctrl+Alt+V for the window. Other
# custom shortcuts are kept, and one the user changed is not reset.
set -eu
keys=org.gnome.settings-daemon.plugins.media-keys
path=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/hubclip/
list=$(gsettings get $keys custom-keybindings 2>/dev/null) || exit 0
case "$1" in
add)
	case "$list" in *"'$path'"*) exit 0 ;; esac
	entry="$keys.custom-keybinding:$path"
	gsettings set "$entry" name HubClip
	gsettings set "$entry" command "$HOME/.local/bin/hubclip-window"
	gsettings set "$entry" binding '<Control><Alt>v'
	case "$list" in
	*"[]"*) new="['$path']" ;;
	*) new="${list%]}, '$path']" ;;
	esac
	gsettings set $keys custom-keybindings "$new"
	;;
remove)
	new=$(printf %s "$list" | sed "s|, '$path'||; s|'$path', ||; s|'$path'||")
	[ "$new" = "[]" ] && new='@as []'
	gsettings set $keys custom-keybindings "$new"
	gsettings reset-recursively "$keys.custom-keybinding:$path"
	;;
esac
