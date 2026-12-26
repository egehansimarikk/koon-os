#!/usr/bin/env bash
# Build step (Shell Edition only): install Kōon Disk, the disk health monitor and
# partition manager, which apps/build.sh compiled from apps/koon-disk (see
# koon-app-files.sh).
#
# It runs itself as root through pkexec ("koon-disk --helper") for SMART data and
# partition changes. Its polkit action asks for an administrator's password.
# On a booted image it sees /run/ostree-booted and never updates itself.
set -euo pipefail

POLICY=/usr/share/polkit-1/actions/io.github.egehansimarikk.KoonDisk.policy

fail() {
    echo "koon-disk: $*" >&2
    exit 1
}

# shellcheck source=files/scripts/koon-app-files.sh
source "$(dirname "${BASH_SOURCE[0]}")/koon-app-files.sh"

install_app koon-disk

# The helper needs no display. It says that it is ready, then ends with its input.
/usr/bin/koon-disk --helper </dev/null || fail "/usr/bin/koon-disk does not run on this image"
echo

# pkexec finds the action by this path. Without it, pkexec would use its general
# action, which also serves inactive and remote sessions.
grep -q '<annotate key="org.freedesktop.policykit.exec.path">/usr/bin/koon-disk</annotate>' "$POLICY" ||
    fail "$POLICY is missing or names another program"

# What it runs, looked up only in these folders. parted and fatresize come from
# koon-shell.yml, the others from the base image.
for tool in smartctl parted udisksctl lsblk unshare mount umount \
    mkfs.ext4 e2fsck resize2fs dumpe2fs mkfs.btrfs btrfs \
    mkfs.exfat mkfs.vfat fsck.fat fatresize mkfs.ntfs ntfsresize; do
    [[ -x "/usr/sbin/$tool" || -x "/usr/bin/$tool" ]] ||
        fail "$tool is not installed. Check the recipe"
done
[[ -x /usr/bin/pkexec ]] || fail "pkexec is not installed. Check the recipe"

echo "koon-disk: installed Kōon Disk"
