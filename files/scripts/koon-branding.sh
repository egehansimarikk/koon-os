#!/usr/bin/env bash
# Build step: give the image the Kōon OS identity in /usr/lib/os-release.
# /etc/os-release is a link to it. ostree titles the boot menu entries with
# PRETTY_NAME. Keep PRETTY_NAME ASCII ("Koon"): GRUB's text menu has no "ō"
# and draws a gap ("K on OS"). NAME keeps the real spelling.
#
# Never change ID, VERSION_ID or PLATFORM_ID. Tools use them to recognise the
# system as Fedora and to pick the matching repositories and containers. They
# come from the base image, which moves to new Fedora releases by itself, so
# no version number belongs here. Fedora 45 has no PLATFORM_ID line; do not
# add one.
#
# The Kōon OS version is KOON_VERSION below, written as IMAGE_VERSION. Change
# it with each release; the git tag is "v" and the same number. VERSION and
# VERSION_ID are Fedora's.
#
# Run this after every module that installs packages (an update of
# fedora-release rewrites the file) and before the initramfs module.
#
# The edition comes from /usr/share/koon-os/edition, which each edition's
# overlay (files/kde, files/shell, files/gnome, files/cosmic) ships with its
# name.
#
# Usage: koon-branding.sh [os-release file] [edition file]
set -euo pipefail

KOON_VERSION="1.2.2.10"

os_release="${1:-/usr/lib/os-release}"
edition_file="${2:-/usr/share/koon-os/edition}"

fail() {
    echo "koon-branding: $*" >&2
    exit 1
}

# The lines that must come out of this script exactly as they went in.
protected() {
    grep -E '^(ID|VERSION_ID|PLATFORM_ID)=' "$os_release" || true
}

# set_field KEY VALUE: replace the KEY line, or add it if it is missing.
# VALUE is written between double quotes, so it must not contain one.
set_field() {
    local updated
    updated="$(KEY="$1" LINE="$1=\"$2\"" awk '
        index($0, ENVIRON["KEY"] "=") == 1 {
            if (!done) print ENVIRON["LINE"]
            done = 1
            next
        }
        { print }
        END { if (!done) print ENVIRON["LINE"] }
    ' "$os_release")"
    # Written through the existing file to keep its mode and SELinux label.
    printf '%s\n' "$updated" > "$os_release"
}

before="$(protected)"
grep -Eq '^ID="?fedora"?$' <<< "$before" ||
    fail "expected ID=fedora from the base image"
grep -Eq '^VERSION_ID="?[0-9]+"?$' <<< "$before" ||
    fail "expected a numeric VERSION_ID from the base image"

[[ -r "$edition_file" ]] || fail "$edition_file is missing. Check the edition's files module"
edition="$(< "$edition_file")"
case "$edition" in
    kde)
        pretty="Koon OS (KDE Plasma)"
        variant="KDE Plasma"
        ;;
    shell)
        pretty="Koon OS (Shell Edition)"
        variant="Shell Edition"
        ;;
    gnome)
        pretty="Koon OS (GNOME)"
        variant="GNOME"
        ;;
    cosmic)
        pretty="Koon OS (COSMIC)"
        variant="COSMIC"
        ;;
    *) fail "unknown edition '$edition' in $edition_file" ;;
esac

set_field NAME "Kōon OS"
set_field PRETTY_NAME "$pretty"
set_field VARIANT "$variant"
set_field VARIANT_ID "$edition"
set_field IMAGE_VERSION "$KOON_VERSION"
set_field LOGO "koon-os-logo"
set_field DEFAULT_HOSTNAME "koonos"
set_field HOME_URL "https://github.com/egehansimarikk/koon-os"
set_field DOCUMENTATION_URL "https://github.com/egehansimarikk/koon-os#readme"
set_field SUPPORT_URL "https://github.com/egehansimarikk/koon-os/issues"
set_field BUG_REPORT_URL "https://github.com/egehansimarikk/koon-os/issues"

[[ "$(protected)" == "$before" ]] ||
    fail "ID, VERSION_ID or PLATFORM_ID changed"

cat "$os_release"
