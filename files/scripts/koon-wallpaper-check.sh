#!/usr/bin/env bash
# Build check (every edition, from common.yml): the Shell Edition's wallpaper
# settings must name pictures that are in the image, or the desktop, login and
# lock screens fall back to a blank background.
#
# They are KOON_WALLPAPER in /etc/profile.d/koon-wallpaper.sh and the
# "wallpaper =" lines in /etc/xdg/koon/shell.toml (files/shell). The pictures
# come from files/system, copied by common.yml, so run this after that files
# module. The other editions set no wallpaper of their own: KDE's is in its
# global theme, and GNOME and COSMIC keep their stock backgrounds.
set -euo pipefail

edition_file=/usr/share/koon-os/edition
profile=/etc/profile.d/koon-wallpaper.sh
shell_toml=/etc/xdg/koon/shell.toml

fail() {
    echo "koon-wallpaper-check: $*" >&2
    exit 1
}

[[ -r "$edition_file" ]] || fail "$edition_file is missing"
if [[ "$(<"$edition_file")" != shell ]]; then
    echo "koon-wallpaper-check: not the Shell Edition; nothing to check"
    exit 0
fi

paths=()
# KOON_WALLPAPER=... lines, without quotes.
while read -r path; do
    paths+=("$path")
done < <(sed -n 's/^[[:space:]]*KOON_WALLPAPER=["'\'']\{0,1\}\([^"'\'' ]*\).*/\1/p' "$profile")
# wallpaper = "..." lines, comments excluded.
while read -r path; do
    paths+=("$path")
done < <(sed -n 's/^[[:space:]]*wallpaper[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$shell_toml")

(( ${#paths[@]} >= 3 )) ||
    fail "expected KOON_WALLPAPER and the [lock] and [greeter] wallpapers, found ${#paths[@]} path(s)"
for path in "${paths[@]}"; do
    [[ "$path" == /usr/share/wallpapers/* ]] ||
        fail "$path is not under /usr/share/wallpapers"
    [[ -f "$path" && -s "$path" ]] || fail "$path is missing from the image"
done
echo "koon-wallpaper-check: ${#paths[@]} wallpaper settings point to pictures in the image"
