#!/usr/bin/env bash
# Build step (Shell Edition only): install the Kōon Desktop from the
# koon-shell release.
#
# koon-shell is the whole Kōon Desktop on the labwc compositor: panel (with
# Quick Settings and the volume/brightness OSD), dock, launcher, notification
# centre (koon-notify), lock screen (koon-lock) and greetd login screen
# (koon-greeter). The packages it runs with (labwc, swaybg, swayidle, foot,
# greetd) come from koon-shell.yml, before this script. Never add this to
# koon-kde.yml: the KDE Edition stays Plasma only.
#
# The release archive holds files under usr/ and one file in /etc:
# etc/pam.d/koon-lock, the lock screen's PAM service. This script verifies it
# against the checksum pinned below (the .sha256 asset is checked too, but it
# comes from the same place as the archive, so it alone proves nothing), then
# extracts it to / without replacing any file that is already there.
#
# To update: change VERSION and SHA256 together. The daily rebuild keeps using
# the pinned release until then.
set -euo pipefail

VERSION="v0.1.1"
SHA256="262523ca9d4fc3677d28d9d825238b34e9f73db27086ae1ab9ecd306d6a68ce3"
ARCHIVE="koon-shell-linux-x86_64.tar.gz"
URL="https://github.com/egehansimarikk/koon-shell/releases/download/${VERSION}/${ARCHIVE}"
# The only entry allowed outside usr/.
PAM_FILE="etc/pam.d/koon-lock"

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

# Only directories and regular files, all of them under usr/, except the PAM
# file and its parent directories. No links, device files, absolute paths or
# "..".
while read -r type path; do
    case "$type" in
        d | -) ;;
        *) fail "unexpected entry type '$type' for $path" ;;
    esac
    case "$path" in
        usr/* | etc/ | etc/pam.d/ | "$PAM_FILE") ;;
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

# The PAM file must be in the archive: without it koon-lock falls back to the
# "login" service, and a missing file would hide a changed release layout.
tar -tzf "$work/$ARCHIVE" | grep -qx "$PAM_FILE" ||
    fail "$PAM_FILE is not in the archive. Check the new release"

# --no-overwrite-dir keeps the owner and mode of existing directories such as
# /usr/bin and /etc/pam.d.
tar -xzf "$work/$ARCHIVE" -C / --no-same-owner --no-overwrite-dir

# The six programs and the session script.
executables=(koon-panel koon-dock koon-launcher koon-notify koon-lock koon-greeter start-koon-desktop)
for name in "${executables[@]}"; do
    chmod 0755 "/usr/bin/$name"
    [[ -x "/usr/bin/$name" ]] || fail "/usr/bin/$name is not executable"
done

# koon-lock checks the password through this service. It is read by PAM, as
# root, from a file root owns; it must not be writable by anyone else.
pam="/$PAM_FILE"
chmod 0644 "$pam"
grep -qx 'auth include login' "$pam" ||
    fail "$pam no longer includes the login stack. Check the new release"
# Fedora ships "login" in /etc/pam.d or, for newer packages, /usr/lib/pam.d.
[[ -f /etc/pam.d/login || -f /usr/lib/pam.d/login ]] ||
    fail "the PAM service 'login', which $pam includes, is missing"

session=/usr/share/wayland-sessions/koon-desktop.desktop
[[ -f "$session" ]] || fail "$session is missing"
# koon-greeter (files/shell/etc/greetd/config.toml) starts the session from
# this file; it is its default (shell.toml, [greeter] default_session).
grep -qx 'Exec=start-koon-desktop' "$session" ||
    fail "$session no longer runs start-koon-desktop. Check the new release"

# The session script and its helpers. koon-notify, koon-lock and
# koon-greeter replace mako, swaylock and tuigreet; swayidle starts koon-lock
# when the session is idle, and labwc also hosts the greeter.
for cmd in labwc swaybg swayidle foot greetd; do
    command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
done
# The binaries link only against libc and load these at run time (libpam for
# koon-lock and koon-greeter). (Not "ldconfig -p | grep -q": with pipefail,
# grep stopping early can fail the pipe.)
libs="$(ldconfig -p)"
for lib in libwayland-client.so.0 libxkbcommon.so.0 libpam.so.0; do
    [[ "$libs" == *"$lib "* ]] || fail "$lib is missing"
done

# --- SELinux labels ------------------------------------------------------------

# SELinux is off inside the build container, so restorecon cannot label files
# here. The image's files are labelled from the policy when it is committed and
# deployed. Check that the policy gives them the usual types: bin_t for the
# programs (greetd, labelled xdm_exec_t, runs labwc and koon-greeter, then
# start-koon-desktop), usr_t for the data and etc_t for the PAM file.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    for name in "${executables[@]}"; do
        got="$(type_of "/usr/bin/$name")"
        [[ "$got" == bin_t ]] || fail "/usr/bin/$name would be labelled $got, not bin_t"
    done
    got="$(type_of "$session")"
    [[ "$got" == usr_t ]] || fail "$session would be labelled $got, not usr_t"
    got="$(type_of "$pam")"
    [[ "$got" == etc_t ]] || fail "$pam would be labelled $got, not etc_t"
else
    echo "koon-shell: matchpathcon not found; SELinux types not checked" >&2
fi

echo "Kōon Desktop ${VERSION} installed: $(tar -tzf "$work/$ARCHIVE" | grep -vc '/$') files"
