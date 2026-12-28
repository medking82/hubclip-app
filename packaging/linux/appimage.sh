#!/bin/sh
# Builds dist/HubClip-x86_64.AppImage. Everything is compiled on Ubuntu 24.04,
# so it runs there and on anything newer. GTK is not packed in: every GNOME
# desktop has it, with the person's fonts, theme and input method.
set -eu
cd "$(dirname "$0")/../.."
docker build -q -t hubclip-release - >/dev/null <<'END'
FROM ubuntu:24.04
RUN apt-get -qq update && DEBIAN_FRONTEND=noninteractive apt-get -qq install -y --no-install-recommends gcc libc6-dev pkg-config libgtk-4-dev libadwaita-1-dev squashfs-tools >/dev/null
END
build=target/appimage
mkdir -p "$build/bin" dist
toolchain=$(rustc --print sysroot)
registry=${CARGO_HOME:-$HOME/.cargo}/registry
# The part that mounts an AppImage: a separate program, MIT, from the AppImage project.
runtime=$build/runtime-x86_64
[ -e "$runtime" ] || {
	curl -fsSL -o "$runtime.new" https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64
	mv "$runtime.new" "$runtime"
}
inside() {
	docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/hubclip" -w /hubclip \
		-v "$toolchain:/rust:ro" -v "$registry:/cargo/registry" \
		-e CARGO_HOME=/cargo -e PATH=/rust/bin:/usr/bin:/bin -e CARGO_TARGET_DIR="/hubclip/$build/cargo" \
		-e HUBCLIP_RELEASE=1 -e HUBCLIP_UPDATE_SOURCE -e HUBCLIP_UPDATE_KEY \
		hubclip-release "$@"
}
[ -n "${HUBCLIP_UPDATE_SOURCE-}" ] || unset HUBCLIP_UPDATE_SOURCE
inside cargo build --release --locked -p hubclip
inside cargo build --release --locked --manifest-path linux/Cargo.toml
strip -o "$build/bin/hubclip" "$build/cargo/release/hubclip"
strip -o "$build/bin/hubclip-window" "$build/cargo/release/hubclip-window"

dir=$build/HubClip.AppDir
rm -rf "$dir"
packaging/linux/folder.sh "$build/bin/hubclip" "$build/bin/hubclip-window" "$dir/hubclip"
cp packaging/linux/AppRun LICENSE "$dir"
sed 's|@HOME@/.local/bin/hubclip-window|AppRun|' packaging/linux/com.medking82.HubClip.desktop >"$dir/com.medking82.HubClip.desktop"
cp icons/linux.svg "$dir/com.medking82.HubClip.svg"
ln -s com.medking82.HubClip.svg "$dir/.DirIcon"
rm -f "$build/files"
inside mksquashfs "$dir" "$build/files" -all-root -noappend -quiet -no-progress -comp zstd >/dev/null
out=dist/HubClip-x86_64.AppImage
cat "$runtime" "$build/files" >"$out.new"
chmod 755 "$out.new"
mv "$out.new" "$out"
echo "$out"
