#!/usr/bin/env bash
# Build step (Shell Edition only): install the Kōon Desktop, which apps/build.sh
# compiled from apps/koon-shell (see koon-app-files.sh).
#
# koon-shell is the whole Kōon Desktop on the Wayfire compositor: panel (with
# Quick Settings and the volume/brightness OSD), dock, launcher, notification
# centre (koon-notify), lock screen (koon-lock) and greetd login screen
# (koon-greeter), administrator prompts (koon-polkit-agent), the settings
# app (koon-settings, with its koon-settings.desktop entry) and a system tray
# in the panel. The packages it runs with (wayfire, swaybg, swayidle, kitty,
# greetd) come from koon-shell.yml, before this script. Never add this to
# koon-kde.yml: the KDE Edition stays Plasma only.
#
# Its Wayfire config (/usr/share/koon-shell/wayfire: wayfire.ini, autostart and
# environment, which start-koon-desktop copies to ~/.config/koon/wayfire when
# an account has no wayfire.ini there) starts kanshi and, from the koon-apps
# suite that koon-apps.sh installs later (common.yml), the clipboard recorder
# and the saved wallpaper. This script appends Kōon Hub's error watcher to its
# autostart: Wayfire runs no XDG autostart.
#
# Its files go under /usr, except the lock screen's PAM service.
set -euo pipefail

fail() {
    echo "koon-shell: $*" >&2
    exit 1
}

# shellcheck source=files/scripts/koon-app-files.sh
source "$(dirname "${BASH_SOURCE[0]}")/koon-app-files.sh"

# --- install -------------------------------------------------------------------

install_app koon-shell

# The eight programs and the session script.
executables=(koon-panel koon-dock koon-launcher koon-notify koon-lock koon-greeter koon-polkit-agent koon-settings start-koon-desktop)
for name in "${executables[@]}"; do
    [[ "$(stat -c %a "/usr/bin/$name")" == 755 ]] || fail "/usr/bin/$name is not mode 0755"
done

# The greeter's locked-down Wayfire config ("kiosk": only the autostart
# plugin, so no binding can open a terminal on the login screen).
# files/shell/etc/greetd/config.toml starts Wayfire with it. The greeter (user
# greetd) only reads it; nobody may change it.
greeter_ini=/usr/share/koon/wayfire-greeter.ini
# The desktop's default Wayfire config, copied to new accounts.
wayfire_dir=/usr/share/koon-shell/wayfire
autostart="$wayfire_dir/autostart"
# Kōon Settings' launcher entry: without it the app is missing from the
# launcher and the panel's settings shortcuts.
settings_desktop=/usr/share/applications/koon-settings.desktop
# koon-greeter (files/shell/etc/greetd/config.toml) starts the session from
# this file; it is its default (shell.toml, [greeter] default_session).
session=/usr/share/wayland-sessions/koon-shell.desktop
# koon-lock checks the password through this service; without it, it falls back
# to the "login" service. PAM reads it as root, from a file root owns; it must
# not be writable by anyone else.
pam=/etc/pam.d/koon-lock
# Brings up graphical-session.target; without it no portal starts, so Flatpak
# apps and Steam have no file dialogs.
target=/usr/lib/systemd/user/koon-session.target
for file in "$greeter_ini" "$wayfire_dir/wayfire.ini" "$autostart" \
    "$wayfire_dir/environment" "$settings_desktop" "$session" "$pam" "$target"; do
    [[ -f "$file" ]] || fail "$file is missing. Check apps/koon-shell/scripts/install.sh"
    [[ "$(stat -c '%a %U' "$file")" == '644 root' ]] || fail "$file is not root's with mode 0644"
done

# The kiosk config where koon-shell's own greetd.toml reads it. Kōon OS's
# config.toml reads the one in /usr, which every image update replaces; an
# edited copy in /etc is kept.
greeter_etc=/etc/greetd/wayfire-greeter.ini
install -D -m 0644 "$greeter_ini" "$greeter_etc"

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
    fail "$greeter_ini loads plugins other than autostart"
[[ "$(ini_value "$greeter_ini" core exit)" == disabled ]] ||
    fail "$greeter_ini does not disable Wayfire's exit key"
# It is started again after a crash, until a login ends Wayfire.
greeter_autostart="$(ini_value "$greeter_ini" autostart greeter)"
# shellcheck disable=SC2016 # compared as text, not expanded
[[ "$greeter_autostart" == 'while koon-greeter; sleep 1; [ -n "$KOON_WAYFIRE_PID" ] && kill -0 "$KOON_WAYFIRE_PID" 2>/dev/null; do :; done' ]] ||
    fail "$greeter_ini does not start koon-greeter as expected"

# Administrator prompts: new accounts' wayfire.ini starts koon-polkit-agent,
# the only agent installed. Accounts created before koon-shell v0.1.11 keep a
# `polkit =` line that tries only other agents, among them lxqt-policykit's,
# which older images had. Without this link they would get no prompts.
polkit_autostart="$(ini_value "$wayfire_dir/wayfire.ini" autostart polkit)"
[[ "$polkit_autostart" == *koon-polkit-agent* ]] ||
    fail "$wayfire_dir/wayfire.ini does not start koon-polkit-agent"
old_agent=/usr/libexec/lxqt-policykit-agent
[[ ! -e "$old_agent" && ! -L "$old_agent" ]] ||
    fail "$old_agent exists. Remove lxqt-policykit from the recipe"
ln -s ../bin/koon-polkit-agent "$old_agent"
[[ -x "$old_agent" ]] || fail "$old_agent does not lead to koon-polkit-agent"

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
for plugin in $(ini_value "$wayfire_dir/wayfire.ini" core plugins) autostart; do
    [[ -f "$plugin_dir/lib$plugin.so" ]] ||
        fail "Wayfire plugin $plugin ($plugin_dir/lib$plugin.so) is missing. Check the wayfire package"
done

grep -qx 'Exec=koon-settings' "$settings_desktop" ||
    fail "$settings_desktop no longer runs koon-settings"

grep -qx 'auth include login' "$pam" ||
    fail "$pam no longer includes the login stack"
# Fedora ships "login" in /etc/pam.d or, for newer packages, /usr/lib/pam.d.
[[ -f /etc/pam.d/login || -f /usr/lib/pam.d/login ]] ||
    fail "the PAM service 'login', which $pam includes, is missing"

grep -qx 'Exec=start-koon-desktop' "$session" ||
    fail "$session no longer runs start-koon-desktop"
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
    fail "could not set koon-welcome's start in $starter"
bash -n "$starter" || fail "$starter is not valid bash"

# Kōon Hub's error watcher. Wayfire runs no XDG autostart, so its
# /etc/xdg/autostart entry does nothing in the Kōon Desktop; the session
# autostart (copied to each new account's ~/.config/koon/wayfire) starts it.
# koon-apps.sh, which installs koon-hub later, checks for this line.
grep -qF -- '--supervise} swayidle -w' "$autostart" ||
    fail "$autostart does not supervise swayidle"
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
for cmd in wayfire swaybg swayidle kitty greetd pkexec playerctl; do
    command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
done
# The binaries link to libxkbcommon and load the others at run time (libpam for
# koon-lock and koon-greeter). (Not "ldconfig -p | grep -q": with pipefail,
# grep stopping early can fail the pipe.)
libs="$(ldconfig -p)"
for lib in libwayland-client.so.0 libxkbcommon.so.0 libfontconfig.so.1 libpam.so.0; do
    [[ "$libs" == *"$lib "* ]] || fail "$lib is missing"
done

# --- SELinux labels ------------------------------------------------------------

# SELinux is off inside the build container, so restorecon cannot label files
# here. The image's files are labelled from the policy when it is committed and
# deployed. Check that the policy gives them the usual types: bin_t for the
# programs (greetd, labelled xdm_exec_t, runs Wayfire and koon-greeter, then
# start-koon-desktop), usr_t for the data (the session file, the greeter's
# kiosk config, the default Wayfire config and the settings app's desktop
# entry), etc_t for the PAM file and xdm_etc_t for the kiosk config's copy in
# /etc/greetd, like greetd's own config there.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    for name in "${executables[@]}"; do
        got="$(type_of "/usr/bin/$name")"
        [[ "$got" == bin_t ]] || fail "/usr/bin/$name would be labelled $got, not bin_t"
    done
    for data in "$session" "$greeter_ini" "$settings_desktop" "$wayfire_dir/wayfire.ini" "$autostart"; do
        got="$(type_of "$data")"
        [[ "$got" == usr_t ]] || fail "$data would be labelled $got, not usr_t"
    done
    got="$(type_of "$pam")"
    [[ "$got" == etc_t ]] || fail "$pam would be labelled $got, not etc_t"
    got="$(type_of "$greeter_etc")"
    [[ "$got" == xdm_etc_t ]] || fail "$greeter_etc would be labelled $got, not xdm_etc_t"
else
    echo "koon-shell: matchpathcon not found; SELinux types not checked" >&2
fi

echo "koon-shell: installed the Kōon Desktop"
