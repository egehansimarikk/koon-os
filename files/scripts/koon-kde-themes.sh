#!/usr/bin/env bash
# Build step (KDE Edition only, from koon-kde.yml): install the MacTahoe themes
# that the "macOS 26 Dark" and "macOS 26 Light" global themes use
# (org.koonos.macos26-dark and org.koonos.macos26-light, in files/kde).
# Nothing here changes the default look: new accounts still start with
# Kōon OS Dark (org.koonos.desktop).
#
# Two archives by Vince Liuice, both pinned by checksum:
#   MacTahoe-kde         a commit (the repository has no releases): Plasma
#                        style, colour schemes, Aurorae window decorations
#                        and the Kvantum widget theme
#   MacTahoe-icon-theme  a release tag: icons and the matching cursors
#
# Only the Dark and Light variants are installed. Their wallpapers, SDDM
# themes (no edition has SDDM), splash screens, layout templates, own
# look-and-feel packages and the 1.25x/1.5x title-bar sizes are left out;
# the Kōon global themes use Kōon wallpapers.
#
# The archives' contents are checked, staged in a temporary folder, checked
# again (only files, folders and links that stay inside the themes), and
# copied to / without replacing anything already there.
#
# To update: change a commit or tag and its SHA256 together (sha256sum of the
# archive at the URL below). KOON_MACTAHOE_KDE_COMMIT, KOON_MACTAHOE_KDE_SHA256,
# KOON_MACTAHOE_ICONS_VERSION and KOON_MACTAHOE_ICONS_SHA256 override them for
# a one-off build; the recipe passes none.
set -euo pipefail

KDE_COMMIT="${KOON_MACTAHOE_KDE_COMMIT:-cbf6a1f71b591d143184855d62f6272ce533e7c3}"
KDE_SHA256="${KOON_MACTAHOE_KDE_SHA256:-b8b427a036438100faeaf2204cde3e5b4e09efc1a06e7b620a072167bd6b4256}"
ICONS_VERSION="${KOON_MACTAHOE_ICONS_VERSION:-2026-09-10}"
ICONS_SHA256="${KOON_MACTAHOE_ICONS_SHA256:-6330369e9e10a28cfc8da598ebf63a7204be705403519963ff84e1cb84719d35}"

KDE_URL="https://github.com/vinceliuice/MacTahoe-kde/archive/${KDE_COMMIT}.tar.gz"
ICONS_URL="https://github.com/vinceliuice/MacTahoe-icon-theme/archive/refs/tags/${ICONS_VERSION}.tar.gz"

# The global themes that use these files (files/kde).
LNF_DIR=/usr/share/plasma/look-and-feel
LNF_PACKAGES=(org.koonos.macos26-dark org.koonos.macos26-light)
PRESET=/usr/share/koon-os/presets/macos26

# Everything this script installs, relative to /. Each must be new.
ROOTS=(
    usr/share/plasma/desktoptheme/MacTahoe-Dark
    usr/share/plasma/desktoptheme/MacTahoe-Light
    usr/share/color-schemes/MacTahoeDark.colors
    usr/share/color-schemes/MacTahoeLight.colors
    usr/share/aurorae/themes/MacTahoe-Dark
    usr/share/aurorae/themes/MacTahoe-Light
    usr/share/Kvantum/MacTahoe
    usr/share/icons/MacTahoe
    usr/share/icons/MacTahoe-dark
    usr/share/icons/MacTahoe-light
    usr/share/licenses/koon-macos-themes
)

fail() {
    echo "koon-kde-themes: $*" >&2
    exit 1
}

edition="$(cat /usr/share/koon-os/edition 2>/dev/null || true)"
[[ "$edition" == kde ]] || fail "KDE Edition only (edition is '$edition')"
[[ "$KDE_COMMIT" =~ ^[0-9a-f]{40}$ ]] || fail "KDE_COMMIT is not a full commit id"
[[ "$KDE_SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "KDE_SHA256 is not pinned"
[[ "$ICONS_SHA256" =~ ^[0-9a-f]{64}$ ]] || fail "ICONS_SHA256 is not pinned"

for root in "${ROOTS[@]}"; do
    [[ ! -e "/$root" && ! -L "/$root" ]] || fail "/$root already exists"
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- download, verify and unpack -------------------------------------------------

# fetch NAME URL SHA256: prints the unpacked top folder.
fetch() {
    local name="$1" url="$2" sum="$3" dir="$work/src-$1" top
    curl -fsSL --retry 5 -o "$work/$name.tar.gz" "$url"
    echo "$sum  $work/$name.tar.gz" | sha256sum -c --quiet - ||
        fail "$name does not match its pinned checksum ($url)"
    # An empty folder of its own. GNU tar drops leading "/" and refuses "..",
    # and creates links only after the files, so nothing lands outside it.
    mkdir "$dir"
    tar -xzf "$work/$name.tar.gz" -C "$dir" --no-same-owner --no-same-permissions
    shopt -s nullglob dotglob
    local entries=("$dir"/*)
    shopt -u nullglob dotglob
    ((${#entries[@]} == 1)) && [[ -d "${entries[0]}" && ! -L "${entries[0]}" ]] ||
        fail "$name does not unpack to a single folder"
    top="${entries[0]}"
    # Only files, folders and links that resolve inside the archive.
    local odd
    odd="$(find "$top" ! -type f ! -type d ! -type l -print -quit)"
    [[ -z "$odd" ]] || fail "$name has an unexpected entry: ${odd#"$top"/}"
    local link target
    while IFS= read -r -d '' link; do
        target="$(readlink -m "$link")"
        [[ "$target" == "$top"/* ]] || fail "$name has a link out of the archive: ${link#"$top"/}"
    done < <(find "$top" -type l -print0)
    printf '%s\n' "$top"
}

kde="$(fetch mactahoe-kde "$KDE_URL" "$KDE_SHA256")"
icons="$(fetch mactahoe-icons "$ICONS_URL" "$ICONS_SHA256")"

for required in color-schemes/MacTahoeDark.colors color-schemes/MacTahoeLight.colors \
    plasma/desktoptheme/MacTahoe-Dark/metadata.json plasma/desktoptheme/MacTahoe-Light/metadata.json \
    plasma/desktoptheme/icons aurorae/metadata.json aurorae/Darkrc aurorae/Lightrc \
    aurorae/MacTahoe-Dark/decoration.svg aurorae/MacTahoe-Light/decoration.svg \
    aurorae/icons-Dark/close.svg aurorae/icons-Light/close.svg \
    Kvantum/MacTahoe/MacTahoe.kvconfig Kvantum/MacTahoe/MacTahoeDark.kvconfig LICENSE; do
    [[ -e "$kde/$required" ]] || fail "MacTahoe-kde has no $required. Check the new commit"
done
for required in install.sh src/index.theme COPYING cursors/dist/cursors cursors/dist-dark/cursors; do
    [[ -e "$icons/$required" ]] || fail "MacTahoe-icon-theme has no $required. Check the new release"
done

# --- stage ---------------------------------------------------------------------------

stage="$work/stage"
share="$stage/usr/share"
mkdir -p "$share"/{plasma/desktoptheme,color-schemes,aurorae/themes,Kvantum,icons,licenses/koon-macos-themes}

for variant in Dark Light; do
    # Plasma style, with its panel and tray icons inside, as upstream installs it.
    cp -R "$kde/plasma/desktoptheme/MacTahoe-$variant" "$share/plasma/desktoptheme/"
    cp -R "$kde/plasma/desktoptheme/icons" "$share/plasma/desktoptheme/MacTahoe-$variant/icons"

    cp "$kde/color-schemes/MacTahoe$variant.colors" "$share/color-schemes/"

    # Aurorae window decoration, put together as upstream's install.sh does.
    # KWin names it __aurorae__svg__MacTahoe-<variant>.
    aurorae="$share/aurorae/themes/MacTahoe-$variant"
    mkdir -p "$aurorae"
    cp "$kde/aurorae/MacTahoe-$variant"/*.svg "$aurorae/"
    cp "$kde/aurorae/icons-$variant"/*.svg "$aurorae/"
    cp "$kde/aurorae/${variant}rc" "$aurorae/MacTahoe-${variant}rc"
    sed "s/theme_name/MacTahoe-$variant/g" "$kde/aurorae/metadata.json" >"$aurorae/metadata.json"
done

# Kvantum: one folder with both MacTahoe (light) and MacTahoeDark; Kvantum
# finds a <name>Dark theme inside the <name> folder. kvantum-sync writes
# theme=MacTahoe or theme=MacTahoeDark (presets/macos26/Kvantum).
cp -R "$kde/Kvantum/MacTahoe" "$share/Kvantum/"
# Glass windows: upstream already has translucent windows with KWin's blur
# behind them; these let it show. Windows (Dolphin's sidebar among them) get a
# little see-through, and Dolphin's file view too. Each key must be there once,
# with upstream's value, so a new commit that changes them fails here.
for kvconfig in "$share/Kvantum/MacTahoe/MacTahoe.kvconfig" "$share/Kvantum/MacTahoe/MacTahoeDark.kvconfig"; do
    for setting in translucent_windows=true blurring=true blur_translucent=true \
        reduce_window_opacity=0 transparent_dolphin_view=false; do
        if [[ "$(grep -c "^${setting%%=*}=" "$kvconfig")" != 1 ]] || ! grep -qx "$setting" "$kvconfig"; then
            fail "${kvconfig##*/} does not have $setting. Check the new commit"
        fi
    done
    sed -i -e 's/^reduce_window_opacity=0$/reduce_window_opacity=25/' \
        -e 's/^transparent_dolphin_view=false$/transparent_dolphin_view=true/' "$kvconfig"
done

# Icons and cursors: upstream's install.sh builds the base MacTahoe theme and
# the -light and -dark variants, which link into it (so all three are needed),
# and copies the cursors into each. It runs on the staging folder only, with a
# clean environment; its gtk-update-icon-cache call is a no-op here, and the
# caches are made below, in place.
mkdir -p "$work/bin"
printf '#!/bin/sh\nexit 0\n' >"$work/bin/gtk-update-icon-cache"
chmod 0755 "$work/bin/gtk-update-icon-cache"
(cd "$work" && env -i PATH="$work/bin:/usr/bin:/bin" HOME="$work" LC_ALL=C \
    bash "$icons/install.sh" --dest "$share/icons") >/dev/null ||
    fail "MacTahoe-icon-theme's install.sh failed"

cp "$kde/LICENSE" "$share/licenses/koon-macos-themes/MacTahoe-kde.LICENSE"
cp "$icons/COPYING" "$share/licenses/koon-macos-themes/MacTahoe-icon-theme.COPYING"

# --- check the staged tree -------------------------------------------------------------

# Exactly the roots above, under usr/share.
expected="$(printf '%s\n' "${ROOTS[@]}" | sort)"
found="$(cd "$stage" && find usr/share -mindepth 2 -maxdepth 3 \
    \( -path 'usr/share/plasma/desktoptheme/*' -o -path 'usr/share/aurorae/themes/*' \
    -o -path 'usr/share/color-schemes/*' -o -path 'usr/share/Kvantum/*' \
    -o -path 'usr/share/icons/*' -o -path 'usr/share/licenses/*' \) -prune -print | sort)"
[[ "$found" == "$expected" ]] ||
    fail "the staged tree is not what this script expects:"$'\n'"$(diff <(echo "$expected") <(echo "$found") || true)"

odd="$(find "$stage" ! -type f ! -type d ! -type l -print -quit)"
[[ -z "$odd" ]] || fail "unexpected staged entry: ${odd#"$stage"/}"
# Links only inside the icon themes, never dangling.
while IFS= read -r -d '' link; do
    target="$(readlink -m "$link")"
    [[ "$target" == "$share/icons/"* ]] || fail "staged link out of the icon themes: ${link#"$stage"/}"
    [[ -e "$link" ]] || fail "dangling staged link: ${link#"$stage"/}"
done < <(find "$stage" -type l -print0)

for variant in dark light; do
    theme="$share/icons/MacTahoe-$variant"
    grep -qx "Name=MacTahoe-$variant" "$theme/index.theme" ||
        fail "the MacTahoe-$variant icon theme has a different Name. Check the new release"
    [[ -e "$theme/cursors/left_ptr" && -e "$theme/cursors/default" ]] ||
        fail "the MacTahoe-$variant cursors are missing. Check the new release"
done
for variant in Dark Light; do
    grep -q "\"Id\": \"MacTahoe-$variant\"" "$share/plasma/desktoptheme/MacTahoe-$variant/metadata.json" ||
        fail "the MacTahoe-$variant Plasma style has a different Id. Check the new commit"
    grep -q "\"Id\": \"MacTahoe-$variant\"" "$share/aurorae/themes/MacTahoe-$variant/metadata.json" ||
        fail "the MacTahoe-$variant window decoration has a different Id"
    grep -qx "Name=MacTahoe$variant" "$share/color-schemes/MacTahoe$variant.colors" ||
        fail "the MacTahoe$variant colour scheme has a different Name. Check the new commit"
done

# --- install ------------------------------------------------------------------------------

# --no-overwrite-dir keeps the owner and mode of existing folders such as
# /usr/share/icons.
tar -C "$stage" -cf - usr | tar -C / -xf - --no-same-owner --no-overwrite-dir

# Root's, read-only for everyone else; files 0644, folders 0755. Links are
# left alone (chmod -R does not follow them).
for root in "${ROOTS[@]}"; do
    chown -Rh root:root "/$root"
    chmod -R u=rwX,go=rX "/$root"
done

if command -v gtk-update-icon-cache >/dev/null; then
    for theme in MacTahoe MacTahoe-dark MacTahoe-light; do
        gtk-update-icon-cache --force --quiet "/usr/share/icons/$theme" ||
            fail "gtk-update-icon-cache failed for $theme"
    done
else
    echo "koon-kde-themes: gtk-update-icon-cache is missing; the icon themes have no cache" >&2
fi

# --- the Kōon global themes must find what they name ---------------------------------------

# ini_get FILE GROUP KEY: the value of KEY under the header GROUP, such as
# "[kdeglobals][Icons]".
ini_get() {
    awk -v group="$2" -v key="$3" '
        /^\[/ { inside = ($0 == group); next }
        inside && index($0, key "=") == 1 { print substr($0, length(key) + 2); exit }
    ' "$1"
}

for package in "${LNF_PACKAGES[@]}"; do
    lnf="$LNF_DIR/$package"
    for required in metadata.json contents/defaults contents/layouts/defaults \
        contents/layouts/org.kde.plasma.desktop-layout.js; do
        [[ -r "$lnf/$required" ]] || fail "$lnf/$required is missing (files/kde)"
    done
    defaults="$lnf/contents/defaults"

    value="$(ini_get "$defaults" '[plasmarc][Theme]' name)"
    [[ -n "$value" && -r "/usr/share/plasma/desktoptheme/$value/metadata.json" ]] ||
        fail "$package: Plasma style '$value' is not installed"
    value="$(ini_get "$defaults" '[kdeglobals][General]' ColorScheme)"
    [[ -n "$value" && -r "/usr/share/color-schemes/$value.colors" ]] ||
        fail "$package: colour scheme '$value' is not installed"
    value="$(ini_get "$defaults" '[kdeglobals][Icons]' Theme)"
    [[ -n "$value" && -r "/usr/share/icons/$value/index.theme" ]] ||
        fail "$package: icon theme '$value' is not installed"
    value="$(ini_get "$defaults" '[kcminputrc][Mouse]' cursorTheme)"
    [[ -n "$value" && -e "/usr/share/icons/$value/cursors/left_ptr" ]] ||
        fail "$package: cursor theme '$value' is not installed"
    value="$(ini_get "$defaults" '[kwinrc][org.kde.kdecoration2]' theme)"
    [[ "$value" == __aurorae__svg__* && -r "/usr/share/aurorae/themes/${value#__aurorae__svg__}/metadata.json" ]] ||
        fail "$package: window decoration '$value' is not installed"
    value="$(ini_get "$lnf/contents/layouts/defaults" '[kwinrc][org.kde.kdecoration2]' ButtonsOnLeft)"
    [[ "$value" == XIA ]] || fail "$package: the title bar buttons are not XIA on the left"
done

# kvantum-sync picks the Kvantum theme from Kvantum/<global theme>.kvconfig.
# Kvantum finds <name> in /usr/share/Kvantum/<name>, and <name>Dark also in
# the <name> folder.
for package in "${LNF_PACKAGES[@]}"; do
    [[ "$(ini_get "$LNF_DIR/$package/contents/defaults" '[kdeglobals][KDE]' widgetStyle)" == kvantum ]] ||
        fail "$package: the widget style is not kvantum"
    value="$(ini_get "$PRESET/Kvantum/$package.kvconfig" '[General]' theme)"
    [[ -n "$value" ]] || fail "$PRESET/Kvantum/$package.kvconfig names no Kvantum theme"
    [[ -r "/usr/share/Kvantum/$value/$value.kvconfig" || ( "$value" == *Dark &&
        -r "/usr/share/Kvantum/${value%Dark}/$value.kvconfig" ) ]] ||
        fail "$package: Kvantum theme '$value' is not installed"
done

# The macOS 26 dock: kvantum-sync starts crystal-dock (koon-kde.yml installs
# it), which copies /etc/xdg/crystal-dock to the account on its first run.
command -v crystal-dock >/dev/null || fail "crystal-dock is not installed (koon-kde.yml)"
for required in appearance.conf panel_1.conf; do
    [[ -r "/etc/xdg/crystal-dock/KDE/$required" ]] ||
        fail "/etc/xdg/crystal-dock/KDE/$required is missing (files/kde)"
done
# 0 is always visible; with 3 (intelligent auto-hide) the dock flickers at its
# top edge while a window moves near it.
[[ "$(ini_get /etc/xdg/crystal-dock/KDE/panel_1.conf '[General]' visibility)" == 0 ]] ||
    fail "the macOS 26 dock's panel_1.conf does not have visibility=0"
# The zoomed icons must fit in the height the dock reserves, and app names are
# drawn above it: otherwise both cover the bottom of maximised windows.
for setting in panelStyle=6 minimumIconSize=48 maximumIconSize=64 spacingFactor=0.4 \
    floatingMargin=8 showTooltip=false; do
    [[ "$(ini_get /etc/xdg/crystal-dock/KDE/appearance.conf '[General]' "${setting%%=*}")" == "${setting#*=}" ]] ||
        fail "the macOS 26 dock's appearance.conf does not have $setting"
done
[[ "$(ini_get "$PRESET/kwinrc" '[Plugins]' magiclampEnabled)" == true ]] ||
    fail "$PRESET/kwinrc does not turn Magic Lamp on"

echo "koon-kde-themes: MacTahoe-kde ${KDE_COMMIT:0:12} and MacTahoe-icon-theme $ICONS_VERSION installed"
