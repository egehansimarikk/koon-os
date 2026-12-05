# Kōon OS KDE Edition commands. Run `ujust` to list them.
#
# Every edition ships a file at this path; the justfile imports it. The other
# editions' copies have the same recipe names as private stubs (the Shell
# Edition's koon-welcome opens its own window), so these names never fail
# there. Commands for every edition are in 60-koon.just.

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
    mkdir -p "$backup_dir" "$target_dir/autostart"

    for file in kdeglobals kcminputrc kwinrc konsolerc breezerc fastfetch/config.jsonc \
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
    # kglobalshortcutsrc is left out: kglobalaccel keeps shortcuts in memory
    # and would write over it. Existing accounts add Meta+Space in System
    # Settings > Keyboard > Shortcuts > KRunner.
    for file in kdeglobals kcminputrc kwinrc konsolerc breezerc; do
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

    # fastfetch reads /etc/xdg/fastfetch/config.jsonc, which image updates keep
    # current. A copy of your own (backed up above) would hide it.
    rm -f "$target_dir/fastfetch/config.jsonc"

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

# Optional "Deepin Style" desktop (global theme Kōon OS Deepin): floating dock, blur, Magic Lamp. Backs up your KDE settings first
layout-deepin:
    @/usr/libexec/koon/layout deepin

# Return to the Kōon OS desktop from the backup made by layout-deepin (or the Kōon defaults)
layout-default:
    @/usr/libexec/koon/layout default
