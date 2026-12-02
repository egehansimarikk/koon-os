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
                '    default.clock.quantum     = 512' \
                '    default.clock.min-quantum = 512' \
                '}' > "$conf"
            set_live 512 512
            echo "Switched to SAFE mode: 512 samples, and apps cannot request less."
            ;;
        low)
            rm -f "$conf"
            set_live 256 64
            echo "Switched to LOW-LATENCY mode: 256 samples, apps may request down to 64."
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
        echo "Run this as your normal user. It asks for sudo when needed." >&2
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
        echo "Adding $user to the 'gamemode' group (needs sudo)."
        # usermod only edits /etc/group. Atomic systems may keep the group
        # in /usr/lib/group, or not have it yet.
        if ! grep -q '^gamemode:' /etc/group; then
            if grep -q '^gamemode:' /usr/lib/group; then
                grep '^gamemode:' /usr/lib/group | sudo tee -a /etc/group >/dev/null
            else
                sudo systemd-sysusers /usr/lib/sysusers.d/gamemode.conf
            fi
        fi
        sudo usermod -aG gamemode "$user"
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

# Update the system image and all Flatpaks
koon-update:
    #!/usr/bin/bash
    set -uo pipefail
    failed=()

    echo "== System image =="
    rpm-ostree upgrade || failed+=("system image")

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

# Open the Kōon OS welcome window
koon-welcome:
    @/usr/bin/koon-welcome

# Apply the Kōon desktop, panel and wallpaper to your account: koon-defaults [yes]
koon-defaults confirm="":
    #!/usr/bin/bash
    set -euo pipefail
    confirm={{ quote(confirm) }}

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo." >&2
        exit 1
    fi
    if [[ -n "$confirm" && "$confirm" != yes ]]; then
        echo "Usage: ujust koon-defaults [yes]" >&2
        exit 1
    fi
    # Resetting the layout needs the running Plasma desktop.
    if ! busctl --user status org.kde.plasmashell >/dev/null 2>&1; then
        echo "Run this from a terminal inside your Plasma desktop." >&2
        exit 1
    fi
    if [[ "$confirm" != yes ]]; then
        echo "This applies the Kōon theme, icons and wallpaper, and REPLACES your"
        echo "panels and desktop widgets with the Kōon layout."
        answer=""
        read -r -p "Continue? [y/N] " answer || true
        if [[ ! "$answer" =~ ^[Yy]$ ]]; then
            echo "Nothing was changed."
            exit 0
        fi
    fi

    # New accounts get these from /etc/skel. Existing accounts do not.
    source_dir=/etc/skel/.config
    target_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
    stamp="$(date +%Y%m%d-%H%M%S)"
    backup_dir="$target_dir/koon-backup-$stamp"
    mkdir -p "$backup_dir" "$target_dir/fastfetch" "$target_dir/autostart"

    for file in kdeglobals kcminputrc kwinrc konsolerc fastfetch/config.jsonc \
        plasma-org.kde.plasma.desktop-appletsrc plasmashellrc; do
        if [[ -e "$target_dir/$file" ]]; then
            mkdir -p "$(dirname "$backup_dir/$file")"
            cp -a "$target_dir/$file" "$backup_dir/$file"
        fi
    done

    # Applies the theme and runs its layout script (panel and wallpaper).
    # Do this first, then set the individual keys.
    plasma-apply-lookandfeel --apply org.koonos.desktop --resetLayout

    # Merge key by key, so your other KDE settings stay as they are.
    for file in kdeglobals kcminputrc kwinrc konsolerc; do
        group=""
        while IFS= read -r line || [[ -n "$line" ]]; do
            if [[ "$line" =~ ^\[(.+)\]$ ]]; then
                group="${BASH_REMATCH[1]}"
            elif [[ -n "$group" && "$line" =~ ^([^#=]+)=(.*)$ ]]; then
                kwriteconfig6 --file "$target_dir/$file" --group "$group" \
                    --key "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}"
            fi
        done < "$source_dir/$file"
    done

    cp "$source_dir/fastfetch/config.jsonc" "$target_dir/fastfetch/config.jsonc"

    # Show the welcome window at the next login, unless "Show on startup" was
    # turned off. Without that setting, the old "Finish" marker decides.
    welcome_conf="$target_dir/koon-os/welcome.conf"
    show_welcome=1
    if [[ -e "$welcome_conf" ]]; then
        if grep -qixE 'ShowOnStartup *= *(false|no|off|0)' "$welcome_conf"; then
            show_welcome=0
        fi
    elif [[ -e "${XDG_STATE_HOME:-$HOME/.local/state}/koon/welcome-done" ]]; then
        show_welcome=0
    fi
    if (( show_welcome )); then
        cp "$source_dir/autostart/koon-welcome.desktop" "$target_dir/autostart/"
    fi

    echo "Applied. Your previous files are in $backup_dir"
    echo "Log out and back in to finish."

# Optional "Deepin Style" desktop: floating dock, blur, Magic Lamp. Backs up your KDE settings first
layout-deepin:
    @/usr/libexec/koon/layout deepin

# Return to the Kōon OS desktop from the backup made by layout-deepin (or the Kōon defaults)
layout-default:
    @/usr/libexec/koon/layout default

# Queue the Secure Boot key for enrolment, with the password "koonos"
koon-secureboot:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    cert=/etc/pki/akmods/certs/akmods-blue-build.der
    # Typed once in the firmware's "Enroll MOK" screen. It is not a secret, and
    # it is the same password the ISO installer uses.
    password=koonos

    if (( EUID == 0 )); then
        echo "Run this as your normal user. It asks for sudo when needed." >&2
        exit 1
    fi
    if [[ ! -r "$cert" ]]; then
        echo "The key $cert is missing from this system." >&2
        exit 1
    fi
    state="$(mokutil --sb-state 2>&1 || true)"
    echo "$state"
    if grep -qi 'disabled' <<< "$state"; then
        echo "Secure Boot is off, so no key is needed."
        exit 0
    fi
    if mokutil --test-key "$cert" 2>&1 | grep -qi 'already enrolled'; then
        echo "The Kōon OS key is already enrolled."
        exit 0
    fi

    hash_file="$(mktemp)"
    trap 'rm -f "$hash_file"' EXIT
    mokutil --generate-hash="$password" > "$hash_file"
    sudo mokutil --import "$cert" --hash-file "$hash_file"

    echo
    echo "The key is queued. Reboot, then at the blue screen choose:"
    echo "  Enroll MOK > Continue > Yes, and enter the password: $password"

# Hi-Res EQ: EasyEffects with a flat 10-band starting preset for in-ear monitors
koon-audio-eq:
    #!/usr/bin/bash
    set -euo pipefail
    export LC_ALL=C.UTF-8
    app=com.github.wwmm.easyeffects
    name="Koon IEM Flat"

    if (( EUID == 0 )); then
        echo "Run this as your normal user, without sudo." >&2
        exit 1
    fi

    if ! flatpak info "$app" >/dev/null 2>&1; then
        echo "Installing EasyEffects from Flathub."
        flatpak install -y flathub "$app"
    fi

    # The Flatpak keeps its presets here. An existing preset is never replaced.
    dir="$HOME/.var/app/$app/data/easyeffects/output"
    preset="$dir/$name.json"
    mkdir -p "$dir"
    if [[ -e "$preset" ]]; then
        echo "Keeping your existing preset: $preset"
    else
        python3 - "$preset" <<'PY'
    import json
    import sys

    frequencies = (31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000)

    def channel():
        return {
            f"band{number}": {
                "frequency": float(frequency),
                "gain": 0.0,
                "mute": False,
                "q": 1.0,
                "slope": "x1",
                "solo": False,
                "type": "Bell",
                "width": 4.0,
            }
            for number, frequency in enumerate(frequencies)
        }

    preset = {
        "output": {
            "blocklist": [],
            "equalizer#0": {
                "balance": 0.0,
                "bypass": False,
                "input-gain": 0.0,
                "left": channel(),
                "mode": "IIR",
                "num-bands": len(frequencies),
                "output-gain": 0.0,
                "pitch-left": 0.0,
                "pitch-right": 0.0,
                "right": channel(),
                "split-channels": False,
            },
            "plugins_order": ["equalizer#0"],
        }
    }
    with open(sys.argv[1], "w", encoding="utf-8") as handle:
        json.dump(preset, handle, indent=2)
        handle.write("\n")
    PY
        echo "Wrote the preset: $preset"
    fi

    echo
    echo "Next steps:"
    echo "  1. Open EasyEffects > Output > Presets and load \"$name\"."
    echo "  2. For your in-ear monitors, import a correction from AutoEQ"
    echo "     (autoeq.app): Equalizer > Import APO preset. Lower the preamp"
    echo "     if the sound clips."
    echo "  3. Check the rate and buffer with: ujust koon-audio status"
    echo "     (up to 192 kHz; use 'ujust koon-audio safe' if you hear crackles)."
