#!/usr/bin/env bash
# Build step (Shell Edition only): install Kōon Files, the file manager, which
# apps/build.sh compiled from apps/koon-files (see koon-app-files.sh).
#
# Folders keep opening in Nautilus (files/shell/etc/xdg/koon-mimeapps.list), which
# is also the one in the dock. Kōon Files is in the launcher, and "Open With"
# offers it.
set -euo pipefail

fail() {
    echo "koon-files: $*" >&2
    exit 1
}

# shellcheck source=files/scripts/koon-app-files.sh
source "$(dirname "${BASH_SOURCE[0]}")/koon-app-files.sh"

install_app koon-files

# Needs no display.
/usr/bin/koon-files --version || fail "/usr/bin/koon-files does not run on this image"
grep -qx 'Exec=koon-files %f' /usr/share/applications/koon-files.desktop ||
    fail "the desktop entry no longer runs koon-files"

echo "koon-files: installed Kōon Files"
