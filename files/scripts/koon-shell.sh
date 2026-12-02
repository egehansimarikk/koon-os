#!/usr/bin/env bash
# Build step (Shell Edition only): install the Kōon Desktop from the
# koon-shell release.
#
# koon-shell is a panel, dock and launcher on the labwc compositor. The
# packages it runs with (labwc, swaybg, swaylock, swayidle, mako, foot) come
# from koon-shell.yml, before this script. Never add this to koon-kde.yml: the
# KDE Edition stays Plasma only.
#
# The release archive holds only files under usr/. This script verifies it
# against the checksum pinned below (the .sha256 asset is checked too, but it
# comes from the same place as the archive, so it alone proves nothing), then
# extracts it to / without replacing any file that is already there.
#
# To update: change VERSION and SHA256 together. The daily rebuild keeps using
# the pinned release until then.
set -euo pipefail

VERSION="v0.1.0"
SHA256="3588a2c21f92e7147a93224de6b65028cc215c8dcdc079733503ecc3ac7bd5e1"
ARCHIVE="koon-shell-linux-x86_64.tar.gz"
URL="https://github.com/egehansimarikk/koon-shell/releases/download/${VERSION}/${ARCHIVE}"

fail() {
    echo "koon-shell: $*" >&2
    exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- download and verify -----------------------------------------------------

curl -fsSL --retry 5 -o "$work/$ARCHIVE" "$URL"
curl -fsSL --retry 5 -o "$work/$ARCHIVE.sha256" "$URL.sha256"

published="$(awk 'NR == 1 { print $1 }' "$work/$ARCHIVE.sha256")"
[[ "$published" == "$SHA256" ]] ||
    fail "the release's .sha256 ($published) does not match the pinned $SHA256"
(cd "$work" && sha256sum -c "$ARCHIVE.sha256") ||
    fail "$ARCHIVE does not match its checksum"

# --- check the archive's contents ---------------------------------------------

# Only directories and regular files, all of them under usr/. No links, device
# files, absolute paths or "..".
while read -r type path; do
    case "$type" in
        d | -) ;;
        *) fail "unexpected entry type '$type' for $path" ;;
    esac
    case "$path" in
        usr/*) ;;
        *) fail "entry outside usr/: $path" ;;
    esac
    [[ "/$path/" != */../* ]] || fail "entry with '..': $path"
done < <(tar -tvzf "$work/$ARCHIVE" | awk '{ print substr($1, 1, 1), $NF }')

# Never replace a file from a package or from the base image.
while read -r path; do
    [[ "$path" == */ ]] && continue
    [[ ! -e "/$path" && ! -L "/$path" ]] || fail "/$path already exists"
done < <(tar -tzf "$work/$ARCHIVE")

# --- install -------------------------------------------------------------------

# --no-overwrite-dir keeps the owner and mode of existing directories such as
# /usr/bin.
tar -xzf "$work/$ARCHIVE" -C / --no-same-owner --no-overwrite-dir

executables=(koon-panel koon-dock koon-launcher start-koon-desktop)
for name in "${executables[@]}"; do
    chmod 0755 "/usr/bin/$name"
    [[ -x "/usr/bin/$name" ]] || fail "/usr/bin/$name is not executable"
done

session=/usr/share/wayland-sessions/koon-desktop.desktop
[[ -f "$session" ]] || fail "$session is missing"
# The greeter's default command (files/shell/etc/greetd/config.toml) is the
# same one.
grep -qx 'Exec=start-koon-desktop' "$session" ||
    fail "$session no longer runs start-koon-desktop. Check the new release"

# The session script and its helpers.
for cmd in labwc swaybg swaylock swayidle mako foot; do
    command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
done
# The binaries load these at run time. (Not "ldconfig -p | grep -q": with
# pipefail, grep stopping early can fail the pipe.)
libs="$(ldconfig -p)"
for lib in libwayland-client.so.0 libxkbcommon.so.0; do
    [[ "$libs" == *"$lib "* ]] || fail "$lib is missing"
done

# --- SELinux labels ------------------------------------------------------------

# SELinux is off inside the build container, so restorecon cannot label files
# here. The image's files are labelled from the policy when it is committed and
# deployed. Check that the policy gives them the usual types: bin_t for the
# programs (the greeter starts start-koon-desktop) and usr_t for the data.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    for name in "${executables[@]}"; do
        got="$(type_of "/usr/bin/$name")"
        [[ "$got" == bin_t ]] || fail "/usr/bin/$name would be labelled $got, not bin_t"
    done
    got="$(type_of "$session")"
    [[ "$got" == usr_t ]] || fail "$session would be labelled $got, not usr_t"
else
    echo "koon-shell: matchpathcon not found; SELinux types not checked" >&2
fi

echo "Kōon Desktop ${VERSION} installed: $(tar -tzf "$work/$ARCHIVE" | grep -vc '/$') files"
