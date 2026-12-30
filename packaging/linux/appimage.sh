#!/bin/sh
# Builds dist/HubClip-x86_64.AppImage. Everything is compiled on Ubuntu 24.04,
# so it runs there and on anything newer. GTK is not packed in: every GNOME
# desktop has it, with the person's fonts, theme and input method.
set -eu
cd "$(dirname "$0")/../.."
docker build -q -t hubclip-release - >/dev/null <<'END'
FROM ubuntu:24.04
RUN apt-get -qq update && DEBIAN_FRONTEND=noninteractive apt-get -qq install -y --no-install-recommends ca-certificates gcc libc6-dev pkg-config libgtk-4-dev libadwaita-1-dev squashfs-tools >/dev/null
END
build=target/appimage
mkdir -p "$build/bin" dist
toolchain=$(rustc --print sysroot)
registry=${CARGO_HOME:-$HOME/.cargo}/registry
# fetch <file> <sha256> <address>
fetch() {
	echo "$2  $build/$1" | sha256sum -c --status 2>/dev/null && return
	curl -fsSL -o "$build/$1.new" "$3"
	echo "$2  $build/$1.new" | sha256sum -c --status || {
		echo "$1 is not the file expected from $3" >&2
		exit 1
	}
	mv "$build/$1.new" "$build/$1"
}
# The part that mounts an AppImage: a separate program from the AppImage project.
# It contains libfuse, which is LGPL, so its source code goes on the release page.
# The address always has the newest one. When the hash no longer fits, look in the
# new one's build files for what it contains, then change the hashes here and the
# list in packaging/notices.py together.
runtime=$build/runtime-x86_64
starter=fedfad51acc2860b2916a1eef32ba4a500ff31ef
grep -q "$starter" THIRD-PARTY.txt
fetch runtime-x86_64 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46 \
	https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64
sources=$build/HubClip-AppImage-starter-source
mkdir -p "$sources"
[ -d "$sources/type2-runtime-$starter" ] ||
	curl -fsSL "https://github.com/AppImage/type2-runtime/archive/$starter.tar.gz" | tar -xz -C "$sources"
fetch HubClip-AppImage-starter-source/fuse-3.15.0.tar.xz 70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0 \
	https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz
fetch HubClip-AppImage-starter-source/squashfuse-0.5.2.tar.gz db0238c5981dabbd80ee09ae15387f390091668ca060a7bc38047912491443d3 \
	https://github.com/vasi/squashfuse/archive/0.5.2.tar.gz
tar -C "$build" --sort=name --owner=0 --group=0 --numeric-owner --mtime=@0 \
	-czf dist/HubClip-AppImage-starter-source.tar.gz HubClip-AppImage-starter-source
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
cp packaging/linux/AppRun LICENSE THIRD-PARTY.txt "$dir"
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
