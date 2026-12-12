#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Kōon DSP (koondsp), the
# system-wide parametric equalizer that replaces EasyEffects and JamesDSP, from
# its release RPM.
#
# The RPM brings koondsp-ui (the window), koondsp-daemon (the PipeWire engine),
# the user unit koondsp-daemon.service, the desktop entry
# io.github.egehansimarikk.koondsp.desktop and its icons. Its dependencies
# (pipewire-libs, wireplumber >= 0.5, xdg-desktop-portal, ...) come from
# Fedora's repositories. The engine is not enabled for every account: sound
# stays untouched until "ujust koon-audio-eq" (or Kōon DSP's own setting)
# turns it on for that account.
#
# /usr/bin/koondsp and /usr/bin/koon-dsp link to the window. The second is the name
# Kōon Welcome looks for; without it, its Kōon DSP card would offer to download
# another copy into ~/.local.
#
# To update: change the default VERSION and SHA256 together (the release's
# SHA256SUMS comes from the same place, so it proves nothing by itself).
# KOON_DSP_VERSION and KOON_DSP_SHA256 override both for a one-off build.
set -euo pipefail

VERSION="${KOON_DSP_VERSION:-0.1.0}"
SHA256="${KOON_DSP_SHA256:-ed7e7d83eb17d2d3dc9d6310991163b1cb88e0cd6c63f191f81c0c6027159c56}"
RPM="koondsp-${VERSION}-x86_64.rpm"
URL="https://github.com/egehansimarikk/koondsp/releases/download/v${VERSION}/${RPM}"

fail() {
    echo "koon-dsp: $*" >&2
    exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

echo "koon-dsp: downloading $URL"
curl --fail --location --silent --show-error --retry 3 --output "$work/$RPM" "$URL"
echo "$SHA256  $work/$RPM" | sha256sum --check --quiet ||
    fail "checksum mismatch for $RPM"

dnf -y install "$work/$RPM"

for bin in koondsp-ui koondsp-daemon; do
    [[ -x "/usr/bin/$bin" ]] || fail "/usr/bin/$bin is missing"
done
for file in /usr/lib/systemd/user/koondsp-daemon.service \
    /usr/share/applications/io.github.egehansimarikk.koondsp.desktop \
    /usr/share/icons/hicolor/scalable/apps/io.github.egehansimarikk.koondsp.svg; do
    [[ -f "$file" ]] || fail "$file is missing"
done
grep -qx 'Exec=koondsp-ui' /usr/share/applications/io.github.egehansimarikk.koondsp.desktop ||
    fail "the desktop entry no longer runs koondsp-ui (the dock and panel launchers name it)"

for name in koondsp koon-dsp; do
    [[ ! -e "/usr/bin/$name" ]] || fail "/usr/bin/$name already exists. Check the new release"
    ln -s koondsp-ui "/usr/bin/$name"
done

echo "koon-dsp: installed $(rpm -q koondsp)"
