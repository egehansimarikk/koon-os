# Kōon OS management commands. Run `ujust` to list them.

# Switch the audio buffer and show DAC status: toggle (default), low, safe, status
koon-audio action="toggle":
    #!/usr/bin/bash
    set -euo pipefail
    # pactl translates its output, so parse the untranslated form.
    export LC_ALL=C.UTF-8

    action={{ quote(action) }}
    conf_dir="${XDG_CONFIG_HOME:-$HOME/.config}/pipewire/pipewire.conf.d"
    conf="$conf_dir/99-koon-quantum.conf"

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo." >&2
        exit 1
    fi
    case "$action" in
        toggle) if [[ -f "$conf" ]]; then action=low; else action=safe; fi ;;
        low|safe|status) ;;
        *) echo "Usage: ujust koon-audio [toggle|low|safe|status]" >&2; exit 1 ;;
    esac
    if ! pw-metadata -n settings 0 >/dev/null 2>&1; then
        echo "PipeWire is not running in this session." >&2
        exit 1
    fi
    # Older images' "ujust setup-audio" wrote a 192 kHz clock to the account.
    # Buffers are counted in samples, so they are 4 times larger there for the
    # same time (256 samples = 5.3 ms at 48 kHz = 1024 samples at 192 kHz).
    scale=1
    grep -qsE 'default\.clock\.rate *= *192000' "$conf_dir/99-koon-hifi.conf" && scale=4

    # Change the running server too, so audio does not need a restart.
    set_live() {
        pw-metadata -n settings 0 clock.force-quantum 0 >/dev/null
        pw-metadata -n settings 0 clock.min-quantum "$2" >/dev/null
        pw-metadata -n settings 0 clock.quantum "$1" >/dev/null
    }

    case "$action" in
        safe)
            mkdir -p "$conf_dir"
            printf '%s\n' \
                '# Written by "ujust koon-audio safe". "ujust koon-audio low" removes it.' \
                'context.properties = {' \
                "    default.clock.quantum     = $(( 512 * scale ))" \
                "    default.clock.min-quantum = $(( 512 * scale ))" \
                '}' > "$conf"
            set_live $(( 512 * scale )) $(( 512 * scale ))
            echo "Switched to SAFE mode: $(( 512 * scale )) samples, and apps cannot request less."
            ;;
        low)
            rm -f "$conf"
            set_live $(( 256 * scale )) $(( 64 * scale ))
            echo "Switched to LOW-LATENCY mode: $(( 256 * scale )) samples, apps may request down to $(( 64 * scale ))."
            ;;
    esac

    echo
    if [[ -f "$conf" ]]; then echo "Mode: safe"; else echo "Mode: low-latency"; fi

    echo
    echo "== PipeWire clock settings =="
    pw-metadata -n settings 0 | sed -n "s/.*key:'\(clock\.[^']*\)' value:'\([^']*\)'.*/  \1 = \2/p"

    echo
    echo "== Outputs (pactl): format the server is using =="
    if command -v pactl >/dev/null; then
        default_sink="$(pactl get-default-sink 2>/dev/null || true)"
        pactl list short sinks | while IFS=$'\t' read -r _ name _ spec state; do
            mark=" "
            [[ "$name" == "$default_sink" ]] && mark="*"
            echo "$mark $name  [$spec]  $state"
        done
        echo "  (* = default output)"
    else
        echo "  pactl is not installed."
    fi

    echo
    echo "== Hardware: rate each playing sound card is running at =="
    active=0
    for params in /proc/asound/card*/pcm*p/sub*/hw_params; do
        [[ -r "$params" ]] || continue
        rate="$(awk '/^rate:/ {print $2}' "$params")"
        [[ -n "$rate" ]] || continue
        card="${params#/proc/asound/}"
        card="${card%%/*}"
        format="$(awk '/^format:/ {print $2}' "$params")"
        echo "  $(cat "/proc/asound/$card/id"): $rate Hz, $format"
        active=1
    done
    if (( ! active )); then
        echo "  Nothing is playing. Play something and run: ujust koon-audio status"
    fi

    echo
    echo "== Graph snapshot (pw-top; QUANT and RATE are 0 when idle) =="
    # The first pass has no measurements yet, so print only the second.
    pw-top -b -n 2 | awk '/^S +ID/ {block = ""} {block = block $0 "\n"} END {printf "%s", block}'

# Create or repair the koon-dev container (Rust, C#, Node.js): fedora or arch
koon-dev distro="":
    #!/usr/bin/bash
    set -euo pipefail
    requested={{ quote(distro) }}
    name=koon-dev

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo." >&2
        exit 1
    fi
    # just starts recipes next to the justfile, a path the container lacks.
    cd "$HOME"
    case "$requested" in
        ""|fedora|arch) ;;
        *) echo "Usage: ujust koon-dev [fedora|arch]" >&2; exit 1 ;;
    esac

    if podman container exists "$name"; then
        distro="$(distrobox enter "$name" -- sh -c '. /etc/os-release; echo "$ID"' | tail -n 1 | tr -d '\r')"
        if [[ -n "$requested" && "$requested" != "$distro" ]]; then
            echo "'$name' already exists and runs '$distro', not '$requested'." >&2
            echo "To replace it (this deletes software installed inside it):" >&2
            echo "  distrobox rm --force $name && ujust koon-dev $requested" >&2
            exit 1
        fi
        echo "Using the existing '$name' container ($distro)."
    else
        distro="${requested:-fedora}"
        if [[ "$distro" == fedora ]]; then
            # Match the Fedora release of the host.
            release="$(. /etc/os-release && echo "$VERSION_ID")"
            image="registry.fedoraproject.org/fedora-toolbox:$release"
        else
            image="quay.io/toolbx/arch-toolbox:latest"
        fi
        distrobox create --yes --name "$name" --image "$image"
    fi

    echo "Installing the toolchains. The first run downloads a lot."
    case "$distro" in
        fedora)
            distrobox enter "$name" -- sudo dnf install -y \
                git gcc gcc-c++ make pkgconf-pkg-config openssl-devel \
                rust cargo clippy rustfmt rust-analyzer \
                dotnet-sdk-10.0 \
                nodejs nodejs-npm
            ;;
        arch)
            # Arch does not support partial upgrades, hence -Syu.
            distrobox enter "$name" -- sudo pacman -Syu --needed --noconfirm \
                git base-devel pkgconf openssl \
                rust rust-analyzer \
                dotnet-sdk \
                nodejs npm
            ;;
        *)
            echo "'$name' runs '$distro', which this command does not manage." >&2
            exit 1
            ;;
    esac

    echo
    distrobox enter "$name" -- sh -c 'rustc --version; cargo --version; echo "dotnet $(dotnet --version)"; echo "node $(node --version)"; echo "npm $(npm --version)"'
    echo
    echo "Ready. Enter it with: distrobox enter $name"
    echo "Note: the container shares your home folder with the host."

# Set up GameMode, MangoHud and (if installed) the Steam Flatpak
koon-gaming:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for a password when needed." >&2
        exit 1
    fi

    # These ship in the image. Layering them with rpm-ostree would stop
    # bootc from updating the system, so this command never does that.
    if ! rpm -q gamemode mangohud steam-devices; then
        echo "A package is missing from this image. Run: ujust koon-update, then reboot." >&2
        exit 1
    fi
    echo "Steam controller and VR udev rules: /usr/lib/udev/rules.d/60-steam-*.rules"

    # GameMode lets members of its group change CPU settings without a password.
    relogin=0
    user="$(id -un)"
    if ! id -nG "$user" | tr ' ' '\n' | grep -qx gamemode; then
        # sudo needs a terminal to ask for the password. Kōon Hub runs this
        # command without one; pkexec asks in a window there.
        if [[ -t 0 ]]; then elevate=sudo; else elevate=pkexec; fi
        echo "Adding $user to the 'gamemode' group (needs an administrator password)."
        # usermod only edits /etc/group. Atomic systems may keep the group
        # in /usr/lib/group, or not have it yet.
        if ! grep -q '^gamemode:' /etc/group; then
            if grep -q '^gamemode:' /usr/lib/group; then
                grep '^gamemode:' /usr/lib/group | "$elevate" tee -a /etc/group >/dev/null
            else
                "$elevate" systemd-sysusers /usr/lib/sysusers.d/gamemode.conf
            fi
        fi
        "$elevate" usermod -aG gamemode "$user"
        relogin=1
    fi

    hud_conf="${XDG_CONFIG_HOME:-$HOME/.config}/MangoHud/MangoHud.conf"
    if [[ -e "$hud_conf" ]]; then
        echo "Keeping your existing $hud_conf"
    else
        mkdir -p "$(dirname "$hud_conf")"
        printf '%s\n' \
            '# Shift_R+F12 shows or hides the overlay.' \
            'toggle_hud=Shift_R+F12' \
            'position=top-left' \
            'fps' \
            'frametime' \
            'frame_timing' \
            'cpu_stats' \
            'cpu_temp' \
            'gpu_stats' \
            'gpu_temp' \
            'vram' \
            'ram' \
            'gamemode' > "$hud_conf"
        echo "Wrote $hud_conf"
    fi

    steam=com.valvesoftware.Steam
    if flatpak info "$steam" >/dev/null 2>&1; then
        if flatpak info --system "$steam" >/dev/null 2>&1; then scope=--system; else scope=--user; fi
        # The MangoHud layer must match the branch of Steam's runtime.
        branch="$(flatpak info --show-runtime "$steam")"
        branch="${branch##*/}"
        flatpak install -y "$scope" flathub "runtime/org.freedesktop.Platform.VulkanLayer.MangoHud/x86_64/$branch"
        flatpak override --user --filesystem=xdg-config/MangoHud:ro "$steam"
        echo "MangoHud is set up for the Steam Flatpak."
    else
        echo
        echo "Steam is not installed as a Flatpak. To add it:"
        echo "  flatpak install flathub $steam"
        echo "then run 'ujust koon-gaming' again to add its MangoHud layer."
    fi

    echo
    echo "In Steam, set a game's launch options to:"
    echo "  gamemoderun mangohud %command%"
    echo "Check GameMode with: gamemoded -t"
    if (( relogin )); then
        echo "Log out and back in for the new group to take effect."
    fi

# One step to gaming: Steam, Heroic, ProtonUp-Qt and Vesktop (Flatpaks), NVIDIA Vulkan, GameMode, MangoHud, larger shader caches
setup-gaming:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    steam=com.valvesoftware.Steam

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for a password when needed." >&2
        exit 1
    fi

    # The system Flathub remote. default-flatpaks adds it only after boot and
    # with a network, and the Shell, GNOME and COSMIC Editions also add it at
    # boot from the image (koon-flathub-remote.service). Add it here if it is
    # still missing; flatpak asks for a password through polkit, which also
    # works from Kōon Hub, without a terminal.
    if ! grep -qx flathub < <(flatpak remotes --system --columns=name); then
        src=/usr/share/koon-os/flathub.flatpakrepo
        [[ -r "$src" ]] || src=https://dl.flathub.org/repo/flathub.flatpakrepo
        echo "== Adding the Flathub remote (system-wide) =="
        flatpak remote-add --if-not-exists --system flathub "$src"
    fi

    # Flatpak, never rpm-ostree: layered packages stop bootc updates.
    if ! flatpak info "$steam" >/dev/null 2>&1; then
        echo "== Installing Steam from Flathub (system-wide) =="
        flatpak install -y --system flathub "$steam"
    fi
    if flatpak info --system "$steam" >/dev/null 2>&1; then scope=--system; else scope=--user; fi

    # Heroic (Epic, GOG, Amazon), ProtonUp-Qt (Proton-GE and other Proton
    # builds) and Vesktop (Discord). Apps that are already installed are kept.
    missing=()
    for app in com.heroicgameslauncher.hgl net.davidotek.pupgui2 dev.vencord.Vesktop; do
        if ! flatpak info "$app" >/dev/null 2>&1; then
            missing+=("$app")
        fi
    done
    if (( ${#missing[@]} )); then
        echo "== Installing ${missing[*]} from Flathub (system-wide) =="
        flatpak install -y --system flathub "${missing[@]}"
    fi

    # Flatpak apps bring their own OpenGL/Vulkan libraries. On NVIDIA they need
    # the extension matching the host driver, 64- and 32-bit (Steam runs 32-bit
    # parts). flatpak update usually adds it; install it now so the first game
    # does not fall back to software rendering.
    if [[ -r /sys/module/nvidia/version ]]; then
        driver="$(tr -d '[:space:]' < /sys/module/nvidia/version)"
        if [[ "$driver" =~ ^[0-9]+(\.[0-9]+)+$ ]]; then
            ext="nvidia-${driver//./-}"
            echo "== NVIDIA $driver: Flatpak GL/Vulkan extension $ext =="
            if ! flatpak install -y "$scope" flathub \
                "org.freedesktop.Platform.GL.$ext" "org.freedesktop.Platform.GL32.$ext"; then
                echo "Flathub does not have $ext (yet). 'flatpak update' adds it once it does." >&2
            fi
        fi
    else
        echo "No NVIDIA driver is loaded; Steam uses Mesa (Intel/AMD) from its runtime."
    fi

    # Shader caches: games compile shaders once and reuse them. NVIDIA's cache
    # is 1 GB by default and is pruned when full, which brings the stutter
    # back; give it 10 GB and keep it. Mesa (Intel/AMD) gets the same size.
    echo "== Shader cache for Steam =="
    flatpak override --user \
        --env=__GL_SHADER_DISK_CACHE=1 \
        --env=__GL_SHADER_DISK_CACHE_SIZE=10737418240 \
        --env=__GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1 \
        --env=MESA_SHADER_CACHE_MAX_SIZE=10G \
        "$steam"
    echo "Steam's NVIDIA and Mesa shader caches may grow to 10 GB and are kept."
    echo "Undo with: flatpak override --user --reset $steam"
    echo

    # GameMode group, MangoHud config and Steam's MangoHud layer.
    /usr/bin/ujust koon-gaming

    # Proton's kernel needs ship in the image (/etc/sysctl.d/99-koon-tuning.conf).
    # Only check them here: writing sysctl files from a recipe would shadow the
    # image's and hide later updates.
    echo
    echo "== Performance settings =="
    maps="$(sysctl -n vm.max_map_count 2>/dev/null || echo 0)"
    if (( maps >= 1048576 )); then
        echo "vm.max_map_count = $maps (enough for Proton games)"
    else
        echo "vm.max_map_count = $maps is low for Proton games. The image sets it in"
        echo "/etc/sysctl.d/99-koon-tuning.conf; check that no file of yours overrides it."
    fi
    if command -v gamemoded >/dev/null 2>&1 && command -v mangohud >/dev/null 2>&1; then
        echo "GameMode and MangoHud: installed in the image"
    fi

    echo
    echo "In Steam > Settings > Downloads, keep Shader Pre-Caching on: Steam then"
    echo "downloads ready-made Vulkan shaders for your games."

# Check the GPU: driver (NVIDIA or Mesa), older NVIDIA cards, which GPU draws the desktop, and hardware video decoding
setup-gpu:
    #!/usr/bin/bash
    set -uo pipefail
    export LC_ALL=C.UTF-8

    # Read-only: changes nothing, so it needs no password and no terminal.
    echo "== Graphics devices =="
    gpus="$(lspci -nn 2>/dev/null | grep -E 'VGA|3D controller|Display controller' || true)"
    if [[ -n "$gpus" ]]; then echo "$gpus"; else echo "lspci found none (or is missing)."; fi
    echo

    # --- which GPU draws the desktop ---------------------------------------------
    # boot_vga marks the GPU the firmware started on; compositors render on it
    # unless told otherwise. Outputs show where the screens are plugged in.
    cards=()
    for dev in /sys/class/drm/card[0-9] /sys/class/drm/card[0-9][0-9]; do
        [[ -e "$dev/device" ]] && cards+=("$dev")
    done
    if (( ${#cards[@]} )); then
        echo "== Desktop GPU =="
        for dev in "${cards[@]}"; do
            name="${dev##*/}"
            driver="$(basename "$(readlink -f "$dev/device/driver" 2>/dev/null)" 2>/dev/null)"
            [[ -n "$driver" && "$driver" != . ]] || driver="no driver"
            pci="$(basename "$(readlink -f "$dev/device" 2>/dev/null)")"
            boot=""
            [[ "$(cat "$dev/device/boot_vga" 2>/dev/null)" == 1 ]] && boot=" [boot GPU]"
            outputs=""
            for conn in "$dev"-*; do
                [[ "$(cat "$conn/status" 2>/dev/null)" == connected ]] && outputs+=" ${conn##*/"$name"-}"
            done
            echo "$name ($pci, $driver)$boot${outputs:+ screens:$outputs}"
        done
        echo "Desktops render on the boot GPU unless set otherwise; screens can be on either."
        if [[ -n "${WLR_DRM_DEVICES:-}" ]]; then
            echo "This session renders on: $WLR_DRM_DEVICES (WLR_DRM_DEVICES, first one)"
        fi
        echo
    fi

    # --- hardware video decoding (VA-API) ----------------------------------------
    echo "== Video decoding (VA-API) =="
    if command -v vainfo >/dev/null 2>&1; then
        found=0
        for node in /dev/dri/renderD*; do
            [[ -e "$node" ]] || continue
            found=1
            out="$(vainfo --display drm --device "$node" 2>&1)"
            drv="$(sed -n 's/.*Driver version: //p' <<< "$out" | head -n1)"
            if [[ -z "$drv" ]]; then
                echo "$node: no VA-API driver loaded"
                continue
            fi
            codecs=()
            for codec in H264 HEVC VP9 AV1; do
                grep -Eq "VAProfile${codec}[A-Za-z0-9]*[[:space:]]*:[[:space:]]*VAEntrypointVLD" <<< "$out" && codecs+=("$codec")
            done
            echo "$node: $drv"
            echo "  decodes: ${codecs[*]:-none of H.264, H.265, VP9, AV1}"
        done
        (( found )) || echo "No render node in /dev/dri."
        echo "Firefox and Kōon Browser use it (/etc/firefox/pref/koon-vaapi.js, /etc/koon-browser/flags.conf)."
    else
        echo "vainfo is missing (libva-utils)."
    fi
    echo

    if ! grep -qi nvidia <<< "$gpus"; then
        echo "No NVIDIA GPU: the open Mesa drivers are used. Nothing to set up."
        exit 0
    fi

    # --- NVIDIA cards older than Turing -------------------------------------------
    # The image's driver is NVIDIA's open kernel module, which supports Turing
    # (GTX 16, RTX 20) and newer: device IDs from 10de:1e00 up. Older cards
    # (Fermi, Kepler, Maxwell, Pascal, Volta) get no NVIDIA driver, and the
    # image blocks nouveau, so they have no driver at all: no acceleration, a
    # slow desktop drawn by the CPU, and on laptops a GPU that never powers
    # down.
    legacy=()
    while IFS= read -r line; do
        id="$(grep -oE '\[10de:[0-9a-fA-F]{4}\]' <<< "$line" | head -n1)"
        [[ -n "$id" ]] || continue
        hex="${id:6:4}"
        (( 16#$hex < 16#1e00 )) && legacy+=("$line")
    done < <(grep -i nvidia <<< "$gpus")
    if (( ${#legacy[@]} )); then
        echo "== Older NVIDIA GPU =="
        printf '%s\n' "${legacy[@]}"
        echo "This card is older than Turing (GTX 16 / RTX 20): the NVIDIA driver in"
        echo "this image does not support it, and these kernel arguments block nouveau,"
        echo "the open driver that does:"
        blocked=0
        for karg in rd.driver.blacklist=nouveau modprobe.blacklist=nouveau; do
            if grep -qw -- "$karg" /proc/cmdline; then
                echo "  $karg (set)"
                blocked=1
            else
                echo "  $karg (not set)"
            fi
        done
        if [[ -d /sys/module/nouveau ]]; then
            echo "nouveau is loaded: the card has a driver."
        else
            (( blocked )) || echo "The driver package's modprobe.d file blocks it too."
            echo "To let nouveau drive the card (a responsive desktop and, on laptops, a"
            echo "GPU that can power down), run this and reboot:"
            echo "  ujust enable-nouveau"
            echo "It lifts the nouveau block (boot arguments and /etc/modprobe.d/nvidia.conf)"
            echo "and blocks the NVIDIA modules instead. Image updates keep working, and"
            echo "'ujust koon-kargs' leaves the choice alone. 'ujust disable-nouveau' undoes it."
            echo "koon-legacy-gpu.service does this by itself at boot when every NVIDIA card"
            echo "is older than Turing."
        fi
        echo
    fi

    echo "== NVIDIA driver =="
    if [[ -r /sys/module/nvidia/version ]]; then
        echo "Loaded: nvidia $(tr -d '[:space:]' < /sys/module/nvidia/version)"
    elif (( ${#legacy[@]} )) && (( ${#legacy[@]} == $(grep -ci nvidia <<< "$gpus") )); then
        echo "Not loaded: expected, since no NVIDIA card here is supported (see above)."
    else
        echo "The nvidia module is not loaded."
        if command -v mokutil >/dev/null 2>&1 && grep -qi enabled <<< "$(mokutil --sb-state 2>/dev/null)"; then
            echo "Secure Boot is on: enrol the key once with 'ujust enroll-secure-boot-key'"
            echo "(password: koonos), then reboot."
        else
            echo "Check: journalctl -b -k | grep -i nvidia"
        fi
    fi
    if modinfo -F signer nvidia >/dev/null 2>&1; then
        echo "Module signer: $(modinfo -F signer nvidia 2>/dev/null)"
    fi
    for opt in nvidia-drm.modeset nvidia-drm.fbdev; do
        if [[ -r "/sys/module/nvidia_drm/parameters/${opt#nvidia-drm.}" ]]; then
            echo "$opt = $(cat "/sys/module/nvidia_drm/parameters/${opt#nvidia-drm.}")"
        fi
    done
    if command -v nvidia-smi >/dev/null 2>&1; then
        nvidia-smi --query-gpu=name,driver_version,temperature.gpu --format=csv,noheader 2>/dev/null || true
    fi
    # NVDEC through VA-API (nvidia-vaapi-driver, in the image). The variables
    # come from /usr/lib/systemd/user-environment-generators/60-koon-nvidia-vaapi
    # and /etc/profile.d/koon-nvidia-vaapi.sh, only while the driver is loaded.
    if [[ -d /sys/module/nvidia_drm ]]; then
        echo "Video decoding (NVDEC): nvidia-vaapi-driver, NVD_BACKEND=${NVD_BACKEND:-not set in this shell}," \
            "MOZ_DISABLE_RDD_SANDBOX=${MOZ_DISABLE_RDD_SANDBOX:-not set in this shell}"
        [[ -n "${NVD_BACKEND:-}" ]] || echo "  (log out and in again after the first boot with the driver loaded)"
    fi
    echo

    # Hybrid laptops (an integrated GPU plus an NVIDIA one).
    echo "== Hybrid graphics =="
    if (( $(grep -cE 'VGA|3D controller|Display controller' <<< "$gpus") > 1 )); then
        echo "Several GPUs found: this looks like a hybrid laptop. The desktop runs on the"
        echo "boot GPU (see Desktop GPU above); programs run there too unless sent to the"
        echo "NVIDIA GPU."
        found=0
        for tool in supergfxctl envycontrol; do
            if command -v "$tool" >/dev/null 2>&1; then
                found=1
                echo "$tool is installed."
                case "$tool" in
                    supergfxctl) supergfxctl -g 2>/dev/null | sed 's/^/  mode: /' || true ;;
                    envycontrol) envycontrol --query 2>/dev/null | sed 's/^/  mode: /' || true ;;
                esac
            fi
        done
        if (( ! found )); then
            echo "Neither supergfxctl nor envycontrol is installed in this image."
            echo "Layering them with rpm-ostree would stop bootc updates, so this command"
            echo "does not do it. To run one program on the NVIDIA GPU, use PRIME offload:"
            echo "  __NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia __VK_LAYER_NV_optimus=NVIDIA_only <program>"
            echo "(Steam: put that before %command% in the launch options.)"
        fi
    else
        echo "One GPU: no switching needed."
    fi

# Media player with its own codecs: VLC (Flatpak) plays almost any audio and video file
setup-codecs:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    app=org.videolan.VLC

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for a password when needed." >&2
        exit 1
    fi

    # The system Flathub remote. default-flatpaks adds it only after boot and
    # with a network, and the Shell, GNOME and COSMIC Editions also add it at
    # boot from the image (koon-flathub-remote.service). Add it here if it is
    # still missing; flatpak asks for a password through polkit, which also
    # works from Kōon Hub, without a terminal.
    if ! grep -qx flathub < <(flatpak remotes --system --columns=name); then
        src=/usr/share/koon-os/flathub.flatpakrepo
        [[ -r "$src" ]] || src=https://dl.flathub.org/repo/flathub.flatpakrepo
        echo "== Adding the Flathub remote (system-wide) =="
        flatpak remote-add --if-not-exists --system flathub "$src"
    fi

    # Flatpak, never rpm-ostree: layered packages stop bootc updates. VLC
    # carries its own codecs, so it needs nothing from the system.
    if flatpak info "$app" >/dev/null 2>&1; then
        echo "VLC is already installed."
    else
        echo "== Installing VLC from Flathub (system-wide) =="
        flatpak install -y --system flathub "$app"
    fi
    echo "Open media files with VLC, or right-click > Open With > VLC."

# Nocturne (Deezer desktop client): the latest release, installed into ~/.local without a password
install-nocturne:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    api=https://api.github.com/repos/egehansimarikk/Nocturne/releases/latest
    asset=nocturne-linux-x86_64.tar.gz
    bundle=nocturne-linux-x86_64
    # Kōon Hub's Nocturne card runs this recipe without a terminal and shows
    # its output; it detects the program at this path.
    target="$HOME/.local/bin/nocturne-deezer"
    work=/tmp/nocturne-install

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo. Nocturne installs into your home folder." >&2
        exit 1
    fi

    echo "== Looking up the latest Nocturne release =="
    release="$(curl -fsSL --retry 3 -H 'Accept: application/vnd.github+json' "$api")"
    # Tag, download URL and SHA-256 digest of the archive, one per line.
    mapfile -t info < <(python3 -I -c 'import json, sys
    d = json.load(sys.stdin)
    a = [x for x in d.get("assets", []) if x.get("name") == sys.argv[1]]
    if a:
        print(d.get("tag_name", ""), a[0].get("browser_download_url", ""), a[0].get("digest") or "", sep="\n")' "$asset" <<< "$release")
    tag="${info[0]:-}" url="${info[1]:-}" digest="${info[2]:-}"
    if [[ -z "$url" ]]; then
        echo "The latest Nocturne release has no $asset. Try again later." >&2
        exit 1
    fi
    if [[ "$url" != https://github.com/egehansimarikk/Nocturne/releases/download/* ]]; then
        echo "Unexpected download address: $url" >&2
        exit 1
    fi
    # GitHub records each asset's SHA-256 when it is uploaded. It catches a
    # broken or cut-off download; it cannot vouch for the release itself.
    if [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
        echo "GitHub gives no SHA-256 for $asset in $tag, so it cannot be checked." >&2
        exit 1
    fi

    rm -rf "$work"
    mkdir -m 700 "$work"
    trap 'rm -rf "$work"' EXIT

    echo "== Downloading Nocturne $tag =="
    curl -fL --retry 3 --progress-bar -o "$work/$asset" "$url"
    echo "${digest#sha256:}  $work/$asset" | sha256sum -c --quiet -
    echo "Checksum OK."

    # Only directories, regular files and links within the bundle (the
    # release has nocturne-deezer as a hard link to nocturne), all under
    # $bundle/; no absolute paths or "..". LC_ALL=C.UTF-8 above keeps tar's
    # "link to" wording in English.
    while read -r type path link; do
        case "$type" in
            d | -) ;;
            h)
                case "$link" in "$bundle"/*) ;; *) echo "Hard link out of the bundle: $path -> $link" >&2; exit 1 ;; esac
                if [[ "/$link/" == */../* ]]; then echo "Hard link with '..': $path -> $link" >&2; exit 1; fi
                ;;
            l)
                if [[ ! "$link" =~ ^[A-Za-z0-9._-]+$ || "$link" == .. ]]; then
                    echo "Link out of its folder: $path -> $link" >&2
                    exit 1
                fi
                ;;
            *) echo "Unexpected entry in the archive: $path" >&2; exit 1 ;;
        esac
        case "$path" in "$bundle/" | "$bundle"/*) ;; *) echo "Entry outside $bundle/: $path" >&2; exit 1 ;; esac
        if [[ "/$path/" == */../* ]]; then echo "Entry with '..': $path" >&2; exit 1; fi
    done < <(tar -tvzf "$work/$asset" | awk '{
        t = substr($1, 1, 1)
        if (t == "h") print t, $(NF - 3), $NF
        else if (t == "l") print t, $(NF - 2), $NF
        else print t, $NF
    }')

    tar -xzf "$work/$asset" -C "$work" --no-same-owner
    if [[ ! -x "$work/$bundle/install.sh" ]]; then
        echo "The archive has no install.sh." >&2
        exit 1
    fi

    echo "== Installing into ~/.local =="
    "$work/$bundle/install.sh"
    if [[ ! -x "$target" ]]; then
        echo "install.sh finished, but $target is missing." >&2
        exit 1
    fi
    echo
    echo "Nocturne $tag is installed: $target"
    echo "Open it from the app menu. Later updates install from within Nocturne."

# Hi-Res USB DAC profile: 48 kHz, switching up to 192 kHz. setup-audio [on|off|status]
setup-audio action="on":
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    action={{ quote(action) }}
    conf_dir="${XDG_CONFIG_HOME:-$HOME/.config}/pipewire/pipewire.conf.d"
    conf="$conf_dir/99-koon-hifi.conf"

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo." >&2
        exit 1
    fi

    restart_audio() {
        echo "Restarting PipeWire (sound stops for a moment)."
        systemctl --user restart pipewire pipewire-pulse wireplumber
        sleep 2
    }

    # "koon-audio safe" under an older 192 kHz profile saved 2048 samples,
    # which would be four times too long at 48 kHz.
    rescale_safe_buffer() {
        local quantum="$conf_dir/99-koon-quantum.conf"
        if [[ -f "$quantum" ]]; then sed -i 's/= 2048$/= 512/' "$quantum"; fi
    }

    case "$action" in
        on)
            mkdir -p "$conf_dir"
            rescale_safe_buffer
            printf '%s\n' \
                '# Kōon OS Hi-Res profile, written by "ujust setup-audio".' \
                '# "ujust setup-audio off" removes it.' \
                '#' \
                '# The graph runs at 48 kHz when nothing asks for another rate, and' \
                '# switches to the rate of what plays (44.1 to 192 kHz) when the DAC' \
                '# supports it, so music is not resampled. PipeWire opens the DAC with' \
                '# its best sample format, 24 or 32 bits on Hi-Res USB DACs.' \
                'context.properties = {' \
                '    default.clock.rate          = 48000' \
                '    default.clock.allowed-rates = [ 44100 48000 88200 96000 176400 192000 ]' \
                '}' \
                'stream.properties = {' \
                '    # Best resampler quality, for streams that must be converted.' \
                '    resample.quality = 10' \
                '}' > "$conf"
            echo "Wrote $conf"
            restart_audio
            echo "Hi-Res profile ON."
            ;;
        off)
            if [[ -f "$conf" ]]; then
                rescale_safe_buffer
                rm -f "$conf"
                echo "Removed $conf"
                restart_audio
            fi
            echo "Hi-Res profile OFF: back to the Kōon OS defaults (48 kHz, rate switching up to 192 kHz)."
            ;;
        status) ;;
        *) echo "Usage: ujust setup-audio [on|off|status]" >&2; exit 1 ;;
    esac

    if grep -qsE 'default\.clock\.rate *= *192000' "$conf"; then
        echo "Profile: old Hi-Res (192 kHz). Run 'ujust setup-audio' to change it to 48 kHz."
    elif [[ -f "$conf" ]]; then
        echo "Profile: Hi-Res (48 kHz, up to 192 kHz)"
    else
        echo "Profile: default (48 kHz)"
    fi
    echo "Play something, then check the rate and bit depth your DAC runs at with:"
    echo "  ujust koon-audio status"

# Create or repair the koon-dev container (Rust, C#/.NET, Node.js): setup-dev [fedora|arch]
setup-dev distro="":
    @/usr/bin/ujust koon-dev {{ quote(distro) }}

# Update the system image and all Flatpaks (the image applies at the next reboot)
koon-update:
    #!/usr/bin/bash
    set -uo pipefail
    failed=()

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for a password when needed." >&2
        exit 1
    fi
    # sudo needs a terminal to ask for the password; pkexec asks in a window.
    if [[ -t 0 ]]; then elevate=sudo; else elevate=pkexec; fi

    # Stages the new image only: nothing changes until you reboot.
    echo "== System image =="
    # With sudo, "bootc" gives this warning itself.
    [[ "$elevate" == sudo ]] || /usr/libexec/koon/secureboot-key warn
    if ! "$elevate" bootc upgrade; then
        failed+=("system image")
        echo "If you added packages with rpm-ostree, bootc does not update this system." >&2
        echo "Use 'rpm-ostree upgrade', or 'rpm-ostree reset' to remove them." >&2
    fi

    echo
    echo "== Flatpaks =="
    flatpak update -y || failed+=("Flatpaks")

    echo
    # Checks the pending deployment against the running image's argument list.
    if missing="$(/usr/libexec/koon/missing-kargs)" && [[ -n "$missing" ]]; then
        echo "This system is missing kernel arguments. Run: ujust koon-kargs"
    fi

    if (( ${#failed[@]} )); then
        printf 'Update failed for: %s\n' "${failed[@]}" >&2
        exit 1
    fi
    echo "Done. A new system image takes effect after you reboot."

# Go back to the previous system image at the next reboot: koon-rollback [yes]
koon-rollback confirm="":
    #!/usr/bin/bash
    set -euo pipefail
    confirm={{ quote(confirm) }}

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for a password when needed." >&2
        exit 1
    fi
    if [[ -n "$confirm" && "$confirm" != yes ]]; then
        echo "Usage: ujust koon-rollback [yes]" >&2
        exit 1
    fi
    # sudo needs a terminal to ask for the password; pkexec asks in a window.
    if [[ -t 0 ]]; then elevate=sudo; else elevate=pkexec; fi

    "$elevate" bootc status --format=humanreadable

    echo
    echo "Rolling back makes the 'Rollback' image above the one that starts at the next reboot."
    echo "  - An update that is downloaded but not applied yet is discarded."
    echo "  - /etc returns to how it was in that image; later changes there are not carried over."
    echo "  - Your home folder is not changed."
    echo "  - If a rollback is already queued, this cancels it."
    if [[ "$confirm" != yes ]]; then
        if [[ ! -t 0 ]]; then
            echo "No terminal to confirm in. Nothing was changed. To go ahead: ujust koon-rollback yes" >&2
            exit 1
        fi
        answer=""
        read -r -p "Type 'yes' to roll back: " answer || true
        if [[ "$answer" != yes ]]; then
            echo "Nothing was changed."
            exit 0
        fi
    fi

    # The update timer could stage a new image before you reboot, which would
    # discard the rollback, so stop it until then. One elevated shell, so the
    # password is asked once.
    "$elevate" bash -c '
        systemctl stop bootc-fetch-apply-updates.timer bootc-fetch-apply-updates.service
        if ! bootc rollback; then
            systemctl start bootc-fetch-apply-updates.timer
            exit 1
        fi
    '

    echo
    echo "Done. Reboot to start the previous image: systemctl reboot"
    echo "About an hour after that boot, automatic updates fetch the newest image again,"
    echo "and the reboot after that applies it. To stay on the previous image, run this"
    echo "after rebooting:"
    echo "  sudo systemctl disable --now bootc-fetch-apply-updates.timer"
    echo "Turn automatic updates back on with:"
    echo "  sudo systemctl enable --now bootc-fetch-apply-updates.timer"

# Add any kernel arguments from the image that are not applied yet
koon-kargs:
    #!/usr/bin/bash
    set -euo pipefail
    missing="$(/usr/libexec/koon/missing-kargs)"
    if [[ -z "$missing" ]]; then
        echo "All of the image's kernel arguments are already set."
        exit 0
    fi
    args=()
    while IFS= read -r karg; do
        args+=("--append-if-missing=$karg")
    done <<< "$missing"
    echo "Adding:"
    echo "$missing" | sed 's/^/  /'
    # rpm-ostree kargs is not package layering, so bootc updates keep working.
    rpm-ostree kargs "${args[@]}"
    echo "Reboot to use them."

# Open Kōon Welcome: system overview, quick setup and checks
koon-welcome:
    @/usr/bin/koon-welcome

# Let nouveau drive an NVIDIA card older than Turing (blocks the NVIDIA modules)
enable-nouveau:
    #!/usr/bin/bash
    set -euo pipefail
    # sudo needs a terminal to ask for the password; pkexec asks in a window.
    if [[ -t 0 ]]; then elevate=sudo; else elevate=pkexec; fi
    /usr/libexec/koon/legacy-gpu-check status
    "$elevate" /usr/libexec/koon/legacy-gpu-check enable
    echo "Reboot to use nouveau. 'ujust disable-nouveau' undoes this."

# Go back to the image's NVIDIA driver and block nouveau again
disable-nouveau:
    #!/usr/bin/bash
    set -euo pipefail
    if [[ -t 0 ]]; then elevate=sudo; else elevate=pkexec; fi
    "$elevate" /usr/libexec/koon/legacy-gpu-check disable
    echo "Reboot to use the NVIDIA driver."

# Queue the Secure Boot keys for enrolment, with the password "koonos"
koon-secureboot:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    # blue-build.der signs this image's kernel and NVIDIA modules; koon-os.der
    # will sign the Kōon kernel in a coming update. Both are needed for now.
    certs=(/etc/pki/akmods/certs/koon-os.der /etc/pki/akmods/certs/blue-build.der)
    # Typed once in the firmware's "Enroll MOK" screen. It is not a secret, and
    # it is the same password the ISO installer uses.
    password=koonos

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for a password when needed." >&2
        exit 1
    fi
    for cert in "${certs[@]}"; do
        if [[ ! -r "$cert" ]]; then
            echo "The key $cert is missing from this system." >&2
            exit 1
        fi
    done
    state="$(mokutil --sb-state 2>&1 || true)"
    echo "$state"
    if grep -qi 'disabled' <<< "$state"; then
        echo "Secure Boot is off, so no key is needed."
        exit 0
    fi
    missing=()
    for cert in "${certs[@]}"; do
        # mokutil exits with an error when the key is enrolled.
        result="$(mokutil --test-key "$cert" 2>&1 || true)"
        grep -qi 'already enrolled' <<< "$result" || missing+=("$cert")
    done
    if (( ${#missing[@]} == 0 )); then
        # Kōon Hub recognises this sentence and "The key is queued" below.
        echo "The Kōon OS key is already enrolled."
        exit 0
    fi

    hash_file="$(mktemp)"
    trap 'rm -f "$hash_file"' EXIT
    mokutil --generate-hash="$password" > "$hash_file"
    # sudo needs a terminal to ask for the password; pkexec asks in a window.
    if [[ -t 0 ]]; then elevate=sudo; else elevate=pkexec; fi
    "$elevate" mokutil --import "${missing[@]}" --hash-file "$hash_file"

    echo
    echo "The key is queued. Reboot, then at the blue screen choose:"
    echo "  Enroll MOK > Continue > Yes, and enter the password: $password"

# Hi-Res EQ: turn on Kōon DSP's engine at login and open it
koon-audio-eq:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    unit=koondsp-daemon.service

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo." >&2
        exit 1
    fi
    if ! command -v koondsp-ui >/dev/null; then
        echo "Kōon DSP is not in this image. Update with: ujust koon-update" >&2
        exit 1
    fi

    # The engine processes all sound through a PipeWire filter, whether the
    # window is open or not; if it stops, sound goes straight to the output.
    # Enabling it is per account and survives image updates.
    systemctl --user enable --now "$unit"
    echo "Kōon DSP's engine is on, and starts at every login."

    # Kōon Hub runs this without a terminal, so the window is started apart
    # from this shell and never waited for.
    if [[ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]]; then
        systemd-run --user --collect --quiet -- koondsp-ui >/dev/null 2>&1 ||
            setsid -f koondsp-ui >/dev/null 2>&1 < /dev/null || true
    fi

    echo
    echo "Next steps:"
    echo "  1. In Kōon DSP, pick a factory preset or start from a flat curve."
    echo "  2. For your in-ear monitors: Parametric > AutoEQ, load a measurement"
    echo "     (squig.link or the AutoEq project), choose a target and Generate"
    echo "     equalizer. Save it as a profile and use it for this output."
    echo "  3. Check the rate and buffer with: ujust koon-audio status"
    echo "     (up to 192 kHz; use 'ujust koon-audio safe' if you hear crackles)."
    echo "To turn the engine off: systemctl --user disable --now $unit"
