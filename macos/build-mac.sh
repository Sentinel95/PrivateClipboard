#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=13.0
mkdir -p dist
work=$(mktemp -d "$PWD/dist/build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
volume="$work/Private Clipboard"
bundle="$volume/Private Clipboard.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp Info.plist "$bundle/Contents/"
cp PrivateClipboard.icns "$bundle/Contents/Resources/PrivateClipboardMono.icns"
cp Notices.txt "$bundle/Contents/Resources/"
cp -R Rust "$bundle/Contents/Resources/"
cargo test --locked --release --lib
xcrun clang -Wall -Werror -fobjc-arc tests/updates.m -framework Foundation -o "$work/updates"
"$work/updates"
cargo build --release --locked --target-dir "$work/host"
xcrun clang -O2 tests/bridge.c "$work/host/release/libprivate_clipboard_mac.a" -lsqlite3 -framework Security -o "$work/bridge"
"$work/bridge"
for arch in arm64 x86_64; do
  rustarch="${arch/arm64/aarch64}-apple-darwin"
  cargo build --locked --release --target "$rustarch" --target-dir "$work/target"
  xcrun clang -O2 -arch "$arch" -fobjc-arc -fblocks -mmacosx-version-min=13.0 \
    src/Mac.m "$work/target/$rustarch/release/libprivate_clipboard_mac.a" \
    -framework Cocoa -framework Carbon -framework ImageIO -framework ServiceManagement \
    -framework Security -framework QuartzCore -framework CoreGraphics -framework CoreFoundation \
    -lsqlite3 -Wl,-dead_strip -o "$work/$arch"
done
xcrun lipo -create "$work/x86_64" "$work/arm64" -output "$bundle/Contents/MacOS/PrivateClipboard"
codesign --force --sign - "$bundle"
codesign --verify --strict --verbose=2 "$bundle"
ln -s /Applications "$volume/Applications"
hdiutil create -volname "Private Clipboard" -srcfolder "$volume" -format UDZO -ov "$PWD/dist/PrivateClipboard.dmg"
hdiutil verify "$PWD/dist/PrivateClipboard.dmg"
