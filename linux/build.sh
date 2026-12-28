#!/bin/sh
# Builds linux/target/release/hubclip-window. Without the GTK headers here it
# builds in a container of the same Ubuntu release.
set -eu
cd "$(dirname "$0")/.."
if pkg-config --exists gtk4 libadwaita-1 2>/dev/null; then
	exec cargo build --release --locked --manifest-path linux/Cargo.toml "$@"
fi
. /etc/os-release
image=hubclip-build:$VERSION_ID
docker build -q -t "$image" - >/dev/null <<EOF
FROM ubuntu:$VERSION_ID
RUN apt-get -qq update && DEBIAN_FRONTEND=noninteractive apt-get -qq install -y --no-install-recommends gcc libc6-dev pkg-config libgtk-4-dev libadwaita-1-dev >/dev/null
EOF
toolchain=$(rustc --print sysroot)
registry=${CARGO_HOME:-$HOME/.cargo}/registry
mkdir -p "$registry"
exec docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:$PWD" -w "$PWD" \
	-v "$toolchain:$toolchain:ro" -v "$registry:/cargo/registry" \
	-e CARGO_HOME=/cargo -e "PATH=$toolchain/bin:/usr/bin:/bin" \
	"$image" cargo build --release --locked --manifest-path linux/Cargo.toml "$@"
