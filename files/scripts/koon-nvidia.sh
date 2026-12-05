#!/usr/bin/env bash
# Build step: complete and verify the NVIDIA stack.
#
# The base image already ships NVIDIA's open kernel modules, built for its own
# kernel and signed with the BlueBuild Secure Boot key. Do not add a second
# kernel module (such as ublue-os/akmods): it would be built for another
# kernel and signed with a key that users have not enrolled.
#
# What the base lacks is the 32-bit libraries that native 32-bit games need.
# They must be exactly the same driver version as the kernel module.
set -euo pipefail

fail() {
    echo "koon-nvidia: $*" >&2
    exit 1
}

# --- the kernel module from the base image ----------------------------------

kernels=(/usr/lib/modules/*/)
(( ${#kernels[@]} == 1 )) || fail "expected one kernel, found ${#kernels[@]}"
kernel="$(basename "${kernels[0]}")"

driver="$(modinfo -k "$kernel" -F version nvidia)" ||
    fail "no NVIDIA module for kernel $kernel. Check the base image"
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

# Packages already in the base are left as they are. The 32-bit driver does not
# depend on the 32-bit Vulkan loader, so that is listed too.
dnf install -y --setopt=install_weak_deps=False \
    "nvidia-driver-$evr.x86_64" \
    "nvidia-driver-cuda-$evr.x86_64" \
    "nvidia-driver-libs-$evr.i686" \
    libva-nvidia-driver.x86_64 \
    "vulkan-loader$loader.x86_64" \
    "vulkan-loader$loader.i686" ||
    fail "cannot install driver $evr and its libraries; see dnf's error above. If negativo17 no longer has the driver, wait for a newer base image"

# Nothing that was installed may have changed.
changed="$(comm -23 <(echo "$before") <(snapshot))"
[[ -z "$changed" ]] || fail "installing changed base packages:"$'\n'"$changed"

for package in nvidia-driver-libs.i686 vulkan-loader.i686; do
    rpm -q "$package" >/dev/null || fail "$package was not installed"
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
