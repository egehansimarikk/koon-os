#!/usr/bin/env bash
# Rebuild the Kōon OS artwork into files/system.
# Needs python3 and rsvg-convert (Fedora: librsvg2-tools).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
share="$root/files/system/usr/share"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 "$root/branding/generate.py" "$work"

png() { rsvg-convert --width "$2" --height "$3" --output "$4" "$work/$1"; }

png wallpaper.svg 3840 2160 "$share/wallpapers/KoonOS/contents/images/3840x2160.png"
png wallpaper.svg 500 281 "$share/wallpapers/KoonOS/contents/screenshot.png"
png login-background.svg 3840 2160 "$share/koon/login-background.png"
png koon-os-logo.svg 512 512 "$share/pixmaps/koon-os-logo.png"
png avatar.svg 256 256 "$share/plasma/avatars/Koon OS.png"
png plymouth-watermark.svg 420 330 "$share/plymouth/themes/koon/watermark.png"
for number in $(seq -f '%04g' 1 30); do
    png "throbber-$number.svg" 96 48 "$share/plymouth/themes/koon/throbber-$number.png"
done

# The logo ships as SVG too: in pixmaps by path, and in the icon theme by name.
cp "$work/koon-os-logo.svg" "$share/pixmaps/koon-os-logo.svg"
cp "$work/koon-os-logo.svg" "$share/icons/hicolor/scalable/apps/koon-os-logo.svg"
# Editable copy of the wallpaper source.
cp "$work/wallpaper.svg" "$root/branding/wallpaper.svg"

echo "Artwork rebuilt."
