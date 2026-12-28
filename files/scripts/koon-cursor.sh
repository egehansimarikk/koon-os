#!/usr/bin/env bash
# Shell Edition only. Update the release tag and its archive digest together.
set -euo pipefail

VERSION="${KOON_BIBATA_VERSION:-v2.0.7}"
SHA256="${KOON_BIBATA_SHA256:-7d3495864e5bbef02f5e77de760b2905903b63c71495a78ef6306d19a3b556d8}"
theme=Bibata-Modern-Classic
dest="/usr/share/icons/$theme"

fail() {
    echo "koon-cursor: $*" >&2
    exit 1
}

[[ "$(cat /usr/share/koon-os/edition)" == shell ]] || fail "Shell Edition only"
[[ "$VERSION" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "invalid release tag"
[[ "$SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "invalid SHA256"
[[ ! -e "$dest" && ! -L "$dest" ]] || fail "$dest already exists"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -fLsS --retry 3 -o theme.tar.xz \
    "https://github.com/ful1e5/Bibata_Cursor/releases/download/$VERSION/$theme.tar.xz"
printf '%s  theme.tar.xz\n' "$SHA256" | sha256sum --check -
tar --no-same-owner --no-same-permissions -xJf theme.tar.xz -- "$theme"
[[ -s "$theme/index.theme" && -d "$theme/cursors" && -s "$theme/cursors/left_ptr" ]] ||
    fail "incomplete $theme archive"

# Keep cursor aliases as symlinks.
find "$theme" -type d -exec chmod 0755 {} +
find "$theme" -type f -exec chmod 0644 {} +
chown -hR root:root "$theme"
cp -aT "$theme" "$dest"
