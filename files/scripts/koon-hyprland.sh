#!/usr/bin/env bash
# Fedora 45 has no distro Hyprland. Keep the signed COPR build-only, select
# the Lua API used by the session and fail closed on key or ABI changes.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
base=https://download.copr.fedorainfracloud.org/results/eoinkanro/hyprland
curl -fsSL --retry 4 "$base/pubkey.gpg" -o "$work/key"
echo "4ca1ab4c203619280392518b1c0d438c7302db48f5913d2e38312caf7bc04b69  $work/key" | sha256sum -c -
cat > "$work/koon-hyprland.repo" <<REPO
[koon-hyprland]
name=Koon Hyprland
baseurl=$base/fedora-$(rpm -E %fedora)-x86_64/
enabled=1
skip_if_unavailable=False
gpgcheck=1
gpgkey=file://$work/key
includepkgs=hypr*,aquamarine,glaze,xdg-desktop-portal-hyprland
REPO
# Fedora 45 ships its repo files under /usr/share/dnf5/repos.d.
dnf -y --setopt="reposdir=/etc/yum.repos.d,/etc/distro.repos.d,/usr/share/dnf5/repos.d,$work" --setopt=install_weak_deps=False \
    install hyprland-0.57.2 hyprland-guiutils xdg-desktop-portal-hyprland-1.5.0

# Fedora ships the standalone proxy in plasma-workspace. Avoid pulling in
# plasmashell, its autostarts, polkit agent or another login session.
dnf download --destdir="$work" --arch=x86_64 plasma-workspace
packages=("$work"/plasma-workspace-*.rpm)
test "${#packages[@]}" = 1
rpmkeys --checksig "${packages[0]}"
test ! -e /usr/bin/xembedsniproxy
rpm2cpio "${packages[0]}" | (cd "$work" && cpio -idm ./usr/bin/xembedsniproxy)
install -m 0755 "$work/usr/bin/xembedsniproxy" /usr/bin/xembedsniproxy
for program in Hyprland hyprctl hyprland-dialog xembedsniproxy; do
    links=$(ldd "/usr/bin/$program")
    [[ $links != *'not found'* ]] || { echo "$links" >&2; exit 1; }
done
dnf clean all
