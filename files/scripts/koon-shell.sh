#!/usr/bin/env bash
# Build step (Shell Edition only): install the Kōon Desktop, which apps/build.sh
# compiled from apps/koon-shell (see koon-app-files.sh).
#
# koon-shell is the whole Kōon Desktop on the Hyprland compositor: panel (with
# Quick Settings and the volume/brightness OSD), dock, launcher, notification
# centre (koon-notify), lock screen (koon-lock) and greetd login screen
# (koon-greeter), administrator prompts (koon-polkit-agent), the settings
# app (koon-settings, with its koon-settings.desktop entry) and a system tray
# in the panel. The packages it runs with (hyprland, swaybg, swayidle, kitty,
# greetd) come from koon-shell.yml, before this script. Never add this to
# koon-kde.yml: the KDE Edition stays Plasma only.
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

greeter_ini=/usr/share/koon/hyprland-greeter.conf
hyprland_dir=/usr/share/koon-shell/hyprland
autostart="$hyprland_dir/autostart"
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
finger_pam=/etc/pam.d/koon-lock-fingerprint
# Brings up graphical-session.target; without it no portal starts, so Flatpak
# apps and Steam have no file dialogs.
target=/usr/lib/systemd/user/koon-session.target
for file in /usr/lib/systemd/user/koon-dpms.service "$hyprland_dir/invert.frag" "$hyprland_dir/dim-bright.frag" "$hyprland_dir/settings.ini" "$greeter_ini" "$hyprland_dir/hyprland.conf" "$autostart" \
    "$hyprland_dir/environment" "$settings_desktop" "$session" "$pam" "$finger_pam" "$target"; do
    [[ -f "$file" ]] || fail "$file is missing. Check apps/koon-shell/scripts/install.sh"
    [[ "$(stat -c '%a %U' "$file")" == '644 root' ]] || fail "$file is not root's with mode 0644"
done

# No bindings or arbitrary commands on the greeter.
! grep -Eq 'hl\.bind|dofile|require' "$greeter_ini" || fail "unexpected kiosk binding"
grep -Fq 'start-koon-desktop --greeter' "$greeter_ini" || fail "missing greeter"
grep -Fq 'supervise "${KOON_POLKIT_AGENT:-koon-polkit-agent}"' /usr/bin/start-koon-desktop || fail "missing agent"
for backend in gtk hyprland; do
    test -s "/usr/share/xdg-desktop-portal/portals/$backend.portal" || fail "missing $backend portal"
done
# A portal that koon-portals.conf gives to a backend without it does not exist.
portals=/usr/share/xdg-desktop-portal
while IFS='=' read -r interface backend; do
    [[ "$backend" == none ]] && continue
    grep -Eq "^Interfaces=(.*;)?${interface//./\\.}(;|\$)" "$portals/portals/$backend.portal" ||
        fail "$backend has no $interface (koon-portals.conf)"
done < <(grep '^org\.freedesktop\.impl\.portal\.' "$portals/koon-portals.conf")
grep -qx 'default=gtk' "$portals/koon-portals.conf" || fail "koon-portals.conf has no default"
# start-koon-desktop gives D-Bus and systemd --user the session's environment.
command -v dbus-update-activation-environment >/dev/null ||
    fail "dbus-update-activation-environment is missing. Add dbus-tools to the recipe"
# Check both configurations as an unprivileged user without a display.
runtime=$(mktemp -d)
chown nobody "$runtime"
for config in "$greeter_ini" "$hyprland_dir/hyprland.conf"; do
    runuser -u nobody -- env HOME="$runtime" XDG_RUNTIME_DIR="$runtime" \
        KOON_HYPRLAND_CONFIG_DIR="$hyprland_dir" Hyprland --verify-config -c "$config" ||
        fail "invalid $config"
done
rm -rf "$runtime"

old_agent=/usr/libexec/lxqt-policykit-agent
[[ ! -e "$old_agent" && ! -L "$old_agent" ]] ||
    fail "$old_agent exists. Remove lxqt-policykit from the recipe"
ln -s ../bin/koon-polkit-agent "$old_agent"
[[ -x "$old_agent" ]] || fail "$old_agent does not lead to koon-polkit-agent"

grep -qx 'Exec=koon-settings' "$settings_desktop" ||
    fail "$settings_desktop no longer runs koon-settings"

grep -qx 'auth include login' "$pam" ||
    fail "$pam no longer includes the login stack"
# Fedora ships "login" in /etc/pam.d or, for newer packages, /usr/lib/pam.d.
[[ -f /etc/pam.d/login || -f /usr/lib/pam.d/login ]] ||
    fail "the PAM service 'login', which $pam includes, is missing"

# A finger unlocks only through the module that the service names.
grep -Eq '^auth required pam_fprintd\.so( |$)' "$finger_pam" || fail "$finger_pam does not ask for a finger"
[[ -f /usr/lib64/security/pam_fprintd.so ]] || fail "pam_fprintd.so, which $finger_pam uses, is missing"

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

starter=/usr/bin/start-koon-desktop
grep -q 'koon-welcome --autostart' "$starter" || fail "missing welcome"
bash -n "$starter" || fail "invalid session script"
grep -q 'supervise swayidle -w' "$starter" || fail "missing idle lock"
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
# when the session is idle, and Hyprland also hosts the greeter.
for cmd in Hyprland hyprctl busctl xembedsniproxy swaybg swayidle kitty greetd pkexec playerctl; do
    command -v "$cmd" >/dev/null || fail "$cmd is not installed. Check the recipe"
done
# The binaries link to libxkbcommon and load the others at run time (libpam for
# koon-lock and koon-greeter). (Not "ldconfig -p | grep -q": with pipefail,
# grep stopping early can fail the pipe.)
libs="$(ldconfig -p)"
for lib in libwayland-client.so.0 libxkbcommon.so.0 libfontconfig.so.1 libpam.so.0 libayatana-appindicator3.so.1; do
    [[ "$libs" == *"$lib "* ]] || fail "$lib is missing"
done

# --- SELinux labels ------------------------------------------------------------

# SELinux is off inside the build container, so restorecon cannot label files
# here. The image's files are labelled from the policy when it is committed and
# deployed. Check that the policy gives them the usual types: bin_t for the
# programs (greetd, labelled xdm_exec_t, runs Hyprland and koon-greeter, then
# start-koon-desktop), usr_t for the data (the session file, the greeter's
# kiosk config, the default Hyprland config and the settings app's desktop
# entry), etc_t for the PAM file and xdm_etc_t for the kiosk config's copy in
# /etc/greetd, like greetd's own config there.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    for name in "${executables[@]}"; do
        got="$(type_of "/usr/bin/$name")"
        [[ "$got" == bin_t ]] || fail "/usr/bin/$name would be labelled $got, not bin_t"
    done
    for data in "$session" "$greeter_ini" "$settings_desktop" "$hyprland_dir/hyprland.conf" "$autostart"; do
        got="$(type_of "$data")"
        [[ "$got" == usr_t ]] || fail "$data would be labelled $got, not usr_t"
    done
    for service in "$pam" "$finger_pam"; do
        got="$(type_of "$service")"
        [[ "$got" == etc_t ]] || fail "$service would be labelled $got, not etc_t"
    done
else
    echo "koon-shell: matchpathcon not found; SELinux types not checked" >&2
fi

echo "koon-shell: installed the Kōon Desktop"
