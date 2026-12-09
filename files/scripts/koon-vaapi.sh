#!/usr/bin/env bash
# Build step (every edition): check that hardware video decoding (VA-API) has
# its drivers.
#
# The bases bring them, so nothing is installed here: Mesa from negativo17's
# multimedia repository (radeonsi for AMD, built with H.264, H.265, VP9 and AV1),
# Intel's iHD (Broadwell and newer) and i965 (older) drivers, and
# libva-nvidia-driver (nvidia-vaapi-driver, NVDEC). RPM Fusion's
# mesa-va-drivers-freeworld would conflict with that Mesa. Firefox and Kōon
# Browser are set up to use them (files/system/etc/firefox/pref,
# files/system/etc/koon-browser/flags.conf).
set -euo pipefail

fail() {
    echo "koon-vaapi: $*" >&2
    exit 1
}

dri=/usr/lib64/dri
for driver in radeonsi iHD i965 nvidia; do
    [[ -f "$dri/${driver}_drv_video.so" ]] ||
        fail "$dri/${driver}_drv_video.so is missing. Check the base image"
done
command -v vainfo >/dev/null || fail "vainfo is not installed (libva-utils)"

# Fedora's own Mesa has no H.264 or H.265; the base's is negativo17's.
vendor="$(rpm -qf --qf '%{VENDOR}' "$dri/radeonsi_drv_video.so")"
[[ "$vendor" == *negativo17* ]] ||
    echo "koon-vaapi: warning: radeonsi comes from '$vendor', not negativo17; AMD may lack H.264/H.265" >&2

echo "VA-API drivers: radeonsi ($vendor), iHD, i965, nvidia"
