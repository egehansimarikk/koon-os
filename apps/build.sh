#!/usr/bin/env bash
# Builds the Kōon apps and stages them for the image.
#
#   ./build.sh                 every app
#   ./build.sh koon-shell …    only the named ones
#
# The files go to ../files/apps/<app>, laid out like the root file system
# (usr/, etc/). BlueBuild gives files/ to every module, and the scripts in
# files/scripts install them from there (koon-app-files.sh).
#
# Each app has its own cargo call. Cargo turns on every feature that any package
# of a call asks for, in all of them: built together, Kōon Disk, which draws in
# software, would get the other apps' OpenGL renderer. The calls share target/,
# so a crate that two apps use with the same features is compiled once.
#
# The programs run where glibc is at least as new as here. The image is Fedora;
# .github/workflows/build.yml builds them on a Fedora release that is not newer.
set -euo pipefail

cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")"
# Where the apps' own install scripts look for the programs.
export CARGO_TARGET_DIR="$PWD/target"

apps=(koon-files koon-disk koon-dsp koon-store koon-shell koon-apps)

build() { # package…
    cargo build --release --locked "${@/#/--package=}"
}

stage() { # app
    local dest="../files/apps/$1"
    local share="$dest/usr/share"
    local icons="$share/icons/hicolor/scalable/apps"
    # Fresh, so that a file the app no longer has does not stay behind.
    rm -rf "$dest"

    case "$1" in
        koon-files)
            install -Dm755 -t "$dest/usr/bin" target/release/koon-files
            install -Dm644 -t "$share/applications" koon-files/assets/koon-files.desktop
            install -Dm644 -t "$icons" koon-files/assets/koon-files.svg
            ;;
        koon-disk)
            install -Dm755 -t "$dest/usr/bin" target/release/koon-disk
            install -Dm644 -t "$share/applications" koon-disk/assets/*.desktop
            install -Dm644 -t "$share/metainfo" koon-disk/assets/*.metainfo.xml
            install -Dm644 -t "$share/polkit-1/actions" koon-disk/assets/*.policy
            install -Dm644 -t "$icons" koon-disk/assets/*.svg
            ;;
        koon-dsp)
            # Also installs its license.
            koon-dsp/scripts/stage.sh "$PWD/$dest"
            return
            ;;
        koon-store)
            install -Dm755 -t "$dest/usr/bin" target/release/koon-store
            install -Dm644 -t "$share/applications" koon-store/assets/koon-store.desktop
            install -Dm644 -t "$icons" koon-store/assets/koon-store.svg
            ;;
        koon-shell)
            # Also installs its license, and /etc/pam.d/koon-lock.
            koon-shell/scripts/install.sh --prefix /usr --destdir "$dest"
            return
            ;;
        koon-apps)
            # A relative DESTDIR: make splits paths at spaces.
            make --silent -C koon-apps install PREFIX=/usr DESTDIR="../$dest"
            ;;
    esac
    install -Dm644 -t "$share/licenses/$1" "$1/LICENSE"
}

if (($# == 0)); then
    set -- "${apps[@]}"
fi
for app in "$@"; do
    case "$app" in
        koon-files) build files-ui ;;
        koon-disk | koon-store) build "$app" ;;
        koon-dsp) build koondsp-daemon koondsp-ui ;;
        koon-shell)
            build koon-panel koon-dock koon-launcher koon-notify koon-lock \
                koon-greeter koon-polkit-agent koon-settings
            ;;
        koon-apps)
            build koon-hub koon-welcome koon-perf koon-audio koon-capture \
                koon-clip koon-wall
            ;;
        *)
            echo "build.sh: unknown app '$app' (${apps[*]})" >&2
            exit 2
            ;;
    esac
    stage "$app"
done
echo "build.sh: staged in files/apps: $*"
