#!/usr/bin/env bash
# Build step: finish the Kōon GRUB theme in /usr/share/grub/themes/koon.
#
# The images and theme.txt come from files/system. This makes the fonts from
# the Noto Sans files already in the image, then checks that every font and
# image theme.txt names is present, so a broken theme fails the build instead
# of the boot menu.
#
# The theme reaches /boot at boot time, through koon-grub-theme.service.
set -euo pipefail

theme=/usr/share/grub/themes/koon
noto=/usr/share/fonts/google-noto

fail() {
    echo "koon-grub-theme: $*" >&2
    exit 1
}

# Basic Latin, Latin-1 and Latin Extended-A (Turkish letters, "ō"), arrows,
# and the triangles and box drawing that GRUB's own screens use.
ranges=0x20-0x7e,0xa0-0x17f,0x2190-0x2193,0x2500-0x257f,0x25b2-0x25bc

# font FILE SIZE: FILE is a TrueType font in $noto.
font() {
    local output
    output="$theme/$(basename "$1" .ttf | tr '[:upper:]' '[:lower:]')-$2.pf2"
    # grub2-mkfont warns about OpenType features GRUB does not use.
    grub2-mkfont --range="$ranges" --size="$2" --output="$output" "$noto/$1" 2> /dev/null ||
        fail "grub2-mkfont failed for $1 at $2"
}

font NotoSans-Regular.ttf 16
font NotoSans-Regular.ttf 24
font NotoSans-Bold.ttf 24
font NotoSansMono-Regular.ttf 16

# Every font named in theme.txt, such as "Noto Sans Bold 24", must be in a .pf2
# file. GRUB would quietly use another font.
while IFS= read -r name; do
    grep -qaF "$name" "$theme"/*.pf2 || fail "no font file provides \"$name\""
done < <(sed -n 's/.*font[^"]*"\([^"]*\)".*/\1/p' "$theme/theme.txt" | sort -u)

# Every image, including each of the nine pieces of a "name_*.png" box.
while IFS= read -r file; do
    if [[ "$file" == *'*'* ]]; then
        for piece in nw n ne w c e sw s se; do
            [[ -s "$theme/${file/\*/$piece}" ]] || fail "${file/\*/$piece} is missing"
        done
    else
        [[ -s "$theme/$file" ]] || fail "$file is missing"
    fi
done < <(sed -n 's/.*\(file\|pixmap_style\|terminal-box\)[^"]*"\([^"]*\.png\)".*/\2/p' "$theme/theme.txt" | sort -u)

# With Secure Boot on, GRUB shows text in its built-in font, which is ASCII only.
if LC_ALL=C grep -n 'text *[=:]' "$theme/theme.txt" | LC_ALL=C grep -P '[^\x00-\x7f]'; then
    fail "theme.txt texts must be ASCII"
fi

ls -l "$theme"
