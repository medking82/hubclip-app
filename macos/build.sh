#!/bin/sh
# Builds macos/build/HubClip.app: Rust library, Swift bindings, then the bundle.
# Signs with HUBCLIP_SIGN_IDENTITY, or the local identity if there is one (see
# create-signing-identity.sh), or else ad-hoc. Its key is out of reach over SSH.
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=14.0 # Same as `platforms` in Package.swift.
target=${CARGO_TARGET_DIR:-../target}
library=$target/release/libhubclip_ffi.a
module=hubclip_ffiFFI

cargo build --release --locked -p hubclip-ffi --lib
cargo build --release --locked -p hubclip
# Generate from the exact library that gets linked.
rm -rf Generated
bindgen() {
	cargo run --quiet --release --locked -p hubclip-ffi --features bindgen --bin uniffi-bindgen-swift -- "$library" "$@"
}
bindgen Generated/HubClipCore --swift-sources
bindgen "Generated/$module" --headers
bindgen "Generated/$module" --modulemap --modulemap-filename module.modulemap --module-name "$module"
swift build -c release -Xlinker "$library"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
app=build/HubClip.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
# SwiftPM records the deployment target as the SDK version too, and macOS then
# gives the app the look of that older system.
xcrun vtool -set-build-version macos "$MACOSX_DEPLOYMENT_TARGET" "$(xcrun --sdk macosx --show-sdk-version)" -replace \
	-output "$app/Contents/MacOS/HubClip" "$(swift build -c release --show-bin-path)/HubClip" 2>/dev/null
xcrun strip -rSTx "$app/Contents/MacOS/HubClip" 2>/dev/null
cp -R Resources "$app/Contents/Resources"
cp ../LICENSE "$app/Contents/Resources/LICENSE.txt"
cp ../THIRD-PARTY.txt "$app/Contents/Resources"
icons=build/icon.iconset # icon.png is icon.svg drawn at full size.
rm -rf "$icons"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
	sips -z $size $size icon.png --out "$icons/icon_${size}x$size.png" >/dev/null
	sips -z $((size * 2)) $((size * 2)) icon.png --out "$icons/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/HubClip.icns"
sed "s|@VERSION@|$version|g" Info.plist >"$app/Contents/Info.plist"
identity=${HUBCLIP_SIGN_IDENTITY:-}
if [ -z "$identity" ]; then
	identity="HubClip Local Signing"
	security find-certificate -c "$identity" >/dev/null 2>&1 || identity=-
fi
# The command line, for pairing and linking.
cp "$target/release/hubclip" "$app/Contents/MacOS/hubclip-command"
codesign --force --sign "$identity" --timestamp=none --identifier com.medking82.hubclip.command "$app/Contents/MacOS/hubclip-command"
codesign --force --sign "$identity" --timestamp=none "$app"
echo "macos/$app"
