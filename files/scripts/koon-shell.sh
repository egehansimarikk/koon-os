#!/usr/bin/env bash
# Build step (Shell Edition only): install the Kōon Desktop from the
# koon-shell release.
#
# koon-shell is the whole Kōon Desktop on the Wayfire compositor: panel (with
# Quick Settings and the volume/brightness OSD), dock, launcher, notification
# centre (koon-notify), lock screen (koon-lock) and greetd login screen
# (koon-greeter), the settings
# app (koon-settings, with its koon-settings.desktop entry) and a system tray
# in the panel. The packages it runs with (wayfire, swaybg, swayidle, kitty,
# greetd) come from koon-shell.yml, before this script. Never add this to
# koon-kde.yml: the KDE Edition stays Plasma only.
#
# Its Wayfire config (usr/share/koon-shell/wayfire: wayfire.ini, autostart and
# environment, which start-koon-desktop copies to ~/.config/koon/wayfire when
# an account has no wayfire.ini there) starts kanshi and, from the koon-apps
# suite that koon-apps.sh installs later (common.yml), the clipboard recorder
# and the saved wallpaper. This script appends Kōon Hub's error watcher to its
# autostart: Wayfire runs no XDG autostart.
#
# The release's own welcome window is left out: koon-apps' koon-welcome, which has
# the same name, is in every edition (koon-apps.sh).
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

VERSION="v0.1.7"
SHA256="f5d3bcb0f70e486b97e8b160fd43f5e282591fe23468c903a8005f1e700d60da"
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

# The greeter's locked-down Wayfire config ("kiosk": only the autostart
# plugin, so no binding can open a terminal on the login screen).
# files/shell/etc/greetd/config.toml starts Wayfire with it.
GREETER_INI="usr/share/koon/wayfire-greeter.ini"
grep -qx "$GREETER_INI" "$files" ||
    fail "$GREETER_INI is not in the archive. Check the new release"

# The desktop's default Wayfire config, copied to new accounts.
WAYFIRE_DIR="usr/share/koon-shell/wayfire"
for name in wayfire.ini autostart environment; do
    grep -qx "$WAYFIRE_DIR/$name" "$files" ||
        fail "$WAYFIRE_DIR/$name is not in the archive. Check the new release"
done

# The PAM file must be in the archive: without it koon-lock falls back to the
# "login" service, and a missing file would hide a changed release layout.
grep -qx "$PAM_FILE" "$files" ||
    fail "$PAM_FILE is not in the archive. Check the new release"

# Kōon Settings' launcher entry: without it the app is missing from the
# launcher and the panel's settings shortcuts.
SETTINGS_DESKTOP="usr/share/applications/koon-settings.desktop"
grep -qx "$SETTINGS_DESKTOP" "$files" ||
    fail "$SETTINGS_DESKTOP is not in the archive. Check the new release"

# Replaced by koon-apps' Kōon Welcome, which installs /usr/bin/koon-welcome and
# its own menu entry.
WELCOME=(usr/bin/koon-welcome usr/share/applications/koon-welcome.desktop)

# --no-overwrite-dir keeps the owner and mode of existing directories such as
# /usr/bin and /etc/pam.d.
tar -xzf "$work/$ARCHIVE" -C / --no-same-owner --no-overwrite-dir \
    "${WELCOME[@]/#/--exclude=}"
for path in "${WELCOME[@]}"; do
    [[ ! -e "/$path" ]] || fail "/$path was extracted; koon-apps.sh installs its own"
done

# The seven programs and the session script.
executables=(koon-panel koon-dock koon-launcher koon-notify koon-lock koon-greeter koon-settings start-koon-desktop)
for name in "${executables[@]}"; do
    chmod 0755 "/usr/bin/$name"
    [[ "$(stat -c %a "/usr/bin/$name")" == 755 ]] || fail "/usr/bin/$name is not mode 0755"
done

# The greeter (user greetd) only reads the kiosk config; nobody may change it.
greeter_ini="/$GREETER_INI"
chmod 0644 "$greeter_ini"
[[ "$(stat -c %a "$greeter_ini")" == 644 ]] || fail "$greeter_ini is not mode 0644"

# Value of `key` in [section] of a Wayfire ini file, with continuation lines
# ("\" at the end) joined and comments dropped.
ini_value() {
    awk -v want_section="$2" -v want_key="$3" '
        /^[[:space:]]*#/ { next }
        {
            line = $0
            while (line ~ /\\[[:space:]]*$/ && (getline next_line) > 0) {
                sub(/\\[[:space:]]*$/, "", line)
                line = line " " next_line
            }
        }
        line ~ /^[[:space:]]*\[/ {
            section = line; gsub(/^[[:space:]]*\[|\][[:space:]]*$/, "", section); next
        }
        section == want_section {
            key = line; sub(/[[:space:]]*=.*/, "", key); gsub(/^[[:space:]]+/, "", key)
            if (key == want_key) {
                value = line; sub(/^[^=]*=[[:space:]]*/, "", value)
                gsub(/[[:space:]]+/, " ", value); sub(/ $/, "", value)
                print value
            }
        }' "$1"
}

# Only the autostart plugin: no command bindings (Super+Enter: terminal), no
# window switcher, expo or move/resize. Its only program is the greeter, and
# the emergency exit key is off.
[[ "$(ini_value "$greeter_ini" core plugins)" == autostart ]] ||
    fail "$greeter_ini loads plugins other than autostart. Check the new release"
[[ "$(ini_value "$greeter_ini" core exit)" == disabled ]] ||
    fail "$greeter_ini does not disable Wayfire's exit key. Check the new release"
greeter_autostart="$(ini_value "$greeter_ini" autostart greeter)"
[[ "$greeter_autostart" == koon-greeter ]] ||
    fail "$greeter_ini does not start koon-greeter. Check the new release"

# Every plugin the two configs load ships with Fedora's wayfire package (the
# session script adds the optional pixdecor and winshadows only when they are
# installed). A missing one would leave the desktop without, for instance,
# the window list (foreign-toplevel) or the lock screen (session-lock).
# Fedora puts them in %{_libdir}/wayfire (/usr/lib64 on x86_64).
plugin_dir=""
for dir in /usr/lib64/wayfire /usr/lib/wayfire; do
    [[ -d "$dir" ]] && { plugin_dir="$dir"; break; }
done
[[ -n "$plugin_dir" ]] || fail "no Wayfire plugin directory. Check the wayfire package"
for plugin in $(ini_value "/$WAYFIRE_DIR/wayfire.ini" core plugins) autostart; do
    [[ -f "$plugin_dir/lib$plugin.so" ]] ||
        fail "Wayfire plugin $plugin ($plugin_dir/lib$plugin.so) is missing. Check the wayfire package"
done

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

session=/usr/share/wayland-sessions/koon-shell.desktop
[[ -f "$session" ]] || fail "$session is missing"
# koon-greeter (files/shell/etc/greetd/config.toml) starts the session from
# this file; it is its default (shell.toml, [greeter] default_session).
grep -qx 'Exec=start-koon-desktop' "$session" ||
    fail "$session no longer runs start-koon-desktop. Check the new release"
# koon-greeter sends StartSession as ["/bin/sh", "-c", "exec <Exec>"], and
# greetd joins the arguments with spaces, unquoted, into one shell command:
#   /bin/sh -c exec start-koon-desktop
# runs only `exec` (start-koon-desktop becomes $0), and the login ends back
# at the greeter. With the line below, the joined command runs
# `/bin/sh -c exec /usr/bin/true` in the background (it does nothing) and
# then `exec /usr/bin/start-koon-desktop`. A greeter that passes Exec as it
# is runs the same two commands.
session_exec='/usr/bin/true & exec /usr/bin/start-koon-desktop'
sed -i "s|^Exec=start-koon-desktop\$|Exec=${session_exec//&/\\&}|" "$session"
grep -qxF "Exec=$session_exec" "$session" || fail "could not set Exec in $session"

# start-koon-desktop opens koon-welcome at login unless
# ~/.config/koon/welcome-shown exists. koon-apps' window never writes that file:
# with --autostart it reads its own "Show on startup" setting instead.
starter=/usr/bin/start-koon-desktop
sed -i 's|^\( *\)koon-welcome &$|\1koon-welcome --autostart \&|' "$starter"
grep -q '^ *koon-welcome --autostart &$' "$starter" ||
    fail "could not set koon-welcome's start in $starter. Check the new release"
bash -n "$starter" || fail "$starter is not valid bash"

# Kōon Hub's error watcher. Wayfire runs no XDG autostart, so its
# /etc/xdg/autostart entry does nothing in the Kōon Desktop; the session
# autostart (copied to each new account's ~/.config/koon/wayfire) starts it.
# koon-apps.sh, which installs koon-hub later, checks for this line.
autostart="/$WAYFIRE_DIR/autostart"
cat >>"$autostart" <<'WATCHER'

# Kōon OS: Kōon Hub's error watcher (failed units, low disk space, a broken
# NVIDIA driver, overheating). A second watcher replaces the first.
if command -v koon-hub >/dev/null 2>&1; then
    koon-hub --watch-errors >/dev/null 2>&1 &
fi
WATCHER
sh -n "$autostart" || fail "$autostart is not valid sh"

# The session script and its helpers. koon-notify, koon-lock and
# koon-greeter replace mako, swaylock and tuigreet; swayidle starts koon-lock
# when the session is idle, and Wayfire also hosts the greeter.
for cmd in wayfire swaybg swayidle kitty greetd; do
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
# programs (greetd, labelled xdm_exec_t, runs Wayfire and koon-greeter, then
# start-koon-desktop), usr_t for the data (the session file, the greeter's
# kiosk config, the default Wayfire config and the settings app's desktop
# entry) and etc_t for the PAM file.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    for name in "${executables[@]}"; do
        got="$(type_of "/usr/bin/$name")"
        [[ "$got" == bin_t ]] || fail "/usr/bin/$name would be labelled $got, not bin_t"
    done
    for data in "$session" "$greeter_ini" "$settings_desktop" "/$WAYFIRE_DIR/wayfire.ini" "$autostart"; do
        got="$(type_of "$data")"
        [[ "$got" == usr_t ]] || fail "$data would be labelled $got, not usr_t"
    done
    got="$(type_of "$pam")"
    [[ "$got" == etc_t ]] || fail "$pam would be labelled $got, not etc_t"
else
    echo "koon-shell: matchpathcon not found; SELinux types not checked" >&2
fi

echo "Kōon Desktop ${VERSION} installed: $(grep -vc '/$' "$files") files"
