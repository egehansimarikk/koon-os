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

plymouth-set-default-theme koon

# Fail the build if the theme did not take effect.
[[ "$(plymouth-set-default-theme)" == koon ]]
