#!/usr/bin/env bash
# Build step: complete and verify the NVIDIA stack.
#
# koon-kernel.sh, which runs before this, builds NVIDIA's open kernel modules
# for the Kōon kernel. Do not add a second kernel module (such as
# ublue-os/akmods): it would be built for another kernel.
#
# What the base lacks is the 32-bit libraries that native 32-bit games need.
# They must be exactly the same driver version as the kernel module.
set -euo pipefail

fail() {
    echo "koon-nvidia: $*" >&2
    exit 1
}

# --- the kernel module from koon-kernel.sh -----------------------------------

kernels=(/usr/lib/modules/*/)
(( ${#kernels[@]} == 1 )) || fail "expected one kernel, found ${#kernels[@]}"
kernel="$(basename "${kernels[0]}")"

driver="$(modinfo -k "$kernel" -F version nvidia)" ||
    fail "no NVIDIA module for kernel $kernel. Check koon-kernel.sh"
# Only the open kernel modules carry this licence.
[[ "$(modinfo -k "$kernel" -F license nvidia)" == "Dual MIT/GPL" ]] ||
    fail "the NVIDIA module is not the open kernel module"
for module in nvidia-modeset nvidia-drm nvidia-uvm; do
    modinfo -k "$kernel" "$module" >/dev/null || fail "module $module is missing"
done
echo "NVIDIA open kernel modules $driver for kernel $kernel"

# EVR of the installed 64-bit libraries, for example 3:620.73.04-1.fc45.
evr="$(rpm -q --qf '%{EVR}' nvidia-driver-libs.x86_64)"
[[ "$(rpm -q --qf '%{VERSION}' nvidia-driver-libs.x86_64)" == "$driver" ]] ||
    fail "userspace $evr does not match kernel module $driver"

# --- packages ----------------------------------------------------------------

# The base removes these repositories after its build, so add them for this step
# only. Both are needed: the base takes Mesa from negativo17's multimedia
# repository, and without it the 32-bit Mesa dependency would downgrade the
# 64-bit Mesa packages to Fedora's.
added=()
cleanup() {
    if (( ${#added[@]} )); then rm -f "${added[@]}"; fi
}
trap cleanup EXIT

for name in fedora-nvidia fedora-multimedia; do
    repo="/etc/yum.repos.d/koon-$name.repo"
    added+=("$repo")
    curl -fsSL --retry 5 -o "$repo" "https://negativo17.org/repos/$name.repo"
    grep -q '^gpgcheck=1' "$repo" || fail "$name.repo does not require signed packages"
done

# negativo17 keeps only its newest Mesa, so the 32-bit packages may be newer than
# the base's 64-bit ones, and the two share files under /usr/share. Bring the
# 64-bit packages to the same version first, only ever from negativo17: Fedora's
# Mesa lacks H.264 and H.265.
dnf upgrade -y --setopt=install_weak_deps=False --from-repo=fedora-multimedia 'mesa-*' ||
    fail "cannot update Mesa from negativo17; see dnf's error above"

# "name.arch version" of every Mesa and NVIDIA package that is installed now.
snapshot() {
    rpm -qa --qf '%{NAME}.%{ARCH} %{EPOCHNUM}:%{VERSION}-%{RELEASE}\n' \
        'mesa-*' '*nvidia*' | sort
}
before="$(snapshot)"

# The Vulkan loader's two architectures share files under /usr/share, so they
# must be the same version. Fedora can publish a newer one before the base image
# has it: ask for the base's version, not the newest.
loader=""
if installed="$(rpm -q --qf '%{EVR}' vulkan-loader.x86_64)"; then
    loader="-$installed"
fi

# The 32-bit Mesa packages the 32-bit driver needs. They must be named: dnf
# accepts an i686 dependency only if the x86_64 package has the same release, and
# negativo17 can differ there (26.3.3-3 and 26.3.3-4). It then took Fedora's Mesa
# for both architectures instead.
mesa32=(mesa-filesystem mesa-dri-drivers mesa-libgbm mesa-libEGL mesa-libGL mesa-vulkan-drivers)

# Packages already installed are left as they are. The 32-bit driver does not
# depend on the 32-bit Vulkan loader, so that is listed too.
# Steam needs 32-bit PipeWire. Its AAC library must match the base's
# libfdk-aac from negativo17, which obsoletes Fedora's fdk-aac-free.
dnf install -y --setopt=install_weak_deps=False \
    "nvidia-driver-$evr.x86_64" \
    "nvidia-driver-cuda-$evr.x86_64" \
    "nvidia-driver-libs-$evr.i686" \
    libfdk-aac.i686 \
    libva-nvidia-driver.x86_64 mesa-vulkan-drivers.x86_64 libglvnd-glx.{x86_64,i686} \
    "vulkan-loader$loader.x86_64" \
    "vulkan-loader$loader.i686" \
    "${mesa32[@]/%/.i686}" ||
    fail "cannot install driver $evr and its libraries; see dnf's error above. If negativo17 no longer has the driver, wait for a newer base image"

# Nothing that was installed may have changed.
changed="$(comm -23 <(echo "$before") <(snapshot))"
[[ -z "$changed" ]] || fail "installing changed base packages:"$'\n'"$changed"

for package in nvidia-driver-libs.i686 vulkan-loader.i686 libglvnd-glx.i686; do
    rpm -q "$package" >/dev/null || fail "$package was not installed"
done

# Naming the 32-bit packages skips dnf's own check, so compare them here. Only
# the release may differ.
for package in "${mesa32[@]}"; do
    versions="$(rpm -q --qf '%{EPOCHNUM}:%{VERSION}\n' "$package.x86_64" "$package.i686")" ||
        fail "$package is not installed for both architectures"
    [[ "$(sort -u <<< "$versions" | wc -l)" == 1 ]] ||
        fail "$package differs between architectures:"$'\n'"$versions"
done

# --- services ----------------------------------------------------------------

# nvidia-persistenced and nvidia-powerd stay "disabled" on purpose. These udev
# rules start them only when an NVIDIA display device appears, so virtual
# machines and other GPUs boot without failed units. Fail the build if a
# package update drops that behaviour.
for service in nvidia-persistenced nvidia-powerd; do
    [[ -f "/usr/lib/systemd/system/$service.service" ]] || fail "$service.service is missing"
    rule="/usr/lib/udev/rules.d/60-$service.rules"
    grep -qE "ATTR\{vendor\}==\"0x10de\".*SYSTEMD_WANTS.*$service\.service" "$rule" ||
        fail "$rule no longer starts $service on NVIDIA hardware"
done

echo "NVIDIA stack ready: driver $driver with 32-bit libraries"
