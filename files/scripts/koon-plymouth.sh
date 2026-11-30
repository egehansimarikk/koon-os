#!/usr/bin/env bash
# Build step: complete the Kōon Plymouth theme and make it the default.
# The initramfs module must run after this, or the old splash stays at boot.
set -euo pipefail

themes=/usr/share/plymouth/themes
koon="$themes/koon"

# Images for the disk password dialog, reused from Fedora's spinner theme.
for name in bullet capslock entry keyboard keymap-render lock; do
    cp "$themes/spinner/$name.png" "$koon/$name.png"
done

# two-step also loads an "animation" sequence. Reuse the throbber frames.
for frame in "$koon"/throbber-*.png; do
    cp "$frame" "${frame/throbber-/animation-}"
done

# Do not add -R (--rebuild-initrd). It runs a bare "dracut -f", which targets
# the kernel that is running now: in a container build that is the build
# host's kernel, not the image's. The initramfs module at the end of
# common.yml rebuilds the image's initramfs correctly.
plymouth-set-default-theme koon

# Fail the build if the theme did not take effect, or lacks an image.
[[ "$(plymouth-set-default-theme)" == koon ]]
for name in watermark throbber-0001 animation-0001 entry lock bullet; do
    [[ -s "$koon/$name.png" ]] || {
        echo "koon-plymouth: $name.png is missing" >&2
        exit 1
    }
done
