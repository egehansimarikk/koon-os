#!/usr/bin/env bash
# Optional integration regression. Only runs against an isolated display and bus.
set -euo pipefail
for tool in dbus-run-session busctl labwc Xwayland xembedsniproxy nm-applet; do
    command -v "$tool" >/dev/null || { echo "missing $tool" >&2; exit 77; }
done
panel_bin=${1:-"$(dirname "$0")/../../target/debug/koon-panel"}
[[ -x $panel_bin ]] || { echo "Build koon-panel first" >&2; exit 77; }
export panel_bin
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_RUNTIME_DIR="$tmp/run"
export XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state"
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 XDG_CURRENT_DESKTOP=Koon
mkdir -m 700 "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME"
unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY DBUS_SESSION_BUS_ADDRESS KOON_OWNS_SESSION HYPRLAND_INSTANCE_SIGNATURE
timeout 25s dbus-run-session -- bash -euo pipefail <<'SESSION'
labwc -s "printenv DISPLAY" -C "$XDG_CONFIG_HOME" >"$HOME/labwc.log" 2>&1 &
wm=$!
cleanup() {
    local code=$?
    if ((code)); then tail -n 8 "$HOME"/*.log >&2; fi
    for pid in "${client:-}" "${bridge:-}" "${panel:-}" "$wm"; do
        if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || true; fi
    done
    wait || true
}
trap cleanup EXIT
for i in {1..50}; do
    if [[ -S "$XDG_RUNTIME_DIR/wayland-0" ]] && grep -qE '^:[0-9]+$' "$HOME/labwc.log"; then break; fi
    sleep .1
done
DISPLAY=$(grep -m1 -E '^:[0-9]+$' "$HOME/labwc.log")
export DISPLAY WAYLAND_DISPLAY=wayland-0
RUST_LOG=koon_core::dbus::tray=debug "$panel_bin" >"$HOME/panel.log" 2>&1 &
panel=$!
watcher=org.kde.StatusNotifierWatcher
items() { busctl --user --auto-start=no get-property "$watcher" /StatusNotifierWatcher "$watcher" RegisteredStatusNotifierItems; }
empty() {
    for i in {1..50}; do
        if [[ $(items 2>/dev/null) == 'as 0' ]]; then return; fi
        sleep .1
    done
    items >&2
    return 1
}
empty
busctl --user call "$watcher" /StatusNotifierWatcher "$watcher" RegisterStatusNotifierItem s :1.99999/StatusNotifierItem
empty
echo "Dead name rejected"
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$HOME/no-system-bus"
QT_QPA_PLATFORM=xcb xembedsniproxy >"$HOME/proxy.log" 2>&1 &
bridge=$!
sleep .5
GDK_BACKEND=x11 nm-applet --no-agent >"$HOME/applet.log" 2>&1 &
client=$!
for i in {1..50}; do
    entry=$(items)
    if [[ $entry == *'/StatusNotifierItem'* ]]; then break; fi
    sleep .1
done
echo "$entry"
name=$(cut -d'"' -f2 <<<"$entry")
[[ $name == :*/StatusNotifierItem ]]
for property in Id IconName IconPixmap Menu Status; do
    echo "$property"
    busctl --user get-property "${name%%/*}" /StatusNotifierItem org.kde.StatusNotifierItem "$property" | cut -c1-100 || true
done
kill "$client"
wait "$client" || true
client=
empty
echo "XEmbed client removed"
SESSION
