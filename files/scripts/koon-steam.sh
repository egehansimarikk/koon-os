#!/usr/bin/env bash
# Shared image transaction. Never let RPM Fusion replace the base's GPU stack.
set -euo pipefail
fedora=$(rpm -E %fedora)
repos=$(mktemp -d)
trap 'rm -rf "$repos"' EXIT
for channel in free nonfree; do
    key="/usr/share/distribution-gpg-keys/rpmfusion/RPM-GPG-KEY-rpmfusion-$channel-fedora-$fedora"
    test -s "$key"
    for stream in releases updates; do
        path=x86_64
        [[ $stream != releases ]] || path=Everything/x86_64/os
        cat > "$repos/koon-$channel-$stream.repo" <<REPO
[koon-$channel-$stream]
name=RPM Fusion $channel $stream (Steam only)
baseurl=https://download1.rpmfusion.org/$channel/fedora/$stream/$fedora/$path/
enabled=1
skip_if_unavailable=False
gpgcheck=1
gpgkey=file://$key
includepkgs=steam,steam-devices
REPO
    done
done

# koon-nvidia.sh installed the multilib stack while both negativo17 repos
# were available. Fail if Steam changes any of the installed GPU packages.
gpu_packages() {
    rpm -qa --qf '%{NAME}.%{ARCH} %{EVR}\n' 'mesa-*' '*nvidia*' 'vulkan-loader*' 'libglvnd*' | sort
}
before=$(gpu_packages)
graphics=(mesa-dri-drivers mesa-libEGL mesa-libGL mesa-vulkan-drivers vulkan-loader libglvnd-glx)
# Fedora 45 ships its repo files under /usr/share/dnf5/repos.d.
dnf -y --setopt="reposdir=/etc/yum.repos.d,/etc/distro.repos.d,/usr/share/dnf5/repos.d,$repos" --setopt=install_weak_deps=False \
    install steam steam-devices gamemode mangohud
after=$(gpu_packages)
changed=$(comm -23 <(echo "$before") <(echo "$after"))
[[ -z "$changed" ]] || { echo "Steam changed base GPU packages" >&2; exit 1; }
rpm -q steam steam-devices gamemode mangohud nvidia-driver-libs.i686
rpm -q "${graphics[@]/%/.i686}" "${graphics[@]/%/.x86_64}"
test -x /usr/bin/steam
test -s /usr/share/applications/steam.desktop
dnf clean all
