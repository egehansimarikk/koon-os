#!/usr/bin/env bash
# Build step (every edition, from common.yml): install Kōon Browser from its
# koon-apps release.
#
# The browser is released on its own (tags browser-v*), not with the suite:
# a tree under usr/ with the program and CEF in usr/lib/koon-browser, the
# wrapper usr/bin/koon-browser, the desktop entry org.koon.Browser, its icon
# and licenses. This script verifies the archive against the checksum pinned
# below (the .sha256 asset is checked too, but it comes from the same place
# as the archive, so it alone proves nothing), then extracts it to / without
# replacing any file that is already there.
#
# Its WebHID grant and Widevine installer are in Kōon Hub: keep koon-apps.sh
# pinned to a suite release whose koon-hub has --webhid-access.
#
# CEF security fixes reach users only through this pin. To update: change the
# default VERSION and SHA256 together. Both can be set for a one-off build
# with KOON_BROWSER_VERSION and KOON_BROWSER_SHA256; the recipe passes
# neither.
set -euo pipefail

VERSION="${KOON_BROWSER_VERSION:-browser-v0.1.2}"
# From the release's .sha256.
SHA256="${KOON_BROWSER_SHA256:-a129c4ed8e6107471b26e573b25b73c99cf8f8976e4901461f26c8bc552ba159}"
NAME="koon-browser-linux-x86_64"
ARCHIVE="$NAME.tar.gz"
URL="https://github.com/egehansimarikk/koon-apps/releases/download/${VERSION}/${ARCHIVE}"

BINARY=usr/lib/koon-browser/koon-browser
WRAPPER=usr/bin/koon-browser
ENTRY=usr/share/applications/org.koon.Browser.desktop
ICON=usr/share/icons/hicolor/scalable/apps/org.koon.Browser.svg

fail() {
    echo "koon-browser: $*" >&2
    exit 1
}

[[ "$SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "SHA256 is not pinned for $VERSION"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- download and verify -----------------------------------------------------

curl -fsSL --retry 5 -o "$work/$ARCHIVE" "$URL"
curl -fsSL --retry 5 -o "$work/$ARCHIVE.sha256" "$URL.sha256"

published="$(awk 'NR == 1 { print $1 }' "$work/$ARCHIVE.sha256")"
[[ "$published" == "$SHA256" ]] ||
    fail "the release's .sha256 ($published) does not match the pinned $SHA256"
(cd "$work" && sha256sum -c "$ARCHIVE.sha256") ||
    fail "$ARCHIVE does not match its checksum"

# --- check the archive's contents ---------------------------------------------

# Only directories and regular files, all of them under NAME/usr/. No links,
# device files, absolute paths or "..".
while read -r type path; do
    case "$type" in
        d | -) ;;
        *) fail "unexpected entry type '$type' for $path" ;;
    esac
    case "$path" in
        "$NAME/" | "$NAME"/usr/*) ;;
        *) fail "entry outside $NAME/usr/: $path" ;;
    esac
    [[ "/$path/" != */../* ]] || fail "entry with '..': $path"
done < <(tar -tvzf "$work/$ARCHIVE" | awk '{ print substr($1, 1, 1), $NF }')

# The installed paths of the files. Listed once and then searched, never
# "tar -tzf | grep -q": with pipefail, grep stopping early fails the pipe.
files="$work/files"
tar -tzf "$work/$ARCHIVE" >"$work/list"
sed -n "s|^$NAME/\(.*[^/]\)\$|\1|p" "$work/list" >"$files"

for required in "$BINARY" "$WRAPPER" "$ENTRY" "$ICON" usr/lib/koon-browser/libcef.so \
    usr/share/licenses/koon-browser/LICENSE; do
    grep -qxF "$required" "$files" ||
        fail "$required is not in the archive. Check the new release"
done
# Chromium's sandbox uses user namespaces; no setuid helper belongs here.
if grep -q 'chrome-sandbox' "$files"; then
    fail "the archive has a chrome-sandbox helper. Check the new release"
fi

# Never replace a file from a package or from the base image.
while read -r path; do
    [[ ! -e "/$path" && ! -L "/$path" ]] || fail "/$path already exists"
done <"$files"

# --- install -------------------------------------------------------------------

# --no-overwrite-dir keeps the owner and mode of existing directories such as
# /usr/bin and /usr/share.
tar -xzf "$work/$ARCHIVE" -C / --strip-components=1 --no-same-owner --no-overwrite-dir

# Nothing here may be writable by anyone but root, or set-user-ID.
while read -r path; do
    mode=0644
    case "$path" in
        "$BINARY" | "$WRAPPER" | usr/lib/koon-browser/*.so | usr/lib/koon-browser/*.so.1) mode=0755 ;;
    esac
    chmod "$mode" "/$path"
done <"$files"

grep -qx 'Exec=koon-browser %U' "/$ENTRY" ||
    fail "/$ENTRY no longer runs koon-browser. Check the new release"

# Default browser: the desktop entry must claim web pages and links, and the
# wrapper must name the entry in CHROME_DESKTOP, which Chromium uses to tell
# whether it is the default browser.
mime="$(sed -n 's/^MimeType=//p' "/$ENTRY")"
for type in x-scheme-handler/http x-scheme-handler/https text/html; do
    [[ ";$mime" == *";$type;"* ]] ||
        fail "/$ENTRY does not list $type in MimeType. Check the new release"
done
grep -qx 'export CHROME_DESKTOP=org\.koon\.Browser\.desktop' "/$WRAPPER" ||
    fail "/$WRAPPER does not export CHROME_DESKTOP=org.koon.Browser.desktop. Check the new release"

# --- Chromium switches ------------------------------------------------------------

# The release's wrapper starts the browser with the command line only. Make it
# read /etc/koon-browser/flags.conf (files/system: Wayland, VA-API video
# decoding, ANGLE) and then the account's ~/.config/koon-browser-flags.conf,
# as Chromium packages do with chromium-flags.conf. The --version check below
# runs the changed wrapper.
FLAGS_CONF=/etc/koon-browser/flags.conf
[[ -r "$FLAGS_CONF" ]] || fail "$FLAGS_CONF is missing (files/system)"
exec_line='exec /usr/lib/koon-browser/koon-browser "$@"'
grep -qxF "$exec_line" "/$WRAPPER" && [[ "$(grep -c '^exec ' "/$WRAPPER")" == 1 ]] ||
    fail "/$WRAPPER no longer ends with '$exec_line'. Check the new release"
flags_block="$(
    cat <<'BLOCK'
# Kōon OS: Chromium switches from /etc/koon-browser/flags.conf, then from
# ~/.config/koon-browser-flags.conf, before the command line ("#" starts a
# comment). Split on spaces and new lines, never expanded as file names.
set -f
koon_flags=
for koon_conf in /etc/koon-browser/flags.conf "${XDG_CONFIG_HOME:-$HOME/.config}/koon-browser-flags.conf"; do
    [ -r "$koon_conf" ] && koon_flags="$koon_flags $(sed 's/#.*//' "$koon_conf")"
done
# shellcheck disable=SC2086
exec /usr/lib/koon-browser/koon-browser $koon_flags "$@"
BLOCK
)"
wrapper_new="$(mktemp)"
while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ "$line" == "$exec_line" ]]; then
        printf '%s\n' "$flags_block"
    else
        printf '%s\n' "$line"
    fi
done <"/$WRAPPER" >"$wrapper_new"
install -m 0755 "$wrapper_new" "/$WRAPPER"
rm -f "$wrapper_new"
sh -n "/$WRAPPER" || fail "/$WRAPPER is no longer valid sh"
# shellcheck disable=SC2016 # the wrapper's own text, not expanded here
grep -q 'koon-browser \$koon_flags "\$@"$' "/$WRAPPER" || fail "could not add the switches to /$WRAPPER"

# CEF needs the desktop's usual libraries; a base without them fails here, not
# on the user's machine.
missing="$(ldd "/$BINARY" /usr/lib/koon-browser/libcef.so | grep 'not found' || true)"
[[ -z "$missing" ]] || fail "missing libraries (add their packages to the recipe):
$missing"
# Needs no display.
got="$("/$WRAPPER" --version)" || fail "/$WRAPPER --version failed"
[[ "$got" == "koon-browser ${VERSION#browser-v}" ]] ||
    fail "/$WRAPPER reports '$got', not $VERSION"
# The update notice and Kōon Hub's Widevine installer run it.
command -v curl >/dev/null || fail "curl is not installed"

# --- icon cache -----------------------------------------------------------------

# Only packages refresh the cache by themselves. Without this, a cache made
# before these icons and koon-apps.sh's were copied here can hide them.
icons=/usr/share/icons/hicolor
if [[ -f "$icons/icon-theme.cache" ]] && command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -f "$icons"
fi

# --- desktop database -----------------------------------------------------------

# Only packages refresh it by themselves too. Without this, GIO (GNOME Settings
# and others) does not know that the browser opens web pages and links, and
# does not offer it as the default browser.
apps=/usr/share/applications
command -v update-desktop-database >/dev/null ||
    fail "update-desktop-database is not installed (desktop-file-utils)"
update-desktop-database "$apps"
for type in x-scheme-handler/http x-scheme-handler/https text/html; do
    grep -Eq "^$type=(.*;)?org\.koon\.Browser\.desktop;" "$apps/mimeinfo.cache" ||
        fail "$apps/mimeinfo.cache does not list org.koon.Browser.desktop for $type"
done

# --- SELinux labels ------------------------------------------------------------

# SELinux is off inside the build container, so restorecon cannot label files
# here. The image's files are labelled from the policy when it is committed and
# deployed. Check that the policy gives them usual types: bin_t for the
# wrapper, lib_t or bin_t for the program and CEF, usr_t for the desktop entry.
if command -v matchpathcon >/dev/null; then
    type_of() { matchpathcon -n "$1" | cut -d: -f3; }
    got="$(type_of "/$WRAPPER")"
    [[ "$got" == bin_t ]] || fail "/$WRAPPER would be labelled $got, not bin_t"
    for path in "/$BINARY" /usr/lib/koon-browser/libcef.so; do
        got="$(type_of "$path")"
        [[ "$got" == lib_t || "$got" == bin_t ]] || fail "$path would be labelled $got"
    done
    got="$(type_of "/$ENTRY")"
    [[ "$got" == usr_t ]] || fail "/$ENTRY would be labelled $got, not usr_t"
else
    echo "koon-browser: matchpathcon not found; SELinux types not checked" >&2
fi

echo "Kōon Browser ${VERSION#browser-v} installed: $(wc -l <"$files") files"
