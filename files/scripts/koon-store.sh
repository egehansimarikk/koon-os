#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Kōon Store, the software
# center for Kōon apps and Flathub apps, which apps/build.sh compiled from
# apps/koon-store (see koon-app-files.sh).
#
# That is /usr/bin/koon-store, the desktop entry koon-store.desktop and its icon.
# On a booted image the store sees /run/ostree-booted and never updates itself:
# it is updated with the image.
set -euo pipefail

ENTRY=/usr/share/applications/koon-store.desktop
ICON=/usr/share/icons/hicolor/scalable/apps/koon-store.svg

fail() {
    echo "koon-store: $*" >&2
    exit 1
}

# shellcheck source=files/scripts/koon-app-files.sh
source "$(dirname "${BASH_SOURCE[0]}")/koon-app-files.sh"

install_app koon-store

for file in "$ENTRY" "$ICON"; do
    [[ -f "$file" ]] || fail "$file is missing"
done
grep -qx 'Exec=koon-store' "$ENTRY" || fail "$ENTRY no longer runs koon-store"
for command in curl flatpak; do
    command -v "$command" >/dev/null || fail "$command is not installed (add it to the recipe)"
done
# Needs no display.
/usr/bin/koon-store --version || fail "/usr/bin/koon-store does not run on this image"

echo "koon-store: installed Kōon Store"
