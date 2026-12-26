#!/usr/bin/env bash
# Rebuild the Kōon OS artwork into files/system (every edition) and
# files/kde (the login screen and avatar, used only by the KDE Edition).
# Needs python3 and rsvg-convert (Fedora: librsvg2-tools). Uses oxipng if installed.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
share="$root/files/system/usr/share"
kde_share="$root/files/kde/usr/share"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 "$root/branding/generate.py" "$work"

png() { rsvg-convert --width "$2" --height "$3" --output "$4" "$work/$1"; }

png wallpaper.svg 3840 2160 "$share/wallpapers/KoonOS/contents/images/3840x2160.png"
png wallpaper.svg 500 281 "$share/wallpapers/KoonOS/contents/screenshot.png"
png login-background.svg 3840 2160 "$kde_share/koon/login-background.png"
png koon-os-logo.svg 512 512 "$share/pixmaps/koon-os-logo.png"
png avatar.svg 256 256 "$kde_share/plasma/avatars/Koon OS.png"
png plymouth-watermark.svg 420 330 "$share/plymouth/themes/koon/watermark.png"
for number in $(seq -f '%04g' 1 30); do
    png "throbber-$number.svg" 96 48 "$share/plymouth/themes/koon/throbber-$number.png"
done

# More wallpapers. Each is a KDE wallpaper package with its own metadata.json.
# Not made here: the painted landscapes (KoonCoastalTide, KoonFrostDawn,
# KoonMeadowMorning, KoonSakuraCourtyard, KoonSunsetValley, KoonTwilightCliff).
# Their WebP pictures in files/system are the source.
for metadata in "$work"/*.metadata.json; do
    name="$(basename "$metadata" .metadata.json)"
    package="$share/wallpapers/$name"
    mkdir -p "$package/contents/images"
    cp "$metadata" "$package/metadata.json"
    png "$name.svg" 3840 2160 "$package/contents/images/3840x2160.png"
    png "$name.svg" 500 281 "$package/contents/screenshot.png"
done

# Preview of the Kōon OS Deepin global theme. Needs Pillow (python3-pillow).
python3 "$root/branding/deepin-preview.py" "$share/wallpapers/KoonAurora/contents/images/3840x2160.png" \
    "$kde_share/plasma/look-and-feel/org.koonos.deepin/contents/previews/preview.png"

# GRUB theme images. theme.txt is written by hand; the fonts are made at build
# time by files/scripts/koon-grub-theme.sh.
grub="$share/grub/themes/koon"
mkdir -p "$grub"
png grub-logo.svg 305 240 "$grub/logo.png"
for piece in "$work"/select_*.svg "$work"/terminal_box_*.svg; do
    name="$(basename "$piece" .svg)"
    size="$(sed -n 's/.*width="\([0-9]*\)" height="\([0-9]*\)" viewBox.*/\1 \2/p' "$piece")"
    png "$name.svg" "${size% *}" "${size#* }" "$grub/$name.png"
done

# Lossless; makes the wallpapers noticeably smaller. Optional.
if command -v oxipng > /dev/null; then
    oxipng --quiet --opt 4 --strip safe \
        "$share"/wallpapers/*/contents/images/*.png "$share"/wallpapers/*/contents/screenshot.png "$grub"/*.png
fi

# The logo ships as SVG too: in pixmaps by path, and in the icon theme by name.
cp "$work/koon-os-logo.svg" "$share/pixmaps/koon-os-logo.svg"
cp "$work/koon-os-logo.svg" "$share/icons/hicolor/scalable/apps/koon-os-logo.svg"
# The text logo for fastfetch (every edition).
cp "$work/logo.txt" "$share/koon/logo.txt"
# Editable copy of the wallpaper source.
cp "$work/wallpaper.svg" "$root/branding/wallpaper.svg"

echo "Artwork rebuilt."
