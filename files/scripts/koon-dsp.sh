#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Kōon DSP (koondsp), the
# system-wide parametric equalizer that replaces EasyEffects and JamesDSP, which
# apps/build.sh compiled from apps/koon-dsp (see koon-app-files.sh).
#
# That is koondsp-ui (the window), koondsp-daemon (the PipeWire engine), the user
# unit koondsp-daemon.service, the desktop entry
# io.github.egehansimarikk.koondsp.desktop and its icons. What they need
# (libpipewire, WirePlumber 0.5 or newer, the file chooser portal) comes with
# every base image; the build fails if one stops shipping it.
#
# The engine is not enabled for every account, so its preset file is left out:
# sound stays untouched until "ujust koon-audio-eq" (or Kōon DSP's own setting)
# turns it on for that account.
#
# /usr/bin/koondsp and /usr/bin/koon-dsp link to the window. The second is the name
# Kōon Welcome looks for; without it, its Kōon DSP card would offer to download
# another copy into ~/.local.
set -euo pipefail

fail() {
    echo "koon-dsp: $*" >&2
    exit 1
}

# shellcheck source=files/scripts/koon-app-files.sh
source "$(dirname "${BASH_SOURCE[0]}")/koon-app-files.sh"

install_app koon-dsp usr/lib/systemd/user-preset/90-koondsp.preset

# Both print their version without a display or a sound server.
for bin in koondsp-ui koondsp-daemon; do
    "/usr/bin/$bin" --version || fail "/usr/bin/$bin does not run on this image"
done
for program in /usr/bin/wireplumber /usr/libexec/xdg-desktop-portal; do
    [[ -x "$program" ]] || fail "$program is missing. Add its package to the recipe"
done
for file in /usr/lib/systemd/user/koondsp-daemon.service \
    /usr/share/applications/io.github.egehansimarikk.koondsp.desktop \
    /usr/share/icons/hicolor/scalable/apps/io.github.egehansimarikk.koondsp.svg; do
    [[ -f "$file" ]] || fail "$file is missing"
done
grep -qx 'ExecStart=/usr/bin/koondsp-daemon' /usr/lib/systemd/user/koondsp-daemon.service ||
    fail "koondsp-daemon.service no longer runs /usr/bin/koondsp-daemon"
grep -qx 'Exec=koondsp-ui' /usr/share/applications/io.github.egehansimarikk.koondsp.desktop ||
    fail "the desktop entry no longer runs koondsp-ui (the dock and panel launchers name it)"

for name in koondsp koon-dsp; do
    [[ ! -e "/usr/bin/$name" ]] || fail "/usr/bin/$name already exists"
    ln -s koondsp-ui "/usr/bin/$name"
done

echo "koon-dsp: installed Kōon DSP"
