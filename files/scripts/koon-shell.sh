#!/usr/bin/env bash
# Build step (Shell Edition only): install the Kōon Desktop from the
# koon-shell release.
#
# koon-shell is the whole Kōon Desktop on the labwc compositor: panel (with
# Quick Settings and the volume/brightness OSD), dock, launcher, notification
# centre (koon-notify), lock screen (koon-lock) and greetd login screen
# (koon-greeter), the first-login welcome window (koon-welcome), the settings
# app (koon-settings, with its koon-settings.desktop entry) and a system tray
# in the panel. The packages it runs with (labwc, swaybg, swayidle, kitty,
# greetd) come from koon-shell.yml, before this script. Never add this to
# koon-kde.yml: the KDE Edition stays Plasma only.
#
# Its labwc autostart (seeded to ~/.config/koon/labwc at first login) also
# starts kanshi and, from the koon-apps suite that koon-apps.sh installs later
# (common.yml), the clipboard recorder and the saved wallpaper.
# koon-labwc-migration.sh appends Kōon Hub's error watcher to it.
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

VERSION="v0.1.6"
SHA256="029bd8abec80da5bb70eef01f461170cb4e2c2f096ca8dcb696c6276547fc17b"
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

# List the archive once and search the list, never "tar -tzf | grep -q": with
# pipefail, grep stopping at the first match kills tar with SIGPIPE (exit 141)
# while it still lists the entries after the match, and the check fails even
# though the file is there.
files="$work/files"
tar -tzf "$work/$ARCHIVE" >"$files"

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
done <"$files"

# --- install -------------------------------------------------------------------

# The greeter's locked-down labwc config ("kiosk": no key or mouse bindings,
# so Super+Enter cannot open a terminal on the login screen).
# files/shell/etc/greetd/config.toml starts labwc with it.
GREETER_RC="usr/share/koon/labwc-greeter.xml"
grep -qx "$GREETER_RC" "$files" ||
    fail "$GREETER_RC is not in the archive. Check the new release"

# The PAM file must be in the archive: without it koon-lock falls back to the
# "login" service, and a missing file would hide a changed release layout.
grep -qx "$PAM_FILE" "$files" ||
    fail "$PAM_FILE is not in the archive. Check the new release"

# Kōon Settings' launcher entry: without it the app is missing from the
# launcher and the panel's settings shortcuts.
SETTINGS_DESKTOP="usr/share/applications/koon-settings.desktop"
grep -qx "$SETTINGS_DESKTOP" "$files" ||
    fail "$SETTINGS_DESKTOP is not in the archive. Check the new release"

# --no-overwrite-dir keeps the owner and mode of existing directories such as
# /usr/bin and /etc/pam.d.
tar -xzf "$work/$ARCHIVE" -C / --no-same-owner --no-overwrite-dir

# The eight programs and the session script.
executables=(koon-panel koon-dock koon-launcher koon-notify koon-lock koon-greeter koon-welcome koon-settings start-koon-desktop)
for name in "${executables[@]}"; do
    chmod 0755 "/usr/bin/$name"
    [[ "$(stat -c %a "/usr/bin/$name")" == 755 ]] || fail "/usr/bin/$name is not mode 0755"
done

# The greeter (user greetd) only reads the kiosk config; nobody may change it.
greeter_rc="/$GREETER_RC"
chmod 0644 "$greeter_rc"
[[ "$(stat -c %a "$greeter_rc")" == 644 ]] || fail "$greeter_rc is not mode 0644"
# Without its own bindings labwc loads the defaults (Super+Enter: terminal).
# The file's comments mention <default />, so check it without them.
greeter_xml="$(awk '{
    line = $0; out = ""
    while (line != "") {
        if (in_comment) {
            i = index(line, "-->"); if (!i) { line = ""; break }
            line = substr(line, i + 3); in_comment = 0
        } else {
            i = index(line, "<!--"); if (!i) { out = out line; break }
            out = out substr(line, 1, i - 1); line = substr(line, i + 4); in_comment = 1
        }
    }
    print out
}' "$greeter_rc")"
if [[ "$greeter_xml" != *"<keyboard>"* || "$greeter_xml" != *"<keybind "* ||
    "$greeter_xml" =~ \<default[[:space:]]*/\> ]]; then
    fail "$greeter_rc no longer replaces labwc's default bindings. Check the new release"
fi

settings_desktop="/$SETTINGS_DESKTOP"
chmod 0644 "$settings_desktop"
[[ "$(stat -c %a "$settings_desktop")" == 644 ]] || fail "$settings_desktop is not mode 0644"
grep -qx 'Exec=koon-settings' "$settings_desktop" ||
    fail "$settings_desktop no longer runs koon-settings. Check the new release"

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
for cmd in labwc swaybg swayidle kitty greetd; do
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
# start-koon-desktop), usr_t for the data (the session file, the greeter's
# kiosk config and the settings app's desktop entry) and etc_t for the PAM
# file.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    for name in "${executables[@]}"; do
        got="$(type_of "/usr/bin/$name")"
        [[ "$got" == bin_t ]] || fail "/usr/bin/$name would be labelled $got, not bin_t"
    done
    for data in "$session" "$greeter_rc" "$settings_desktop"; do
        got="$(type_of "$data")"
        [[ "$got" == usr_t ]] || fail "$data would be labelled $got, not usr_t"
    done
    got="$(type_of "$pam")"
    [[ "$got" == etc_t ]] || fail "$pam would be labelled $got, not etc_t"
else
    echo "koon-shell: matchpathcon not found; SELinux types not checked" >&2
fi

echo "Kōon Desktop ${VERSION} installed: $(grep -vc '/$' "$files") files"
