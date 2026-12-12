#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Kōon Hub, Kōon Welcome
# and, in the Shell Edition, the rest of the koon-apps suite from its release.
#
# koon-hub is the zero-terminal maintenance app (bootc update and rollback,
# Secure Boot key, the ujust setup recipes) and, with "--watch-errors", the
# service that raises an alert when something breaks. Every edition gets it,
# its menu entry, its icon and its XDG autostart entries
# (org.koon.Hub.Watch.desktop, and org.koon.Hub.Background.desktop for the tray
# icon and update notices).
#
# koon-welcome is the first window after installing: a system overview and setup
# cards. Every edition gets it too. It opens at login while "Show on startup" is
# on (org.koon.Welcome.desktop, "koon-welcome --autostart"). It replaced the KDE
# Edition's Python window and koon-shell's own, whose files koon-shell.sh leaves
# out.
#
# koon-perf, koon-audio, koon-capture, koon-clip and koon-wall are the Kōon
# Desktop's utilities and go to the Shell Edition only: koon-shell shows their
# state and binds their shortcuts, the tools they call come from
# koon-shell.yml, and their autostart entries would record the clipboard on
# the other desktops. The edition comes from /usr/share/koon-os/edition.
#
# The archive's install.sh is not run: "--system" installs to /usr/local, which
# is under /var on this image and so is not updated with it, and it has no
# prefix option. This script puts the files in /usr/bin,
# /usr/share/applications, /usr/share/icons/hicolor/scalable/apps and
# /etc/xdg/autostart. koon-browser.sh, which runs next, refreshes the icon
# cache for these icons and its own.
#
# Wayfire does not run XDG autostart: in the Kōon Desktop, the Wayfire session
# autostart starts the three programs the autostart entries name (koon-shell's
# own file starts two; koon-shell.sh appends the error watcher), and koon-shell's
# start-koon-desktop opens koon-welcome.
#
# To update: change the default VERSION and SHA256 together. Both can be set
# for a one-off build with KOON_APPS_VERSION and KOON_APPS_SHA256; another
# version needs its own checksum. The recipe passes neither.
set -euo pipefail

VERSION="${KOON_APPS_VERSION:-v0.2.0}"
SHA256="${KOON_APPS_SHA256:-42e047e9235f7801d177e49036d859f2aae6b5d9feb7fe46a07c23d45f7586da}"
NAME="koon-apps-linux-x86_64"
ARCHIVE="$NAME.tar.gz"
URL="https://github.com/egehansimarikk/koon-apps/releases/download/${VERSION}/${ARCHIVE}"

BINS=(koon-audio koon-capture koon-clip koon-hub koon-perf koon-wall
    koon-welcome)
ENTRIES=(org.koon.Audio.desktop org.koon.Capture.desktop org.koon.Clip.desktop
    org.koon.Hub.desktop org.koon.Perf.desktop org.koon.Wall.desktop
    org.koon.Welcome.desktop)
AUTOSTART=(org.koon.Clip.Daemon.desktop org.koon.Hub.Background.desktop
    org.koon.Hub.Watch.desktop org.koon.Wall.Restore.desktop org.koon.Welcome.desktop)
ICONS=(org.koon.Audio.svg org.koon.Capture.svg org.koon.Clip.svg
    org.koon.Hub.svg org.koon.Perf.svg org.koon.Wall.svg org.koon.Welcome.svg)
ICON_DIR=share/icons/hicolor/scalable/apps

fail() {
    echo "koon-apps: $*" >&2
    exit 1
}

# --- what this edition gets -----------------------------------------------------

edition_file=/usr/share/koon-os/edition
[[ -f "$edition_file" ]] ||
    fail "$edition_file is missing. The edition's overlay must be copied first"
edition="$(<"$edition_file")"
case "$edition" in
    shell)
        install_bins=("${BINS[@]}")
        install_entries=("${ENTRIES[@]}")
        install_autostart=("${AUTOSTART[@]}")
        install_icons=("${ICONS[@]}")
        ;;
    kde | gnome | cosmic)
        install_bins=(koon-hub koon-welcome)
        install_entries=(org.koon.Hub.desktop org.koon.Welcome.desktop)
        install_autostart=(org.koon.Hub.Background.desktop org.koon.Hub.Watch.desktop
            org.koon.Welcome.desktop)
        install_icons=(org.koon.Hub.svg org.koon.Welcome.svg)
        ;;
    *) fail "unknown edition '$edition' in $edition_file" ;;
esac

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

# Exactly these files, in every edition. A release that adds or drops one would
# otherwise be installed only in part.
expected="$({
    printf '%s\n' LICENSE install.sh
    printf 'bin/%s\n' "${BINS[@]}"
    printf 'share/applications/%s\n' "${ENTRIES[@]}"
    printf 'etc/xdg/autostart/%s\n' "${AUTOSTART[@]}"
    printf '%s\n' "${ICONS[@]/#/$ICON_DIR/}"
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

for name in "${install_bins[@]}"; do
    install_file 0755 "$src/bin/$name" "/usr/bin/$name"
done
for name in "${install_entries[@]}"; do
    install_file 0644 "$src/share/applications/$name" "/usr/share/applications/$name"
done
# Accounts made by older KDE images have the previous welcome window's login entry,
# ~/.config/autostart/koon-welcome.desktop, which runs the same command. With the
# same file name here it replaces this one, as XDG autostart defines, instead of
# opening a second window.
autostart_target() {
    if [[ "$edition" == kde && "$1" == org.koon.Welcome.desktop ]]; then
        echo /etc/xdg/autostart/koon-welcome.desktop
    else
        echo "/etc/xdg/autostart/$1"
    fi
}
for name in "${install_autostart[@]}"; do
    install_file 0644 "$src/etc/xdg/autostart/$name" "$(autostart_target "$name")"
done
for name in "${install_icons[@]}"; do
    install_file 0644 "$src/$ICON_DIR/$name" "/usr/$ICON_DIR/$name"
done
install_file 0644 "$src/LICENSE" /usr/share/licenses/koon-apps/LICENSE

# --- check that they can run ----------------------------------------------------

# The programs link only against glibc, which must be as new as the one they
# were built with. Both print their version without a display.
for name in koon-hub koon-welcome; do
    "/usr/bin/$name" --version || fail "/usr/bin/$name does not run on this image"
done

# What they call. (ujust is common.yml's and koon-dsp, which Kōon Welcome opens,
# koon-dsp.sh's, both installed before this script.)
for cmd in koon-dsp lspci mokutil pkexec flatpak rpm-ostree bootc systemctl journalctl ujust; do
    command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
done
recipes=/usr/share/ublue-os/just/60-koon.just
[[ -f "$recipes" ]] || fail "$recipes, whose recipes koon-hub runs, is missing"
# Loaded at run time for the windows.
libs="$(ldconfig -p)"
for lib in libwayland-client.so.0 libwayland-egl.so.1 libxkbcommon.so.0 libEGL.so.1 libfontconfig.so.1; do
    [[ "$libs" == *"$lib "* ]] || fail "$lib is missing"
done

if [[ "$edition" == shell ]]; then
    # These three print their version without a display too.
    for name in koon-capture koon-clip koon-wall; do
        "/usr/bin/$name" --version || fail "/usr/bin/$name does not run on this image"
    done

    # The Wayfire session autostart starts these; the XDG entries do not run
    # there.
    shell_autostart=/usr/share/koon-shell/wayfire/autostart
    code="$(grep -v '^[[:space:]]*#' "$shell_autostart")" ||
        fail "$shell_autostart is missing. koon-shell.sh must run first"
    for command in 'koon-clip --daemon' 'koon-wall --restore' 'koon-hub --watch-errors'; do
        [[ "$code" == *"$command"* ]] ||
            fail "$shell_autostart does not run '$command'. Check koon-shell and koon-shell.sh"
    done
    grep -q 'koon-welcome --autostart' /usr/bin/start-koon-desktop ||
        fail "start-koon-desktop does not open koon-welcome. Check koon-shell.sh"

    # External tools of the other five apps. powerprofilesctl is Kōon OS's own
    # (files/system/usr/bin/powerprofilesctl, for tuned-ppd): Fedora ships it
    # only with power-profiles-daemon, which conflicts with tuned-ppd.
    for cmd in grim slurp wl-copy wl-paste swaybg notify-send wpctl powerprofilesctl; do
        command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
    done
fi

# --- SELinux labels ------------------------------------------------------------

# As in koon-shell.sh: check the types the policy will give the files.
if command -v matchpathcon >/dev/null; then
    check_type() { # type path
        local got
        got="$(matchpathcon -n "$2" | cut -d: -f3)"
        [[ "$got" == "$1" ]] || fail "$2 would be labelled $got, not $1"
    }
    for name in "${install_bins[@]}"; do check_type bin_t "/usr/bin/$name"; done
    for name in "${install_entries[@]}"; do check_type usr_t "/usr/share/applications/$name"; done
    for name in "${install_autostart[@]}"; do check_type etc_t "$(autostart_target "$name")"; done
    for name in "${install_icons[@]}"; do check_type usr_t "/usr/$ICON_DIR/$name"; done
else
    echo "koon-apps: matchpathcon not found; SELinux types not checked" >&2
fi

echo "koon-apps ${VERSION} installed for the $edition edition: ${install_bins[*]}"
