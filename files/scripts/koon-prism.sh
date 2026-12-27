#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Prism, the default web
# browser, from its release RPM.
#
# The RPM brings Prism and its own Chromium runtime (CEF) in /usr/lib/prism,
# /usr/bin/prism, the desktop entry prism.desktop and its icons. Its
# dependencies (nss, mesa-libgbm, xdg-desktop-portal, ...) come from Fedora's
# repositories. files/system/etc/xdg/mimeapps.list makes it the default
# browser. It parses its own command line and rejects Chromium switches, so do
# not wrap it to add any.
#
# Nothing is pinned: every build, the daily one too, takes the latest release,
# because CEF security fixes must not wait for somebody to change this file. The
# RPM is checked against the release's own SHA256SUMS.txt, which finds a damaged
# download, not a forged release. A release that fails a check below fails the
# build, and installed systems keep the image they have.
# To hold back a bad release, set VERSION (KOON_PRISM_VERSION for a one-off
# build); SHA256 (KOON_PRISM_SHA256) can then name the checksum to expect.
#
# Between images, Kōon Store installs newer releases in the user's home folder
# (over_system in apps/koon-store/src/builtin.rs). That copy's menu entry has the
# same name, prism.desktop, so the dock pins and the default browser follow it.
set -euo pipefail

VERSION="${KOON_PRISM_VERSION:-}"
SHA256="${KOON_PRISM_SHA256:-}"
RELEASES="https://github.com/egehansimarikk/Prism/releases"

BINARY=/usr/lib/prism/prism
ENTRY=/usr/share/applications/prism.desktop
TYPES=(text/html application/xhtml+xml x-scheme-handler/http x-scheme-handler/https)

fail() {
    echo "koon-prism: $*" >&2
    exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

get() { curl --fail --location --silent --show-error --retry 3 "$@"; }

# The page of the latest release redirects to its tag. GitHub's API would tell
# too, but its limit for anonymous requests is shared by all builds on a runner.
if [[ -z "$VERSION" ]]; then
    latest="$(get --head --output /dev/null --write-out '%{url_effective}' "$RELEASES/latest")" ||
        fail "cannot find out the latest release"
    VERSION="${latest##*/v}"
fi
[[ "$VERSION" =~ ^[0-9]+(\.[0-9]+)+$ ]] || fail "'$VERSION' is not a version"

RPM="prism-${VERSION}-1.x86_64.rpm"
URL="$RELEASES/download/v${VERSION}"
if [[ -z "$SHA256" ]]; then
    get --output "$work/SHA256SUMS.txt" "$URL/SHA256SUMS.txt"
    SHA256="$(awk -v rpm="$RPM" '$2 == rpm || $2 == "*" rpm { print $1 }' "$work/SHA256SUMS.txt")"
fi
[[ "$SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "no checksum for $RPM"

echo "koon-prism: downloading $URL/$RPM"
get --output "$work/$RPM" "$URL/$RPM"
echo "$SHA256  $work/$RPM" | sha256sum --check --quiet ||
    fail "checksum mismatch for $RPM"

dnf -y install "$work/$RPM"

for file in "$BINARY" /usr/bin/prism /usr/lib/prism/libcef.so; do
    [[ -x "$file" ]] || fail "$file is missing"
done
for file in "$ENTRY" /usr/share/icons/hicolor/scalable/apps/prism.svg; do
    [[ -f "$file" ]] || fail "$file is missing"
done
# Chromium's sandbox uses user namespaces; no setuid helper belongs here.
[[ ! -e /usr/lib/prism/chrome-sandbox ]] ||
    fail "the package has a chrome-sandbox helper. Check the new release"

grep -qx 'Exec=prism %u' "$ENTRY" ||
    fail "$ENTRY no longer runs prism. Check the new release"

# CEF needs the desktop's usual libraries; a base without them fails here, not
# on the user's machine.
missing="$(ldd "$BINARY" /usr/lib/prism/libcef.so | grep 'not found' || true)"
[[ -z "$missing" ]] || fail "missing libraries (add their packages to the recipe):
$missing"
# Needs no display.
got="$(prism --version)" || fail "prism --version failed"
[[ "$got" == "prism $VERSION" ]] || fail "prism reports '$got', not $VERSION"
# Prism's "make default" setting runs it.
command -v xdg-settings >/dev/null || fail "xdg-settings is not installed (xdg-utils)"

# --- icon cache and desktop database ------------------------------------------

# The package's scriptlet refreshes both but ignores errors. The icon cache
# also covers the Kōon apps' icons, which were copied without a package.
icons=/usr/share/icons/hicolor
if [[ -f "$icons/icon-theme.cache" ]] && command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -f "$icons"
fi
apps=/usr/share/applications
command -v update-desktop-database >/dev/null ||
    fail "update-desktop-database is not installed (desktop-file-utils)"
update-desktop-database "$apps"

# --- default browser ------------------------------------------------------------

for type in "${TYPES[@]}"; do
    grep -Eq "^${type/+/\\+}=(.*;)?prism\.desktop;" "$apps/mimeinfo.cache" ||
        fail "$apps/mimeinfo.cache does not list prism.desktop for $type"
    grep -qxF "$type=prism.desktop" /etc/xdg/mimeapps.list ||
        fail "/etc/xdg/mimeapps.list does not make prism.desktop the default for $type"
done

# --- SELinux labels ------------------------------------------------------------

# SELinux is off inside the build container; the image's files are labelled
# from the policy when it is committed and deployed. Check that the policy
# gives the program and CEF usual types.
if command -v matchpathcon >/dev/null; then
    for path in "$BINARY" /usr/lib/prism/libcef.so; do
        got="$(matchpathcon -n "$path" | cut -d: -f3)"
        [[ "$got" == lib_t || "$got" == bin_t ]] || fail "$path would be labelled $got"
    done
else
    echo "koon-prism: matchpathcon not found; SELinux types not checked" >&2
fi

echo "koon-prism: installed $(rpm -q prism)"
