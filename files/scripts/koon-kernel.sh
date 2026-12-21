#!/usr/bin/env bash
# Build step (every edition): replace the base image's Fedora kernel with the
# Kōon kernel (github.com/egehansimarikk/koon-kernel: BORE, 1000 Hz, full
# preemption, NTSYNC, sched_ext) and rebuild NVIDIA's open kernel modules for it.
#
# The packages come only from the Copr project egehansimarikk/koon-kernel and
# carry ".koon" in their release (7.3.8-300.koon.fc45). If Copr does not have
# them for this Fedora release, the build fails and the published image stays
# as it was.
#
# Run before koon-nvidia.sh, which checks the result against the userspace
# driver, and before koon-initramfs.sh (common.yml).
#
# Nothing here is signed for Secure Boot: koon-sign-kernel.sh (common.yml) does
# that, in a step of its own so that only it can read the key.
set -euo pipefail

copr=egehansimarikk/koon-kernel
repo_id="copr:copr.fedorainfracloud.org:${copr/\//:}"
tag=.koon

fail() {
    echo "koon-kernel: $*" >&2
    exit 1
}

fedora="$(rpm -E %fedora)"

# --- what the base has --------------------------------------------------------

old_kernel="$(rpm -q --qf '%{VERSION}-%{RELEASE}.%{ARCH}' kernel-core)" ||
    fail "the base image has no single kernel-core package"
# The modules must be the same version as the NVIDIA userspace in the base.
driver="$(rpm -q --qf '%{VERSION}' nvidia-driver-libs.x86_64)" ||
    fail "the base image has no NVIDIA driver"

# --- repositories and build-only changes, undone on exit ----------------------

added=()
hooks=/usr/lib/kernel/install.d
saved="$(mktemp -d)"
mkdir -p /var/tmp
tmp_mode="$(stat -c %a /tmp)"
var_tmp_mode="$(stat -c %a /var/tmp)"
cleanup() {
    if (( ${#added[@]} )); then rm -f "${added[@]}"; fi
    if [[ -d "$saved/install.d" ]]; then cp -a "$saved/install.d/." "$hooks/"; fi
    rm -rf "$saved"
    chmod "$tmp_mode" /tmp
    chmod "$var_tmp_mode" /var/tmp
}
trap cleanup EXIT

copr_repo=/etc/yum.repos.d/koon-kernel-copr.repo
added+=("$copr_repo")
curl -fsSL --retry 5 -o "$copr_repo" \
    "https://copr.fedorainfracloud.org/coprs/$copr/repo/fedora-$fedora/koon-kernel.repo" ||
    fail "Copr has no $copr repository for Fedora $fedora"
grep -qxF "[$repo_id]" "$copr_repo" || fail "the Copr repository is not named $repo_id"
grep -q '^gpgcheck=1' "$copr_repo" || fail "the Copr repository does not require signed packages"
# An empty or unreachable repository must stop the build, not be skipped.
sed -i 's/^skip_if_unavailable=.*/skip_if_unavailable=False/' "$copr_repo"

nvidia_repo=/etc/yum.repos.d/koon-kernel-nvidia.repo
added+=("$nvidia_repo")
curl -fsSL --retry 5 -o "$nvidia_repo" https://negativo17.org/repos/fedora-nvidia.repo
grep -q '^gpgcheck=1' "$nvidia_repo" || fail "fedora-nvidia.repo does not require signed packages"

# --- choose the kernel --------------------------------------------------------

# Resolve a pin only in this Copr, before removing anything from the base.
candidate="kernel-core"
if [[ -n "${KERNEL_VERSION:-}" ]]; then
    [[ "$KERNEL_VERSION" =~ ^[0-9][0-9A-Za-z._+~-]*\.koon\.fc[0-9]+$ ]] ||
        fail "invalid KERNEL_VERSION"
    candidate="kernel-core-$KERNEL_VERSION.x86_64"
fi
release="$(dnf -q repoquery --refresh --repo="$repo_id" --arch=x86_64 --latest-limit=1 \
    --qf '%{version}-%{release}\n' "$candidate")" ||
    fail "cannot read the Copr repository $copr for Fedora $fedora. Has its first build finished?"
[[ "$release" == *"$tag".* && "$release" != *$'\n'* ]] ||
    fail "Copr has no $tag kernel for Fedora $fedora (got '${release:-nothing}')"
[[ -z "${KERNEL_VERSION:-}" || "$release" == "$KERNEL_VERSION" ]] ||
    fail "Copr did not return the requested kernel $KERNEL_VERSION"
kernel="$release.x86_64"
echo "Replacing kernel $old_kernel with $kernel"

# --- replace it ---------------------------------------------------------------

# kernel-modules-extra is in the base. Left behind, it would keep a second
# /usr/lib/modules folder, so it is replaced with the others.
packages=(kernel kernel-core kernel-modules kernel-modules-core kernel-modules-extra)
# Only to build the NVIDIA modules; removed again below. akmods needs
# kernel-devel-matched.
devel=(kernel-devel kernel-devel-matched)

# The kernel packages' scriptlets call kernel-install, whose hooks would build
# an initramfs here. koon-initramfs.sh builds it at the end of common.yml.
cp -a "$hooks" "$saved/install.d"
for hook in 05-rpmostree.install 50-dracut.install; do
    [[ -f "$hooks/$hook" ]] || continue
    printf '#!/bin/sh\nexit 0\n' >"$hooks/$hook"
done

# Every stock kernel package, and the NVIDIA modules built for that kernel.
# --nodeps: packages that need "kernel" get it back in the next step.
mapfile -t old < <(
    for package in "${packages[@]}" "${devel[@]}"; do
        rpm -q --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}\n' "$package" || true
    done | grep -v 'is not installed$'
    rpm -qa 'kmod-nvidia*'
)
rpm --erase --nodeps "${old[@]}"
# What no package owns: the old initramfs and the modules' .cms files.
rm -rf "/usr/lib/modules/$old_kernel" "/usr/src/kernels/$old_kernel"

# What is installed without any kernel or build tool, as "name.arch".
names() { rpm -qa --qf '%{NAME}.%{ARCH}\n' | sort -u; }
base="$(names)"

# --from-repo: these names may come only from Copr; their dependencies may come
# from Fedora.
dnf install -y --setopt=install_weak_deps=False --from-repo="$repo_id" \
    "${packages[@]/%/-$kernel}" "${devel[@]/%/-$kernel}" ||
    fail "cannot install kernel $kernel from Copr"

# --- NVIDIA open kernel modules -----------------------------------------------

# Without these excludes, dnf replaces the Kōon kernel with a newer one from
# Fedora to satisfy akmods.
excludes=("${packages[@]/#/--exclude=}" "${devel[@]/#/--exclude=}")
dnf install -y --setopt=install_weak_deps=False "${excludes[@]}" akmods ||
    fail "cannot install akmods"
# noscripts: this package's scriptlets start their own builds, one as root
# (which fails) and one in the background.
dnf install -y --setopt=install_weak_deps=False --setopt=tsflags=noscripts \
    "${excludes[@]}" "akmod-nvidia-$driver" ||
    fail "cannot install akmod-nvidia $driver. If negativo17 no longer has it, wait for a newer base image"

# akmods builds as the user "akmods", who needs both to be world-writable.
chmod 1777 /tmp /var/tmp
akmods --force --kernels "$kernel" --kmod nvidia || true
modinfo -k "$kernel" nvidia >/dev/null || {
    cat /var/cache/akmods/nvidia/*.failed.log >&2 || true
    fail "the NVIDIA modules did not build for $kernel"
}

# --- remove the build tools ---------------------------------------------------

# kernel-devel and akmods bring a compiler and about 80 packages, of no use in
# an image. Everything that was not there before goes, except the kernel and
# the NVIDIA modules. rpm refuses if something that stays needs one of them.
# koon-sign-kernel.sh needs this one, and deletes it.
install -D -m 0755 "/usr/src/kernels/$kernel/scripts/sign-file" /usr/libexec/koon-build/sign-file
mapfile -t tools < <(
    comm -13 <(echo "$base") <(names) |
        grep -vxF "$(printf '%s.x86_64\n' "${packages[@]}")" | grep -v '^kmod-nvidia-'
)
rpm --erase "${tools[@]}"
rm -rf "/usr/src/kernels/$kernel" /var/cache/akmods
lost="$(comm -23 <(echo "$base") <(names))"
[[ -z "$lost" ]] || fail "base packages were removed:"$'\n'"$lost"

# --- checks -------------------------------------------------------------------

for package in "${packages[@]}"; do
    [[ "$(rpm -q --qf '%{VERSION}-%{RELEASE}.%{ARCH}' "$package")" == "$kernel" ]] ||
        fail "$package is not $kernel"
done
kernels=(/usr/lib/modules/*/)
[[ "${kernels[*]}" == "/usr/lib/modules/$kernel/" ]] ||
    fail "expected only kernel $kernel, found: ${kernels[*]}"
[[ -s "/usr/lib/modules/$kernel/vmlinuz" ]] || fail "vmlinuz is missing"

depmod -a "$kernel"
# "ujust enable-nouveau" and koon-legacy-gpu.service switch cards older than
# Turing to nouveau, which comes with the kernel.
for module in nvidia nvidia-modeset nvidia-drm nvidia-uvm nouveau; do
    magic="$(modinfo -k "$kernel" -F vermagic "$module")" || fail "module $module is missing"
    [[ "$magic" == "$kernel "* ]] || fail "$module is built for '$magic', not $kernel"
done
[[ "$(modinfo -k "$kernel" -F version nvidia)" == "$driver" ]] ||
    fail "the NVIDIA modules are not version $driver"

echo "Kōon kernel $kernel ready, with NVIDIA modules $driver"
