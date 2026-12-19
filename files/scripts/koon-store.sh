#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Kōon Store, the software
# center for Kōon apps and Flathub apps, from its release RPM.
#
# The RPM brings /usr/bin/koon-store, the desktop entry koon-store.desktop and
# its icon. It needs curl and recommends flatpak; every base image has both.
# On a booted image the store sees /run/ostree-booted and never updates itself:
# it is updated with the image, through this pin.
#
# To update: change the default VERSION and SHA256 together (the release's
# SHA256SUMS.txt comes from the same place, so it proves nothing by itself).
# KOON_STORE_VERSION and KOON_STORE_SHA256 override both for a one-off build.
set -euo pipefail

VERSION="${KOON_STORE_VERSION:-0.1.2}"
SHA256="${KOON_STORE_SHA256:-f3e42d0c4e08f931ce9294febeceb8523387a8c192a270232fa8b7c7a4d27e45}"
RPM="koon-store-${VERSION}-1.x86_64.rpm"
RELEASE="https://github.com/egehansimarikk/Koon-Store/releases/download/v${VERSION}"

ENTRY=/usr/share/applications/koon-store.desktop
ICON=/usr/share/icons/hicolor/scalable/apps/koon-store.svg

fail() {
    echo "koon-store: $*" >&2
    exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

for file in "$RPM" SHA256SUMS.txt; do
    echo "koon-store: downloading $RELEASE/$file"
    curl --fail --location --silent --show-error --retry 3 --output "$work/$file" "$RELEASE/$file"
done

# Against the pin, then against the release's own list.
echo "$SHA256  $work/$RPM" | sha256sum --check --quiet ||
    fail "checksum mismatch for $RPM"
awk -v rpm="$RPM" '$2 == rpm' "$work/SHA256SUMS.txt" >"$work/rpm.sha256"
[[ -s "$work/rpm.sha256" ]] || fail "SHA256SUMS.txt does not list $RPM"
(cd "$work" && sha256sum --check --quiet rpm.sha256) ||
    fail "$RPM does not match SHA256SUMS.txt"

dnf -y install "$work/$RPM"

[[ -x /usr/bin/koon-store ]] || fail "/usr/bin/koon-store is missing"
for file in "$ENTRY" "$ICON"; do
    [[ -f "$file" ]] || fail "$file is missing"
done
grep -qx 'Exec=koon-store' "$ENTRY" ||
    fail "$ENTRY no longer runs koon-store. Check the new release"
for command in curl flatpak; do
    command -v "$command" >/dev/null || fail "$command is not installed (add it to the recipe)"
done
# Needs no display.
got="$(koon-store --version)" || fail "koon-store --version failed"
[[ "$got" == "koon-store $VERSION" ]] || fail "koon-store reports '$got', not $VERSION"

echo "koon-store: installed $(rpm -q koon-store)"
