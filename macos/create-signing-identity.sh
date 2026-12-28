#!/bin/sh
# Creates "HubClip Local Signing" in the login keychain, once, so that macOS
# keeps HubClip's permissions across updates. Only codesign may use its key.
# Run it in Terminal on the Mac, not over SSH.
# Undo: security delete-identity -c "HubClip Local Signing"
set -eu
name="HubClip Local Signing"
if security find-certificate -c "$name" >/dev/null 2>&1; then
	echo "$name exists already"
	exit 0
fi
umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/config" <<EOF
[req]
distinguished_name = name
x509_extensions = extensions
prompt = no
[name]
CN = $name
[extensions]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$work/config" \
	-keyout "$work/key" -out "$work/certificate" 2>/dev/null
# The password only covers the moment between these two commands.
/usr/bin/openssl rand -hex 24 >"$work/password"
/usr/bin/openssl pkcs12 -export -name "$name" -inkey "$work/key" -in "$work/certificate" \
	-out "$work/identity.p12" -passout "file:$work/password"
security import "$work/identity.p12" -k "$HOME/Library/Keychains/login.keychain-db" \
	-P "$(cat "$work/password")" -x -T /usr/bin/codesign
