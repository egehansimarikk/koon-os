#!/usr/bin/env bash
# Rename the installer on a finished ISO to Kōon OS.
#
# "bluebuild generate-iso" has no option for this. The installer it runs
# (JasonN3/build-container-installer) uses the image name (koon-os-kde,
# koon-os-shell, koon-os-gnome or koon-os-cosmic) as the product name, and its
# environment calls itself Fedora Linux. This script changes names:
#   * boot menu titles, in the ISO's files and in its UEFI boot partition
#   * through images/product.img, which Anaconda unpacks over its own files:
#       - NAME and PRETTY_NAME in the installer's os-release. The web
#         installer's header and welcome text come from these.
#       - Product= in .buildstamp, used for Anaconda's other messages
# On the Shell and COSMIC Editions it also makes the installer ask for a user
# account: product.img adds /etc/anaconda/conf.d/90-koon-<edition>.conf (see
# below).
# The volume label, the kernel arguments (inst.stage2=hd:LABEL=...), the
# version, and the installer's ID, VERSION_ID and VARIANT_ID stay as they
# were. Anaconda picks its Fedora settings with ID and VARIANT_ID. The media
# checksum is written again, because "Test this media" is the default entry.
#
# Needs: xorriso, mtools, isomd5sum, squashfs-tools, cpio, xz and gzip, and
# about 10 GB of free disk space next to the ISO.
#
# Usage: koon-iso-branding.sh path/to.iso kde|shell|gnome|cosmic
set -euo pipefail

usage="usage: koon-iso-branding.sh path/to.iso kde|shell|gnome|cosmic"

fail() {
    echo "koon-iso-branding: $*" >&2
    exit 1
}

# Shown by the web installer, which can draw "ō".
new_name="Kōon OS"
case "${2:-}" in
    kde) new_pretty_name="Kōon OS (KDE Plasma)" ;;
    shell) new_pretty_name="Kōon OS (Shell Edition)" ;;
    gnome) new_pretty_name="Kōon OS (GNOME)" ;;
    cosmic) new_pretty_name="Kōon OS (COSMIC)" ;;
    *) fail "$usage" ;;
esac
edition="$2"
# Keep this ASCII. GRUB's text menu has no "ō" and draws a gap ("K on OS").
# Anaconda also puts Product= into its HTTP User-Agent, which Python can only
# encode as Latin-1 (no "ō"), and into device and boot entry names.
ascii_name="Koon OS"

[[ $# == 2 && -f "$1" ]] || fail "$usage"
iso="$(realpath "$1")"

for tool in xorriso mcopy implantisomd5 checkisomd5 unsquashfs cpio xzcat gzip; do
    command -v "$tool" > /dev/null || fail "$tool is not installed"
done

# Next to the ISO, not in /tmp: the copy is several gigabytes.
work="$(mktemp -d "$(dirname "$iso")/.branding.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# extract IMAGE ISO_PATH FILE
extract() {
    xorriso -osirrox on -indev "$1" -extract "$2" "$3" > "$work/xorriso.log" 2>&1 || {
        cat "$work/xorriso.log" >&2
        fail "cannot read $2 from $1"
    }
    chmod u+w "$3"
}

volume_id() {
    xorriso -indev "$1" -pvd_info 2> /dev/null | sed -n 's/^Volume Id *: *//p'
}

# Byte offset of the UEFI boot partition (GPT type: EFI System).
esp_offset() {
    xorriso -indev "$1" -report_system_area plain 2> /dev/null | awk '
        /^GPT type GUID/ && $NF == "28732ac11ff8d211ba4b00a0c93ec93b" { number = $5 }
        /^GPT start and size/ && number != "" && $6 == number {
            printf "%.0f\n", $7 * 512
            exit
        }
    '
}

# Every line that is not a menu title: the volume search and kernel lines.
boot_commands() {
    grep -Ev '^[[:space:]]*(menuentry|submenu) ' "$1"
}

# The installer's own name and version, from the file Anaconda reads.
extract "$iso" /images/pxeboot/initrd.img "$work/initrd.img"
xzcat "$work/initrd.img" |
    (cd "$work" && cpio --extract --quiet --make-directories .buildstamp)
rm "$work/initrd.img"
[[ -s "$work/.buildstamp" ]] || fail "no .buildstamp in the installer's initrd"
old_product="$(sed -n 's/^Product=//p' "$work/.buildstamp")"
version="$(sed -n 's/^Version=//p' "$work/.buildstamp")"
[[ "$old_product" =~ ^[A-Za-z0-9._-]+$ ]] || fail "unexpected product '$old_product'"
[[ "$version" =~ ^[A-Za-z0-9._-]+$ ]] || fail "unexpected version '$version'"
echo "Renaming '$old_product $version' to '$new_name'"

# rename_menu FILE: change menu titles and prove that nothing else changed.
rename_menu() {
    local file="$1" pattern="${old_product//./\\.}"
    cp "$file" "$file.orig"
    sed -E -i "/^[[:space:]]*(menuentry|submenu) /{
        s/$pattern $version/$ascii_name $version/
        s/Rescue a $pattern system/Rescue a $ascii_name system/
    }" "$file"
    grep -Eq "^menuentry 'Install $ascii_name $version'" "$file" ||
        fail "the install entry was not found in $(basename "$file")"
    if grep -E '^[[:space:]]*(menuentry|submenu) ' "$file" | grep -qF "$old_product"; then
        fail "a menu title still says $old_product"
    fi
    cmp -s <(boot_commands "$file.orig") <(boot_commands "$file") ||
        fail "a line other than a menu title changed"
}

if xorriso -indev "$iso" -find /images/product.img 2> /dev/null | grep -q .; then
    fail "the ISO already has images/product.img; merge instead of replacing it"
fi

# The installer's own os-release. The web installer reads NAME and PRETTY_NAME.
extract "$iso" /images/install.img "$work/install.img"
unsquashfs -no-progress -cat "$work/install.img" usr/lib/os-release > "$work/os-release" ||
    fail "cannot read os-release from the installer image"
rm "$work/install.img"
grep -Eq '^ID="?fedora"?$' "$work/os-release" ||
    fail "the installer's os-release does not say ID=fedora"

other_fields() {
    grep -Ev '^(NAME|PRETTY_NAME)=' "$1"
}

# Directories are listed so they keep mode 0755 when copied over the installer.
mkdir -p "$work/product/usr/lib"
sed "s/^Product=.*/Product=$ascii_name/" "$work/.buildstamp" > "$work/product/.buildstamp"
sed -e "s/^NAME=.*/NAME=\"$new_name\"/" \
    -e "s/^PRETTY_NAME=.*/PRETTY_NAME=\"$new_pretty_name\"/" \
    "$work/os-release" > "$work/product/usr/lib/os-release"
for line in "NAME=\"$new_name\"" "PRETTY_NAME=\"$new_pretty_name\""; do
    grep -qxF "$line" "$work/product/usr/lib/os-release" ||
        fail "$line is missing from the installer's os-release"
done
cmp -s <(other_fields "$work/os-release") <(other_fields "$work/product/usr/lib/os-release") ||
    fail "a field other than NAME and PRETTY_NAME changed"
chmod 0755 "$work/product/usr" "$work/product/usr/lib"
chmod 0644 "$work/product/.buildstamp" "$work/product/usr/lib/os-release"
product_files=(.buildstamp usr usr/lib usr/lib/os-release)

# Every ISO is built with --variant kinoite, so the installer uses Anaconda's
# Fedora Kinoite profile. It hides the account screen, because the desktop
# creates the account at first boot: plasma-setup in the KDE Edition, GNOME
# Initial Setup in the GNOME Edition. The Shell and COSMIC Editions have no such
# wizard and would install with no account at all. Anaconda reads conf.d after
# the profile, so these shorter lists replace the profile's: they keep its
# other hidden screens and leave out anaconda-screen-accounts and UserSpoke.
case "$edition" in
    shell) edition_title="Shell Edition" ;;
    cosmic) edition_title="COSMIC Edition" ;;
    *) edition_title="" ;;
esac
if [[ -n "$edition_title" ]]; then
    conf_dir="$work/product/etc/anaconda/conf.d"
    conf_name="90-koon-$edition.conf"
    mkdir -p "$conf_dir"
    cat > "$conf_dir/$conf_name" << EOF
# Kōon OS $edition_title: show the account screen.
[User Interface]
hidden_spokes =
    NetworkSpoke
    PasswordSpoke
hidden_webui_pages =
    anaconda-screen-date-time
    anaconda-screen-network
EOF
    chmod 0755 "$work/product/etc" "$work/product/etc/anaconda" "$conf_dir"
    chmod 0644 "$conf_dir/$conf_name"
    product_files+=(etc etc/anaconda etc/anaconda/conf.d "etc/anaconda/conf.d/$conf_name")
fi

(cd "$work/product" &&
    printf '%s\n' "${product_files[@]}" |
    cpio --create --quiet --format=newc --owner=0:0) |
    gzip -9n > "$work/product.img"

# Boot menus in the ISO's own files. BOOT.conf is the 32-bit UEFI copy and is
# not on every ISO.
maps=(-map "$work/product.img" /images/product.img)
added=(/images/product.img)
number=0
for path in /boot/grub2/grub.cfg /EFI/BOOT/grub.cfg /EFI/BOOT/BOOT.conf; do
    if [[ "$path" == */BOOT.conf ]] &&
        ! xorriso -indev "$iso" -find "$path" 2> /dev/null | grep -q .; then
        continue
    fi
    number=$((number + 1))
    extract "$iso" "$path" "$work/menu$number"
    rename_menu "$work/menu$number"
    maps+=(-map "$work/menu$number" "$path")
    added+=("$path")
done

label="$(volume_id "$iso")"
[[ -n "$label" ]] || fail "cannot read the volume label"

# Same method the installer used to write the ISO: keep its boot setup.
branded="$work/branded.iso"
xorriso -indev "$iso" -outdev "$branded" \
    -boot_image any replay \
    -joliet on -compliance joliet_long_names \
    "${maps[@]}" \
    -chmod 0444 "${added[@]}" --

# UEFI firmware reads a second copy of the menus from a FAT partition inside
# the ISO. It is patched in place, so the partition does not move.
offset="$(esp_offset "$branded")"
[[ "$offset" =~ ^[0-9]+$ ]] || fail "UEFI boot partition not found"
esp="$branded@@$offset"
export MTOOLS_SKIP_CHECK=1
mcopy -i "$esp" ::/EFI/BOOT/grub.cfg "$work/esp-grub.cfg"
rename_menu "$work/esp-grub.cfg"
mcopy -o -i "$esp" "$work/esp-grub.cfg" ::/EFI/BOOT/grub.cfg
if mcopy -i "$esp" ::/EFI/BOOT/BOOT.conf "$work/esp-boot.conf" 2> /dev/null; then
    rename_menu "$work/esp-boot.conf"
    mcopy -o -i "$esp" "$work/esp-boot.conf" ::/EFI/BOOT/BOOT.conf
fi

# Read everything back from the finished ISO.
[[ "$(volume_id "$branded")" == "$label" ]] || fail "the volume label changed"
mcopy -i "$esp" ::/EFI/BOOT/grub.cfg "$work/check-esp.cfg"
cmp -s "$work/check-esp.cfg" "$work/esp-grub.cfg" || fail "UEFI menu was not written"
extract "$branded" /images/product.img "$work/check-product.img"
cmp -s "$work/check-product.img" "$work/product.img" || fail "product.img was not written"

implantisomd5 --force "$branded"
checkisomd5 "$branded" || fail "the media checksum does not match"

chmod 0644 "$branded"
mv -f "$branded" "$iso"
# The installer's own checksum describes the ISO from before this step.
rm -f "$iso-CHECKSUM"
echo "Installer branding done: $iso (volume label $label)"
