#!/usr/bin/env bash
# Build step (every edition): rebuild the initramfs for the image's kernel, so
# it has that kernel's modules, the Kōon boot splash and the Kōon name.
#
# Must be the last step of the build (see common.yml). The kernel version is
# given explicitly: in a build container, "uname -r" is the build host's.
set -euo pipefail

fail() {
    echo "koon-initramfs: $*" >&2
    exit 1
}

kernels=(/usr/lib/modules/*/)
(( ${#kernels[@]} == 1 )) || fail "expected one kernel, found ${#kernels[@]}"
KVER="$(basename "${kernels[0]}")"
# A later module may have pulled Fedora's kernel back in.
[[ "$KVER" == *.koon.* ]] || fail "$KVER is not the Kōon kernel"

# The modules copied below must already be signed (koon-sign-kernel.sh).
[[ -n "$(modinfo -k "$KVER" -F signer nvidia)" ]] || fail "the NVIDIA modules are not signed"

image="/lib/modules/$KVER/initramfs.img"

# The build container cannot copy extended attributes (as in the base image's
# own build).
export DRACUT_NO_XATTR=1
dracut --no-hostonly --kver "$KVER" --reproducible --zstd -v --add ostree -f "$image"
chmod 0600 "$image"

# dracut can skip a module or driver and still succeed.
contents="$(lsinitrd "$image")"
for name in ostree-prepare-root "/$KVER/extra/nvidia/nvidia.ko" plymouth/themes/koon; do
    grep -qF "$name" <<<"$contents" || fail "$name is missing from the initramfs"
done

echo "initramfs ready for $KVER"
