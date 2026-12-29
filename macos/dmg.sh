#!/bin/sh
# Builds dist/HubClip-arm64.dmg from a released copy of the app. Run it in
# Terminal on the Mac: the signing key is out of reach over SSH.
#
# The app must keep the same signing certificate from one release to the
# next, or macOS forgets its permissions. With an Apple Developer ID, set
# HUBCLIP_SIGN_IDENTITY and have the image notarised after this.
set -eu
cd "$(dirname "$0")"
export HUBCLIP_RELEASE=1
# Keeps this computer's folders out of the programs.
export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$(cd .. && pwd)=/hubclip"
export CARGO_TARGET_DIR="$PWD/../target/dmg"
./build.sh
codesign -dv build/HubClip.app 2>&1 | grep -q "Signature=adhoc" && {
	echo "The app has no certificate; run create-signing-identity.sh first." >&2
	exit 1
}
if grep -qaF "$HOME" build/HubClip.app/Contents/MacOS/*; then
	echo "The programs contain a folder of this computer." >&2
	exit 1
fi
folder=build/dmg
rm -rf "$folder"
mkdir -p "$folder" ../dist
cp -R build/HubClip.app "$folder"
ln -s /Applications "$folder/Applications"
cp ../LICENSE "$folder/LICENSE.txt"
cp ../THIRD-PARTY.txt "$folder"
rm -f ../dist/HubClip-arm64.dmg
hdiutil create -quiet -volname HubClip -srcfolder "$folder" -format ULFO ../dist/HubClip-arm64.dmg
echo dist/HubClip-arm64.dmg
