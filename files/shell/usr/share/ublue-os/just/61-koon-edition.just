# Kōon OS Shell Edition commands, and stand-ins for the KDE Edition's.
#
# Every edition ships a file at this path; the justfile imports it. Commands
# for every edition are in 60-koon.just.

# Open the Kōon Desktop welcome window (language, keyboard, shortcuts, Secure Boot)
koon-welcome:
    #!/usr/bin/bash
    set -euo pipefail
    # koon-shell's own window (since v0.1.2), not the KDE Edition's.
    if [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
        echo "Run this from a terminal inside the Kōon Desktop." >&2
        exit 1
    fi
    exec /usr/bin/koon-welcome

# The names below run KDE Plasma tools in the KDE Edition. Here they are
# private (not in the `ujust` list) and only say so, so scripts and old habits
# that call them get a message and exit status 0, not an error.

[private]
koon-defaults *args:
    @echo "koon-defaults applies KDE Plasma settings (Kōon OS KDE Edition). Nothing was changed. The Shell Edition keeps its settings in ~/.config/koon/."

[private]
layout-deepin *args:
    @echo "layout-deepin changes the KDE Plasma layout (Kōon OS KDE Edition). Nothing was changed."

[private]
layout-default *args:
    @echo "layout-default restores the KDE Plasma layout (Kōon OS KDE Edition). Nothing was changed."
