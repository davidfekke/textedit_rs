#!/usr/bin/env bash
# Regenerate assets/ters.icns from assets/icon.svg.
#
# Requires macOS (for `iconutil`) and either `rsvg-convert` or ImageMagick's
# `magick` to rasterize the SVG.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
svg="$root/assets/icon.svg"
out="$root/assets/ters.icns"
work="$(mktemp -d)"
iconset="$work/ters.iconset"

cleanup() { rm -rf "$work"; }
trap cleanup EXIT

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "make-icns.sh must run on macOS (iconutil is required)." >&2
    exit 1
fi

if command -v rsvg-convert >/dev/null 2>&1; then
    render() { rsvg-convert -w "$1" -h "$1" "$svg" -o "$2"; }
elif command -v magick >/dev/null 2>&1; then
    render() { magick -background none "$svg" -resize "${1}x${1}" "$2"; }
else
    echo "Need rsvg-convert or ImageMagick (magick) to render the SVG." >&2
    exit 1
fi

mkdir -p "$iconset"
render 16   "$iconset/icon_16x16.png"
render 32   "$iconset/icon_16x16@2x.png"
render 32   "$iconset/icon_32x32.png"
render 64   "$iconset/icon_32x32@2x.png"
render 128  "$iconset/icon_128x128.png"
render 256  "$iconset/icon_128x128@2x.png"
render 256  "$iconset/icon_256x256.png"
render 512  "$iconset/icon_256x256@2x.png"
render 512  "$iconset/icon_512x512.png"
render 1024 "$iconset/icon_512x512@2x.png"

iconutil -c icns "$iconset" -o "$out"
echo "Wrote $out"
