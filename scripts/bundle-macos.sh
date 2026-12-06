#!/usr/bin/env bash
# Build a macOS application bundle for Ters.
#
#   scripts/bundle-macos.sh            # release build -> dist/Ters.app
#   scripts/bundle-macos.sh --debug    # debug build
#
# The bundle includes a Dock icon generated from assets/icon.svg (or the
# committed assets/ters.icns). It is ad-hoc code signed so macOS treats it
# consistently; it is not notarized, so it is meant for local use.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "bundle-macos.sh must run on macOS." >&2
    exit 1
fi

name="ters"
display_name="Ters"
version="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"

profile="release"
cargo_args="--release"
if [[ "${1:-}" == "--debug" ]]; then
    profile="debug"
    cargo_args=""
fi

app="$root/dist/$display_name.app"
icns="$root/assets/$name.icns"

echo "Building ($profile)…"
# shellcheck disable=SC2086
cargo build $cargo_args

if [[ ! -f "$icns" ]]; then
    "$root/scripts/make-icns.sh"
fi

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cp "target/$profile/$name" "$app/Contents/MacOS/$name"
cp "$icns" "$app/Contents/Resources/$name.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$display_name</string>
    <key>CFBundleDisplayName</key>
    <string>$display_name</string>
    <key>CFBundleIdentifier</key>
    <string>dev.ters.editor</string>
    <key>CFBundleExecutable</key>
    <string>$name</string>
    <key>CFBundleIconFile</key>
    <string>$name</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Text Document</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.plain-text</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
PLIST

printf 'APPL????' > "$app/Contents/PkgInfo"

if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$app" >/dev/null 2>&1 || true
fi

echo "Created $app"
echo
echo "Open it:          open \"$app\""
echo "Open a file:      open \"$app\" --args \"\$PWD/file.txt\""
echo "CLI inside app:   \"$app/Contents/MacOS/$name\" file.txt"
