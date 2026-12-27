#!/bin/sh
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 insideTheFlux
# Builds the macOS app into dist/: rfcps-VERSION-macos-ARCH.zip holding RadioFoundry CPS.app (unsigned), the licenses and
# a short note on opening an unsigned app. ARCH is aarch64 (Apple Silicon) or x86_64 (Intel); the default is this Mac's.
# The other one is cross-built (rustup target add x86_64-apple-darwin, for example). Run on macOS.
#   packaging/build-macos.sh [aarch64|x86_64]
set -eu
cd "$(dirname "$0")/.."
# 0.8.1-a in Cargo.toml is 0.8.1a everywhere else. Apple's build number takes three numbers only: 0.8.1a is 0.8.101, 0.8.1b 0.8.102.
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr -d -)
LETTER=${VERSION##*[0-9]}
NUMBERS=${VERSION%"$LETTER"}
BEFORE=abcdefghijklmnopqrstuvwxyz
BEFORE=${BEFORE%%"${LETTER:-a}"*}
BUILD=${NUMBERS%.*}.$((${NUMBERS##*.} * 100 + ${#BEFORE} + ${#LETTER}))
ARCH=${1:-$(uname -m)}
[ "$ARCH" = arm64 ] && ARCH=aarch64
case "$ARCH" in
aarch64 | x86_64) ;;
*) echo "ARCH must be aarch64 or x86_64" >&2; exit 2 ;;
esac
TARGET=$ARCH-apple-darwin
cargo build --release -p rfcps --target "$TARGET"
python3 packaging/third_party_licenses.py dist/THIRD_PARTY_LICENSES.txt "$TARGET"

NAME="rfcps-$VERSION-macos-$ARCH"
STAGE=dist/stage/$NAME
APP="$STAGE/RadioFoundry CPS.app"
rm -rf "$STAGE" "dist/$NAME.zip"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/$TARGET/release/rfcps" "$APP/Contents/MacOS/rfcps"

# An icon from the 256 px PNG; the app still works without one, so a failure here is not fatal.
ICONSET=dist/stage/rfcps.iconset
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
for s in 16 32 64 128 256; do
	sips -z $s $s packaging/rfcps.png --out "$ICONSET/icon_${s}x${s}.png" > /dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/rfcps.icns" || echo "no icon (iconutil failed)"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>RadioFoundry CPS</string>
	<key>CFBundleDisplayName</key><string>RadioFoundry CPS</string>
	<key>CFBundleIdentifier</key><string>io.github.insidetheflux.rfcps</string>
	<key>CFBundleExecutable</key><string>rfcps</string>
	<key>CFBundleIconFile</key><string>rfcps</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$VERSION</string>
	<key>CFBundleVersion</key><string>$BUILD</string>
	<key>LSMinimumSystemVersion</key><string>11.0</string>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

cp LICENSE AUTHORS CONTRIBUTORS NOTICE.md README.md dist/THIRD_PARTY_LICENSES.txt "$STAGE/"
cat > "$STAGE/OPEN-ME.txt" <<NOTE
RadioFoundry CPS $VERSION for macOS ($ARCH).
Unofficial, independent editor: not made or released by the RadioFoundry project.

The app is not signed or notarized, so macOS blocks it the first time.
Either right-click (or Control-click) RadioFoundry CPS.app and choose Open, then Open again; or, in Terminal:
  xattr -dr com.apple.quarantine "RadioFoundry CPS.app"
This build has been compiled and has passed its tests on a Mac runner. Whether it can read and write a radio over the
cable is for the person trying it to say: please report what you see at https://github.com/insideTheFlux/radiofoundry-cps/issues
NOTE
ditto -c -k --keepParent "$STAGE" "dist/$NAME.zip"
echo "dist/$NAME.zip"
