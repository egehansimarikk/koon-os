#!/usr/bin/env bash
# Build step (Shell Edition only): install the koon-apps suite from its release.
#
# koon-apps is the Kōon Desktop's utilities: koon-hub (updates and the ujust
# setup recipes), koon-perf, koon-audio, koon-capture, koon-clip and koon-wall.
# koon-shell shows their state and binds their shortcuts, so this runs after
# koon-shell.sh. The tools they call (grim, slurp, wl-clipboard, swaybg,
# notify-send) come from koon-shell.yml. Never add this to koon-kde.yml: the
# KDE Edition stays Plasma only.
#
# The archive's install.sh is not run: "--system" installs to /usr/local, which
# is under /var on this image and so is not updated with it, and it has no
# prefix option. This script puts the same files in /usr/bin,
# /usr/share/applications and /etc/xdg/autostart.
#
# labwc does not run XDG autostart: in the Kōon Desktop, koon-shell's labwc
# autostart starts the two programs the autostart entries name.
#
# To update: change the default VERSION and SHA256 together. Both can be set
# for a one-off build with KOON_APPS_VERSION and KOON_APPS_SHA256; another
# version needs its own checksum. The recipe passes neither.
set -euo pipefail

VERSION="${KOON_APPS_VERSION:-v0.1.0}"
SHA256="${KOON_APPS_SHA256:-3dadb0b5b5c4cd717ebcc7f3b258c5ec31488800f7c26dd58d7882769a10fda7}"
NAME="koon-apps-linux-x86_64"
ARCHIVE="$NAME.tar.gz"
URL="https://github.com/egehansimarikk/koon-apps/releases/download/${VERSION}/${ARCHIVE}"

BINS=(koon-audio koon-capture koon-clip koon-hub koon-perf koon-wall)
ENTRIES=(org.koon.Audio.desktop org.koon.Capture.desktop org.koon.Clip.desktop
    org.koon.Hub.desktop org.koon.Perf.desktop org.koon.Wall.desktop)
AUTOSTART=(org.koon.Clip.Daemon.desktop org.koon.Wall.Restore.desktop)

fail() {
    echo "koon-apps: $*" >&2
    exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- download and verify -----------------------------------------------------

curl -fsSL --retry 5 -o "$work/$ARCHIVE" "$URL"
curl -fsSL --retry 5 -o "$work/$ARCHIVE.sha256" "$URL.sha256"

# The .sha256 asset comes from the same place as the archive, so the pinned
# checksum is the one that counts.
published="$(awk 'NR == 1 { print $1 }' "$work/$ARCHIVE.sha256")"
[[ "$published" == "$SHA256" ]] ||
    fail "the release's .sha256 ($published) does not match the pinned $SHA256"
(cd "$work" && sha256sum -c "$ARCHIVE.sha256") ||
    fail "$ARCHIVE does not match its checksum"

# --- check the archive's contents ---------------------------------------------

# As in koon-shell.sh: list once, never "tar -tzf | grep -q".
files="$work/files"
tar -tzf "$work/$ARCHIVE" >"$files"

# Only directories and regular files, all under the archive's own folder.
while read -r type path; do
    case "$type" in
        d | -) ;;
        *) fail "unexpected entry type '$type' for $path" ;;
    esac
    [[ "$path" == "$NAME/"* ]] || fail "entry outside $NAME/: $path"
    [[ "/$path/" != */../* ]] || fail "entry with '..': $path"
done < <(tar -tvzf "$work/$ARCHIVE" | awk '{ print substr($1, 1, 1), $NF }')

# Exactly these files. A release that adds or drops one would otherwise be
# installed only in part.
expected="$({
    printf '%s\n' LICENSE install.sh
    printf 'bin/%s\n' "${BINS[@]}"
    printf 'share/applications/%s\n' "${ENTRIES[@]}"
    printf 'etc/xdg/autostart/%s\n' "${AUTOSTART[@]}"
} | sed "s|^|$NAME/|" | LC_ALL=C sort)"
actual="$(grep -v '/$' "$files" | LC_ALL=C sort)"
[[ "$actual" == "$expected" ]] ||
    fail "the archive's files differ from the expected list. Check the new release:
$actual"

tar -xzf "$work/$ARCHIVE" -C "$work" --no-same-owner
src="$work/$NAME"

# --- install -------------------------------------------------------------------

# Never replace a file from a package, the base image or koon-shell.
install_file() { # mode source destination
    [[ ! -e "$3" && ! -L "$3" ]] || fail "$3 already exists"
    install -D -m "$1" "$2" "$3"
}

for name in "${BINS[@]}"; do
    install_file 0755 "$src/bin/$name" "/usr/bin/$name"
done
for name in "${ENTRIES[@]}"; do
    install_file 0644 "$src/share/applications/$name" "/usr/share/applications/$name"
done
for name in "${AUTOSTART[@]}"; do
    install_file 0644 "$src/etc/xdg/autostart/$name" "/etc/xdg/autostart/$name"
done
install_file 0644 "$src/LICENSE" /usr/share/licenses/koon-apps/LICENSE

# --- check that they can run ----------------------------------------------------

# The programs link only against glibc, which must be as new as the one they
# were built with. These three print their version without a display.
for name in koon-capture koon-clip koon-wall; do
    "/usr/bin/$name" --version || fail "/usr/bin/$name does not run on this image"
done

# koon-shell's labwc autostart starts these; the XDG entries do not run there.
shell_autostart=/usr/share/koon-shell/labwc/autostart
code="$(grep -v '^[[:space:]]*#' "$shell_autostart")" ||
    fail "$shell_autostart is missing. koon-shell.sh must run first"
for command in 'koon-clip --daemon' 'koon-wall --restore'; do
    [[ "$code" == *"$command"* ]] ||
        fail "$shell_autostart no longer runs '$command'. Check koon-shell"
done

# External tools. (ujust and pactl come from common.yml, which runs later.)
for cmd in grim slurp wl-copy wl-paste swaybg notify-send wpctl powerprofilesctl \
    pkexec flatpak rpm-ostree; do
    command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
done
# Loaded at run time for the windows.
libs="$(ldconfig -p)"
for lib in libwayland-client.so.0 libwayland-egl.so.1 libxkbcommon.so.0 libEGL.so.1; do
    [[ "$libs" == *"$lib "* ]] || fail "$lib is missing"
done

# --- SELinux labels ------------------------------------------------------------

# As in koon-shell.sh: check the types the policy will give the files.
if command -v matchpathcon >/dev/null; then
    check_type() { # type path
        local got
        got="$(matchpathcon -n "$2" | cut -d: -f3)"
        [[ "$got" == "$1" ]] || fail "$2 would be labelled $got, not $1"
    }
    for name in "${BINS[@]}"; do check_type bin_t "/usr/bin/$name"; done
    for name in "${ENTRIES[@]}"; do check_type usr_t "/usr/share/applications/$name"; done
    for name in "${AUTOSTART[@]}"; do check_type etc_t "/etc/xdg/autostart/$name"; done
else
    echo "koon-apps: matchpathcon not found; SELinux types not checked" >&2
fi

echo "koon-apps ${VERSION} installed: ${#BINS[@]} programs"
