# Kōon OS

**English** · [Türkçe](README.tr.md)

![Kōon OS wallpaper](files/system/usr/share/wallpapers/KoonOS/contents/screenshot.png)

An immutable, daily-driver Linux desktop for developers, gamers and Hi-Res audio listeners. Built with [BlueBuild](https://blue-build.org) on Fedora Atomic.

Kōon OS comes in four editions, each with its own image and installer ISO. They share the base system, the Kōon kernel, NVIDIA drivers, audio tuning, boot theme and most `ujust` commands; only the desktop differs.

| Edition | Desktop | Image | Base |
|---|---|---|---|
| **KDE Edition** | KDE Plasma 6 (Wayland) | `ghcr.io/egehansimarikk/koon-os-kde:latest` | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open` |
| **Shell Edition** | The Kōon Desktop: [koon-shell](apps/koon-shell) on Wayfire, with all [Kōon apps](#kōon-apps). No KDE or GNOME. | `ghcr.io/egehansimarikk/koon-os-shell:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |
| **GNOME Edition** | GNOME (Wayland), as in Fedora Silverblue | `ghcr.io/egehansimarikk/koon-os-gnome:latest` | `ghcr.io/blue-build/base-images/fedora-silverblue-nvidia-open` |
| **COSMIC Edition** | COSMIC (Wayland), System76's desktop written in Rust, from Fedora's packages | `ghcr.io/egehansimarikk/koon-os-cosmic:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |

Every edition also has [Kōon Hub](#kōon-hub-maintenance-and-error-alerts) (visual `bootc` maintenance and error alerts), Kōon Store and the [Prism](#prism) browser.

## Features

- **Immutable and atomic:** image-based updates with rollback.
- **No terminal needed for maintenance:** [Kōon Hub](#kōon-hub-maintenance-and-error-alerts), in all four editions, updates and rolls back the system with `bootc`, and a window alerts you when something breaks.
- **Kōon kernel:** Fedora's kernel with the BORE scheduler, a 1000 Hz tick, full preemption, NTSYNC and `sched_ext`, signed with Kōon OS's own Secure Boot key. See [Kernel](#kernel).
- **NVIDIA:** open kernel modules built for the image's kernel, for GTX 16 series, RTX 20 series and newer, including RTX 50. Older cards run on the open `nouveau` driver instead, switched to automatically at the first boot. Includes CUDA, VA-API and the 32-bit libraries. `nouveau` is blocked and Wayland modesetting is on. See [NVIDIA](#nvidia).
- **Hi-Res audio:** PipeWire runs at 48 kHz by default (24-bit or better where the DAC supports it) and switches from 44.1 to 192 kHz to match what plays, with a switchable 256 or 512 sample buffer. [Kōon DSP](apps/koon-dsp), a system-wide parametric equalizer with headphone correction, is part of the image.
- **Gaming:** GameMode, MangoHud and Steam controller/VR rules are built in. `ujust setup-gaming` adds Steam, Heroic, ProtonUp-Qt and Vesktop and sets it all up in one step.
- **Peripherals:** non-root WebHID access for selected mouse and keyboard vendors, including QMK/VIA/Vial, ATK, FGG and Wooting.
- **Web:** [Prism](#prism), a Chromium-based browser with WebHID for keyboard and mouse configurators, is the default in every edition. It has no Google Safe Browsing. It downloads Widevine for protected video by itself; H.264 and AAC are an optional download.
- **Development:** Distrobox, Podman, Git, ripgrep, fd, btop, fastfetch and Zsh, plus a one-command Rust, C# and Node.js container.
- **System info:** `fastfetch` shows the Kōon OS logo with the system, desktop and hardware details in every edition. An account that already has `~/.config/fastfetch/config.jsonc` keeps that layout until the file is removed (KDE Edition: `ujust koon-defaults` backs it up and removes it).
- **KDE Edition desktop:** Breeze with the Kōon Dark colours (the koon-shell palette: night `#0b0e17` surfaces and a sky blue `#38bdf8` accent) and Papirus-Dark icons, a floating panel, flat title bars, blur behind translucent panels and menus, a translucent Kōon Konsole profile, double-click to open, short window animations, and NumLock on. Full-screen games may tear for lower input lag. Shortcuts: **Meta+Space** KRunner (search and calculator), **Meta+E** Dolphin, **Ctrl+Alt+T** Konsole. KDE Connect works without firewall changes: Fedora's default zone already opens its ports.
- **Shell Edition desktop:** the Kōon Desktop, a panel (with a system tray), dock and launcher written in Rust, on the Wayfire compositor, with a locked-down graphical login screen, the [Kōon apps](#kōon-apps) and light everyday apps. See [Shell Edition](#shell-edition).
- **GNOME and COSMIC Edition desktops:** GNOME as Fedora Silverblue ships it, and COSMIC from Fedora's packages with its own login screen. Both keep their own look. See [GNOME and COSMIC Editions](#gnome-and-cosmic-editions).
- **Branding:** Kōon boot menu and boot splash in every edition, Kōon wallpapers in the KDE and Shell Editions; in the KDE Edition also the login screen, lock screen and About page.
- **Kōon Welcome:** a system overview with one-click setup and check cards, opened at the first login in all four editions. See [Welcome window](#welcome-window).
- **Kōon Store:** every edition includes [Kōon Store](apps/koon-store), a software center for Kōon apps and Flathub apps. It updates with the OS image.
- **Apps:** Flatseal and Vesktop are installed as Flatpaks after boot (the Shell Edition also gets Firefox). The full, unfiltered Flathub is the system remote, so apps such as Steam, Discord and OBS Studio can be installed straight away.
- **Leaner image (KDE Edition):** the extra Plasma wallpapers, the KDE PIM database server (Akonadi with MariaDB) and the AWS Python libraries are removed. The default Breeze, Fedora and Kōon wallpapers stay. KDE PIM apps installed from Flathub are separate from these packages; software that expects Akonadi on the host will not find it.
- **Signed:** the build workflow signs published images with cosign, and the kernel and NVIDIA modules for Secure Boot.

## What's new in v1.2.3.1

- **[Prism](#prism) 0.1.4 replaces Kōon Browser** as the default browser in all four editions, and takes its place in the Shell Edition's dock and the KDE Edition's macOS 26 docks. Kōon Browser's bookmarks, history and logins do not move over; its files stay in your home folder. A macOS 26 dock you already have keeps a dead Kōon Browser icon: remove it and pin Prism.
- **Protected video and codecs:** Prism downloads Widevine by itself, without asking. H.264 and AAC are a download you can turn on in Prism's settings. Read [its limits](#prism).
- **Kōon Hub and Kōon Welcome (koon-apps `v0.2.1`):** Kōon Hub no longer installs Widevine; it has read-only **Media & Codec Status** and **Graphics & GPU Drivers** cards. Kōon Welcome has an **Import Browser Data** card that opens Prism.
- **Kōon Store `v0.1.2`** is now part of every edition, next to the desktop's own software center where there is one.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.3.1"`.

## What's new in v1.2.3.0

- **Kōon kernel (every edition):** [`7.3.8-300.koon.fc45`](https://github.com/egehansimarikk/koon-kernel) replaces Fedora's kernel, with the BORE scheduler, a 1000 Hz tick, full preemption, NTSYNC and `sched_ext`. NVIDIA's open modules (`620.85.02`) are rebuilt for it. See [Kernel](#kernel).
- **New Secure Boot key:** the kernel and NVIDIA modules are now signed with Kōon OS's own key instead of BlueBuild's. **With Secure Boot on, enrol it before you restart into the update**, or the new system does not start. See [Secure Boot](#1-secure-boot). A notification reminds you, and background updates pause, on systems that received the image carrying only the certificate.
- **Kōon Welcome and Kōon Hub (koon-apps `v0.2.0`):** both use a new Material You interface. Kōon Welcome is now the same window in all four editions; it replaces the KDE Edition's earlier one and koon-shell's. In the Shell Edition, the keyboard layout is in Kōon Settings and the session language is `LANG=` in `~/.config/koon/wayfire/environment`.
- **Kōon DSP replaces EasyEffects and JamesDSP.** It is part of the image, in the docks and panels, and `ujust koon-audio-eq` turns it on. The two Flatpaks that earlier images installed are removed once, at the first boot after the update (`koon-dsp-migration.service`). Their presets stay in `~/.var/app/`, copies you installed for your account only (`--user`) are left alone, and if you install one again it stays; do not run it together with Kōon DSP.
- **Kōon DSP also replaces Kōon Audio** in the Shell Edition. *Advanced audio settings* in Quick Settings opens it. An equalizer that Kōon Audio had switched on is removed at the next login, because nothing could switch it off any more; its settings stay in `~/.config/koon/audio-eq.json`.
- **NVIDIA cards older than Turing** (GTX 10 series and earlier) now switch to `nouveau` by themselves: the first boot sets it up and it works from the next reboot. `ujust enable-nouveau` and `ujust disable-nouveau` do it by hand. See [NVIDIA](#nvidia).
- **KDE Edition: macOS 26 Dark and Light, polished.** See [Look and feel](#look-and-feel).
  - **Glass windows:** both themes use the MacTahoe Kvantum widgets (MacTahoe Dark for the dark theme), with see-through, blurred windows.
  - **Floating dock:** as wide as its icons, with your apps and the Trash; it hides while a window is maximised or moved onto it. If you got Crystal Dock through an earlier image update, it is gone: at your next login Kōon OS removes its autostart entry, and if you use a macOS 26 theme and have no bottom panel, adds the new dock.
  - **Traffic-light buttons in GTK apps too:** GTK 3 and 4 apps get close, minimise and maximise on the left under these themes, and back on the right with Kōon OS Dark.
- **Fixed:** `ujust koon-secureboot` did not notice that a key was already enrolled.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.3.0"`.

## What's new in v1.2.2.9

- **Shell Edition on Wayfire (koon-shell `v0.1.7`):** the Kōon Desktop and its login screen now run on the [Wayfire](https://wayfire.org) compositor, which replaces the previous one. Windows open and close with short zoom animations, **Alt+Tab** is a 3D switcher, **Super+Tab** shows every workspace, **Super+W** every window of the current one, and there are four workspaces (**Super+1…4**). The screens switch off after 15 idle minutes through Wayfire itself, so `wlopm` is no longer installed. At your first login after the update, `~/.config/koon/wayfire/` is created with the new defaults; your language, keyboard layout, wallpaper and other variables are taken over from the old `environment` file. Shortcuts or startup programs you added to the previous compositor's files are not carried over: add them to `~/.config/koon/wayfire/wayfire.ini` or `autostart`. If you edited `/etc/greetd/config.toml`, see [Shell Edition](#shell-edition).
- **KDE Edition: macOS 26 Dark and Light.** Two optional global themes, built on the MacTahoe themes: a translucent menu bar with the global menu, a floating dock that moves away from windows, title bar buttons on the left, blur and Magic Lamp. Kōon OS Dark stays the default. Picking Kōon OS Dark with its layout now also puts the title bar buttons back on the right, which it did not do before. See [Look and feel](#look-and-feel).
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.9"`.

## What's new in v1.2.2.8

- **Power profiles (every edition):** `tuned` with `tuned-ppd` is set up in every edition and replaces power-profiles-daemon in the Shell Edition. **Performance**, **Balanced** and **Power Saver** are all offered, also in virtual machines and on laptops without ACPI platform profiles (many Clevo models).
- **Responsiveness (every edition):** zram swap is compressed with zstd, `vm.swappiness` is `180` and `vm.page-cluster` is `0`. Each drive gets the I/O scheduler that suits it: `none` for NVMe, `mq-deadline` for SSDs and SD cards, `bfq` for hard disks. Bluetooth audio turns on SBC-XQ, mSBC (wideband calls) and hardware volume. See [Performance tuning](#performance-tuning).
- **Hardware video decoding (every edition):** Firefox and Kōon Browser decode video on the GPU (VA-API); Kōon Browser also runs natively on Wayland. On NVIDIA, `NVD_BACKEND=direct` and `MOZ_DISABLE_RDD_SANDBOX=1` are set while the driver is loaded. The drivers (Mesa with every codec, Intel iHD and i965, nvidia-vaapi-driver) were already in the image; the build now checks them.
- **`ujust setup-gpu`:** also shows which GPU drives the desktop and the screens, what each GPU decodes in hardware, and recognises NVIDIA cards older than Turing (GTX 16 / RTX 20), which the image's driver does not support, with the command that lets `nouveau` drive them.
- **Shell Edition (koon-shell `v0.1.6`):** one terminal and one file manager: kitty replaces foot, and Nautilus (with File Roller, Sushi previews, phones over MTP and Windows shares) replaces PCManFM-Qt and opens folders; File Roller replaces LXQt Archiver. The launcher stays loaded, so **Super** opens it at once; a night light (wlsunset) follows sunset and sunrise; title bars are darker with an accent-coloured border. GTK apps default to the dark theme (adw-gtk3-dark, Papirus-Dark icons). fish, fuzzel, cliphist and JetBrains Mono are installed too. Existing accounts got the new shortcuts, startup programs, root menu and window theme through the compositor config migration of that release (schema 4).
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.8"`.

## What's new in v1.2.2.7

- **Update notice (every edition):** once a day `koon-auto-update.timer` stages the newest image, as the background update already did, and sends a desktop notification when one is waiting (once per image). It never restarts the system.
- **Kōon Hub (koon-apps `v0.1.7`):** it tracks the apps you installed from files or GitHub, checks their releases for updates and swaps in the new build with a rollback if it fails. A new **Kōon Picks** tab installs Nocturne and Neiro in one click. Uninstalling removes the menu entry, icons and leftovers.
- **Shell Edition (koon-shell `v0.1.5`):** the screen switches off after 15 idle minutes (`wlopm` is installed for it), a low battery (under 15 %) sends a warning, Kōon Settings has a Shortcuts page, and Quick Settings shows the output sample rate. Existing accounts got the new idle block through the compositor config migration of that release (schema 3).
- **`ujust setup-gpu`:** a read-only check of the GPU, the NVIDIA driver and, on hybrid laptops, switching tools. `ujust setup-gaming` now also checks `vm.max_map_count`.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.7"`.

## What's new in v1.2.2.6

- **Fixed: logging in to the Shell Edition.** After the password, the login screen came back instead of the Kōon Desktop.
- **Kōon Hub (koon-apps `v0.1.6`):**
  - It installs apps from `.AppImage` files and from `.tar.gz`, `.tar.xz` and `.tar.zst` archives, and uninstalls them. An AppImage is extracted, so it needs no FUSE (`libfuse.so.2`). Installed apps get a menu entry and icon.
  - It checks for system and Flatpak updates in the background and notifies you, with a tray icon where the desktop has a tray. This starts at login in the KDE, GNOME and COSMIC Editions, not in the Shell Edition.
  - It installs a certificate into the system and into your browsers (Firefox, Chromium and Kōon Browser). The `nss-tools` package it needs for the browsers is now in every edition.
- **Kōon Browser 0.1.2:** **Make default** in its settings works, and system settings now offer it as a default browser.
- **Boot menu:** the entries are taller and further apart, so they do not overlap.
- **`ujust setup-audio`:** its profile now runs at 24-bit / 48 kHz by default instead of 192 kHz, still switching up to 192 kHz. If you used it before, run it once more.
- **fastfetch:** a fuller layout and a new Kōon OS logo, which image updates now keep current. An account that already has `~/.config/fastfetch/config.jsonc` keeps its old layout until that file is removed.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.6"`.

## What's new in v1.2.2.5

- **Fixed: Flatpak setup on the Shell, GNOME and COSMIC Editions.** Kōon Hub's **Gaming Setup** and **Multimedia Codecs** cards (`ujust setup-gaming`, `ujust setup-codecs`) could fail with "remote flathub not found" until the first Flatpak setup after boot had run with a network. These editions now add the Flathub remote at boot from a copy in the image, without a network, and both commands add it themselves if it is still missing (in every edition).
- **Audio and video out of the box:** GStreamer's base, good, bad-free and libav plugins are in every edition, so GStreamer apps play FLAC, AAC and ALAC up to 24-bit / 192 kHz without extra installs.
- **Nocturne:** Kōon Hub has a new **Nocturne** card (in **System & Maintenance**) that installs, reinstalls or updates it without a terminal. It runs the new `ujust install-nocturne`, which installs the latest [Nocturne](https://github.com/egehansimarikk/Nocturne) (a Deezer desktop client) into `~/.local`, without a password. WebKitGTK 4.1, which it needs, is now in every edition.
- **Kōon Browser 0.1.1** (and koon-apps `v0.1.3`): it can now tell whether it is the default browser and set itself as one, and the bookmark bar shows on every tab by default (Ctrl+Shift+B hides it).
- **Boot menu:** always shown, for 8 seconds, in every edition, instead of being hidden or shown for 1 second. See [Boot menu](#boot-menu).
- **Build check:** the Shell Edition's build fails if a wallpaper setting (desktop, login or lock screen) names a missing picture.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.5"`.

## What's new in v1.2.2.4

- **Kōon Hub in all four editions** (KDE, GNOME, COSMIC and Shell), from koon-apps `v0.1.2`. Its **System & Maintenance** tab shows the running, staged and previous system images, updates the system, rolls it back and queues the Secure Boot key, without a terminal. See [Kōon Hub](#kōon-hub-maintenance-and-error-alerts).
- **Error and health alerts:** `koon-hub --watch-errors` starts at login. A notification and a window tell you what is wrong, with a button that tries to fix it:
  - a network, Bluetooth, audio or NVIDIA power service that failed: **Restart Service** (system services ask for your password);
  - a failed background update: **Retry Update** or **Rollback OS**;
  - low disk space: **Clean Caches**, which removes unused Flatpak runtimes and old system logs and leaves your files alone;
  - an NVIDIA driver that Secure Boot rejected: **Enroll Secure Boot Key**; one that fails for another reason: **Rollback OS**.
- **Game launchers:** Kōon Hub's **Apps & Gaming** tab installs and uninstalls Steam, Heroic Games Launcher, Lutris and ProtonUp-Qt from Flathub.
- **Hardware warnings:** the watcher also warns about overheating, memory that is nearly exhausted and drive health problems.
- **Kōon Browser 0.1.0 in all four editions**, next to Firefox. Read its limits before you use it.
- **Languages and icons:** Kōon Hub and Kōon Browser speak English, Turkish, German, Russian, French, Spanish and Japanese (the last five have not been reviewed by native speakers). Each Kōon app has its own icon.
- **Update and roll back with `ujust`:** the new `ujust koon-rollback` returns to the previous image, and `ujust koon-update` now uses `bootc upgrade`. Background updates only download and stage; the system never reboots by itself.
- **Shell Edition: existing accounts get new compositor defaults** (schema 2), including the error watcher. A file you edited is first saved as `<name>.bak.<date>-<time>`, then replaced, and a notification says where; copy your changes back from the backup. Pointer and touchpad settings from Kōon Settings are kept, and symbolic links are left alone.
- **Fixed: Secure Boot key enrolment.** In `v1.2.2.3`, `ujust koon-secureboot` could not read the key and reported it as missing.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.4"`.

## What's new in v1.2.2.3

- **New: the GNOME Edition** (`koon-os-gnome`): GNOME as Fedora Silverblue ships it. You create your account at the first boot (GNOME Initial Setup). See [GNOME and COSMIC Editions](#gnome-and-cosmic-editions).
- **New: the COSMIC Edition** (`koon-os-cosmic`): System76's COSMIC desktop from Fedora's packages, with its own login screen. The installer asks for your account, and a system installed without one asks at the first boot.
- **Four installer ISOs:** each release has one per edition, and run by hand, build-iso's `edition` input also takes `gnome` and `cosmic`.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.3"`.

## What's new in v0.1.2.2

- **Version in the system:** `/etc/os-release` records the Kōon OS version as `IMAGE_VERSION="0.1.2.2"`. `VERSION_ID` stays Fedora's.
- **Shell Edition: a user account is always there.** The installer shows the account screen, and a system installed without an account asks for one at the first boot.
- **Shell Edition: koon-shell `v0.1.4`.** **Kōon Settings** (`koon-settings`): appearance, panel and dock, displays, keyboard, network and Bluetooth, and an About page with Secure Boot key enrolment. A display layout applied there is kept at the next login, and the accent colour follows the wallpaper picked in Kōon Wallpapers. `wl-clipboard`, `wlr-randr` and `kanshi` are installed for copying from the launcher, display settings and saved monitor layouts.
- **Shell Edition: the [Kōon apps](#kōon-apps)** (koon-apps `v0.1.0`): Kōon Hub, Performance, Audio, Capture, Clipboard and Wallpapers.
- **Shell Edition shortcuts changed:** **Print** now selects a region and **Shift+Print** takes the whole screen (they were the other way round), **Super+V** opens the clipboard history, and reloading the compositor moved to **Super+Ctrl+R**. Accounts that already logged in keep their old files; see [Shell Edition](#shell-edition) to update them.
- **One Secure Boot password: `koonos`.** `ujust enroll-secure-boot-key` now runs `ujust koon-secureboot`, so every button and command uses the same password as the installer.
- **build-iso:** run by hand, the `edition` input builds one ISO (`kde` or `shell`) or both (`all`).
- **KDE Edition: Kōon Dark in koon-shell's colours.** The night `#0b0e17` surfaces and sky blue `#38bdf8` accent of the Shell Edition, flat title bars, blur behind panels and menus, a translucent Konsole and double-click to open. **Meta+Space** opens KRunner. Run `ujust koon-defaults` to apply this to an existing account (add Meta+Space in **System Settings > Keyboard > Shortcuts > KRunner**).
- **`ujust setup-gaming`** also installs Heroic, ProtonUp-Qt and Vesktop. **New in both editions:** `ujust setup-codecs` installs VLC.

## What's new in v0.1.2.1

- **Shell Edition: koon-shell `v0.1.2`.** A system tray in the panel (StatusNotifierItem: Steam, Discord, VPN clients…), the `koon-welcome` window at first login, and a locked-down login screen: the compositor runs the greeter with no shortcuts, so **Super+Enter** cannot open a terminal there. The boot splash, login screen, lock screen and desktop now share the Kōon OS wallpaper and its night colour. Text editor, image viewer, media player, archive manager and process monitor are installed.
- **KDE Edition: Kōon OS Deepin, redesigned.** Kōon Dark colours under glass: a 46 px floating, translucent dock with blur behind it, a compact Kickoff menu, the dark KvGnomeDark Kvantum theme and Papirus-Dark icons. Picking it in **System Settings > Global Theme** now applies the Kvantum theme and KWin effects at once, without logging out.
- **New commands in both editions:** `ujust setup-gaming`, `ujust setup-audio` and `ujust setup-dev`. See [Commands](#commands).

## Install

There are two ways: a [fresh install from an ISO](#install-from-an-iso), or a rebase from an existing system.

To rebase, you need an existing **Fedora Atomic** system on x86_64. You cannot rebase a traditional (non-atomic) distribution. Start from the same desktop: [Fedora Kinoite](https://fedoraproject.org/atomic-desktops/kinoite/) for the KDE Edition, [Fedora Silverblue](https://fedoraproject.org/atomic-desktops/silverblue/) for the GNOME Edition, [Fedora COSMIC Atomic](https://fedoraproject.org/atomic-desktops/cosmic/) for the COSMIC Edition. Coming from another desktop is not recommended.

The commands below use the KDE Edition. For another edition, write `koon-os-shell`, `koon-os-gnome` or `koon-os-cosmic` instead of `koon-os-kde`. A fresh install from its ISO is the cleaner way to get the Shell Edition, because a rebase keeps the old desktop's settings in your home folder.

### 1. Secure Boot

Skip this step if Secure Boot is disabled. The [Kōon kernel](#kernel) and its NVIDIA modules are signed with the Kōon OS key, which you must enrol **before** rebooting into Kōon OS.

> **Already on Kōon OS with Secure Boot on?** Images from before the Kōon kernel were signed with BlueBuild's key. Enrol the Kōon OS key **before** you restart into the first image with the Kōon kernel; otherwise it does not start. Run `ujust koon-secureboot` (or press **Enroll Key** in Kōon Welcome), restart, choose **Enroll MOK** and enter `koonos`; on older images, use the commands below. If the new system already fails to start, pick the previous one in the boot menu and enrol the key there with the commands below.
>
> A system that received the image carrying only the new certificate pauses background updates until the key is enrolled (`sudo bootc upgrade` and `ujust koon-update` still work, with a warning). A system updating straight from `v1.2.2.9` or earlier gets **no reminder and no pause**.

```bash
curl -fsSLo /tmp/koon-os.der \
  https://github.com/egehansimarikk/koon-os/raw/refs/heads/main/files/system/etc/pki/akmods/certs/koon-os.der
sudo mokutil --import /tmp/koon-os.der
```

Choose a one-time password. At the next boot, select **Enroll MOK** and enter it.

### 2. Rebase to the unverified image

This first step installs the signing key and policy.

```bash
rpm-ostree rebase ostree-unverified-registry:ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 3. Rebase to the signed image

```bash
rpm-ostree rebase ostree-image-signed:docker://ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 4. Finish the setup

**Do not skip the first command.** `rpm-ostree rebase` does not apply the image's kernel arguments, including the ones that disable the `nouveau` driver.

```bash
ujust koon-kargs      # add the missing kernel arguments
ujust koon-defaults   # optional, KDE Edition: Kōon desktop, panel and fastfetch settings
systemctl reboot
```

In the KDE Edition, new user accounts get the full desktop automatically. Accounts that already existed keep their own panel and wallpaper until you run `ujust koon-defaults`. Run it from a terminal inside Plasma. It asks for confirmation because it **replaces your theme, panels, desktop widgets and wallpaper**. It first backs up the files it changes to `~/.config/koon-backup-*`.

The boot splash, login screen, lock screen default and About page are system-wide. An account that never chose its own theme or icons may also pick up the Kōon colours and icons on its own.

## Look and feel

This section describes the KDE Edition. The boot menu and boot splash are the same in every edition, and the wallpapers in the Shell Edition too; the other desktops are described in [Shell Edition](#shell-edition) and [GNOME and COSMIC Editions](#gnome-and-cosmic-editions).

| Where | What you get |
|---|---|
| Boot menu | A dark GRUB theme with the Kōon logo, in the boot splash's colours. See [Boot menu](#boot-menu). |
| Boot | A Plymouth theme with the Kōon logo and an audio level animation. The firmware and Fedora logos are not drawn. |
| Login | The desktop wallpaper with the Kōon logo, in Kōon Dark colours. |
| Desktop | The **Kōon OS Dark** global theme: Kōon Dark colours (Breeze Dark with violet and cyan accents), Papirus-Dark icons and the 4K wave wallpaper. |
| Wallpapers | Twelve more in **System Settings → Wallpaper**: Aurora, Horizon, Rings, Spectrum, Minimal and Dusk (a light one), and six painted landscapes: Coastal Tide, Frost Dawn, Meadow Morning, Sakura Courtyard, Sunset Valley and Twilight Cliff. The Shell Edition shows them in Kōon Wallpapers and Kōon Settings. |
| Panel | Floating, at the bottom: launcher, Dolphin, Konsole, your default browser, System Settings, Kōon DSP, system tray with the volume control always shown, and clock. |
| Konsole | The **Kōon** profile and colour scheme. |
| About This System | Kōon logo, name and project link. |
| Other global themes | In **System Settings → Global Theme**: **Kōon OS Deepin** (see `ujust layout-deepin`), **macOS 26 Dark** and **macOS 26 Light**. |

**macOS 26 Dark and Light** are optional global themes built on Vince Liuice's [MacTahoe](https://github.com/vinceliuice/MacTahoe-kde) themes: Plasma style, colours, window decoration, Kvantum widgets, icons and cursors, all in the image. Pick one in **System Settings → Global Theme** and tick **Desktop and window layout** to get:

- a 28 px translucent menu bar at the top: launcher and the global menu (the focused app's File, Edit… menus) on the left, system tray and clock on the right;
- a floating dock centred at the bottom (a Plasma panel), as wide as its icons, with your apps and the Trash: it hides while a window is maximised or moved onto it, and returns when the pointer touches the bottom edge. If you pick the theme without the box, only this dock is added, and only when you have no bottom panel;
- MacTahoe Kvantum widgets with see-through, blurred windows (Dolphin's sidebar and file view included);
- close, minimise and maximise on the left of the title bar, in KDE and GTK apps alike, blur, and the Magic Lamp minimise effect, without logging out.

The layout replaces your panels and desktop widgets. KDE and Qt apps show their menus in the menu bar; apps without a global menu, such as most GTK and Electron apps, keep their own. To go back, pick **Kōon OS Dark** with the same box ticked: the bottom panel, the buttons on the right and the normal minimise animation return. New accounts still start with Kōon OS Dark. macOS is a trademark of Apple Inc.; Kōon OS is not affiliated with Apple.

The KDE Edition uses **Plasma Login Manager**, as Fedora Kinoite 45 does. SDDM is not installed in any edition. The login screen has no system-wide default avatar; set your picture in **System Settings → Users**, where the Kōon avatar is one of the choices. You can change the login background in **System Settings → Login Screen**.

### Boot menu

The boot menu is always shown, for 8 seconds, so you can pick the previous system image at any start. Kōon OS sets this in `/boot/grub2/custom.cfg`: the boot configuration is bootupd's fixed one, so there is no `/etc/default/grub`, and `GRUB_TIMEOUT` would have no effect. If you already have a `custom.cfg` of your own, it is left alone, and the menu keeps bootupd's 1-second timeout.

`/boot` is set up by the installer, not shipped in the image. At each start, `koon-grub-theme.service` copies the theme there and writes `/boot/grub2/console.cfg` and `custom.cfg`. The menu therefore shows the theme from the second boot after installing, rebasing or an update that changes it. The service does not touch the boot entries or run `grub2-mkconfig`. With Secure Boot on, Fedora's GRUB does not load other fonts, so the menu text uses GRUB's smaller built-in font.

For the plain text menu with bootupd's 1-second timeout:

```bash
sudo systemctl disable koon-grub-theme.service
sudo /usr/libexec/koon/grub-theme remove
```

## Shell Edition

The Shell Edition runs the **Kōon Desktop**: [koon-shell](apps/koon-shell), built from this repository, on the [Wayfire](https://wayfire.org) Wayland compositor. Everything around the windows is koon-shell's own Rust program: panel with system tray, dock, launcher, notification centre, lock screen, login screen and settings app. It has no KDE Plasma, GNOME or SDDM, and no mako, swaylock or tuigreet. The KDE Edition is not affected by koon-shell and keeps its Plasma desktop unchanged.

**Logging in:** greetd runs the Kōon login screen, `koon-greeter`, full screen in Wayfire. Pick your account, type your password and press **Enter**: the Kōon Desktop starts. It has a session picker (the Kōon Desktop is preselected), a keyboard-layout indicator and a power menu. The login screen is locked down: Wayfire runs it with koon-shell's kiosk configuration (`/usr/share/koon/wayfire-greeter.ini`), which loads no shortcuts, so nobody can open a terminal (**Super+Enter**) or the window switcher there. **Ctrl+Alt+F1…F12** still switches to a text console for recovery.

If you edited `/etc/greetd/config.toml`, the update keeps your copy, which still starts the previous compositor; that is no longer installed, and the login screen stays black. Switch to a text console with **Ctrl+Alt+F2**, log in and set its `command` to `sh -c 'KOON_WAYFIRE_PID=$$ exec wayfire -c /usr/share/koon/wayfire-greeter.ini'`.

| What | Where |
|---|---|
| Panel, dock and launcher | `koon-panel`, `koon-dock`, `koon-launcher` (**Super**) |
| System tray | in the panel, left of the notification bell: icons of background apps (StatusNotifierItem/AppIndicator, such as Steam, Discord or a VPN client). Left click opens the app, right click its menu |
| Welcome window | [Kōon Welcome](#welcome-window), the same as in the other editions. It opens at every login until you untick **Show on startup**. The session language is `LANG=` in `~/.config/koon/wayfire/environment` |
| Settings | **Kōon Settings** (`koon-settings`, in the launcher): wallpaper and accent colour, panel and dock, displays (resolution, refresh rate and scale, with `wlr-randr`), date, time and time zone, keyboard, pointer, network and Bluetooth, and an About page. **Apply** on the display page also saves the layout to `~/.config/kanshi/config` (your own `kanshi` profiles are kept), so it comes back at the next login |
| Quick Settings | in the panel (**Super+A**, or click the system area): Wi-Fi, Bluetooth, Do Not Disturb, power profile, volume and output device, brightness, media controls, battery, power menu |
| Volume and brightness indicator (OSD) | shown above the dock when a volume or brightness key is pressed |
| Notifications | `koon-notify`: pop-ups in the top-right corner and a history drawer (**Super+N**) with Do Not Disturb |
| Lock screen | `koon-lock` (**Super+L**), checks your password through PAM (`/etc/pam.d/koon-lock`); swayidle starts it after 10 minutes idle and before suspend |
| Terminal | kitty (**Super+Enter**), with the Kōon colours and JetBrains Mono; fish is installed for `chsh -s /usr/bin/fish` |
| Files | Nautilus (GNOME Files), the default for folders: Space previews a file (Sushi), phones (MTP) and Windows shares (SMB) appear in the sidebar. **Kōon Files** (`koon-files`) is in the launcher too |
| Disks | **Kōon Disk** (`koon-disk`): drive health and partitions. It asks for an administrator's password |
| Browser | [Prism](#prism) (default), and Firefox, installed as a Flatpak after the first boot |
| Text editor | FeatherPad |
| Images | LXImage-Qt |
| Music and video | mpv (Fedora's build plays what the free codecs in ffmpeg-free decode; for others use a Flatpak player such as VLC) |
| Archives | File Roller (with Nautilus), with zip, unzip and 7-Zip |
| System monitor | qps (graphical) and btop (in the terminal) |
| Wallpaper | swaybg, with the Kōon OS wallpaper. The login and lock screens show the same picture, on the night colour of the boot splash. Set `KOON_WALLPAPER=/path/to/image` in `~/.config/koon/wayfire/environment` for your own. A wallpaper picked in **Kōon Wallpapers** replaces it at every login and sets the accent colour |
| Screenshots | **Print** freezes the screen and selects a region: **Enter** saves and copies it, **Ctrl+C** only copies, **Ctrl+S** only saves, **Space** takes the whole screen, **Esc** cancels. **Shift+Print** saves and copies the whole screen at once, **Ctrl+Print** only copies it (Kōon Capture); saved to `~/Pictures/Screenshots` |
| Clipboard history | **Super+V** (Kōon Clipboard) |
| Night light | Off by default. Switch it on in **Kōon Settings > Display & Night light**: wlsunset then warms the screen from sunset to sunrise, or all day. It uses a location in western Turkey; set yours with `KOON_LATITUDE=` and `KOON_LONGITUDE=` in `~/.config/koon/wayfire/environment` |
| Windows and workspaces | **Alt+Tab** 3D window switcher, **Super+Tab** all workspaces, **Super+W** all windows of this workspace, **Super+1…4** switch workspace (**Super+Shift+1…4** takes the window along), **Super+arrows** snap to halves or maximize, **Super+Q** close |

Bluetooth uses BlueZ and the power profile uses tuned (through tuned-ppd); both run by default. GTK apps start with the dark theme (`adw-gtk3-dark`, dark colour scheme, `Papirus-Dark` icons; system defaults in `/etc/dconf/db/local.d/00-koon-shell`); change them for your account with `gsettings set org.gnome.desktop.interface …`.

Settings: `~/.config/koon/shell.toml` for the shell (the system defaults, including the login screen's `[greeter]` section, are in `/etc/xdg/koon/shell.toml`), and `~/.config/koon/wayfire/` for the compositor (`wayfire.ini` for shortcuts, input and effects, which Wayfire applies as soon as you save it; `autostart` for startup programs; `environment` for variables, read at login). It is created from `/usr/share/koon-shell/wayfire/` at your first login. Image updates do not change it afterwards: compare it with that folder after an update that announces new defaults. Delete the folder to get the defaults back (this also resets the language, keyboard and wallpaper kept in its `environment` file). More is in `/usr/share/doc/koon-shell/README.md`.

Kōon Settings' Secure Boot button runs `ujust enroll-secure-boot-key`, which in Kōon OS runs `ujust koon-secureboot`, as Kōon Welcome's **Enroll Key** button does: the password is `koonos` (see [Install from an ISO](#install-from-an-iso) for the other ways). `ujust koon-defaults`, `layout-deepin` and `layout-default` belong to the KDE Edition; here they only print a note and change nothing. All other [commands](#commands) work the same.

### Kōon apps

The Kōon apps are built from this repository ([`apps/`](apps/AGENTS.md)) and updated with the OS image. Every edition has [Kōon Hub](#kōon-hub-maintenance-and-error-alerts), [Kōon Welcome](#welcome-window), Kōon DSP and Kōon Store. The Shell Edition also has the other apps in this table. The [Prism](#prism) browser is released separately and is in every edition.

| App | What it does |
|---|---|
| **Kōon Hub** (`koon-hub`) | [System maintenance and error alerts](#kōon-hub-maintenance-and-error-alerts), and `ujust` setup recipes as buttons |
| **Kōon Performance** (`koon-perf`) | Power profile and live system readings |
| **Kōon Capture** (`koon-capture`) | Screenshots |
| **Kōon Clipboard** (`koon-clip`) | Clipboard history and quick notes. Opened with **Super+V**; it has no launcher entry |
| **Kōon Wallpapers** (`koon-wall`) | Wallpaper gallery; the shell's accent colour follows the wallpaper |
| **Kōon Files** (`koon-files`) | A fast file manager with list and grid views. Its window is in English. Nautilus stays the default for folders |
| **Kōon Disk** (`koon-disk`) | Drive health (SMART), and creating, formatting and resizing partitions. Its window is in Turkish |

The clipboard history is recorded from login and stored in `~/.local/share/koon-clip/`; `koon-clip --clear` deletes it, except pinned entries. The panel shows the apps' state, and Quick Settings links to Kōon Performance and Kōon DSP (*Advanced audio settings*).

**Instant replay:** switch it on in Kōon Capture, then **Super+Shift+R** saves the last 15, 30 or 60 seconds, with the desktop's sound, to `~/Videos/Clips`. It is off until you switch it on, and off again after a restart. It records one screen, the first; `KOON_CAPTURE_OUTPUT=DP-1` in `~/.config/koon/wayfire/environment` picks another.

Not available in this image: GPU mode switching, which needs `supergfxctl` (not packaged for Fedora 45). On laptops with two GPUs the desktop runs on the built-in one and the NVIDIA GPU wakes when an app uses it; some laptops can also switch in their firmware setup. Single-window screenshots work on Hyprland, Sway and niri, not on Wayfire.

## GNOME and COSMIC Editions

These two editions run their desktop as Fedora ships it, with the Kōon OS base: the NVIDIA drivers, audio tuning, gaming tools, boot menu and boot splash, Flatpak apps and `ujust` commands. They have no Kōon theme, and of the Kōon apps only [Kōon Hub](#kōon-hub-maintenance-and-error-alerts), [Kōon Welcome](#welcome-window), Kōon DSP and Kōon Store, plus the [Prism](#prism) browser; they start with their own wallpaper; the Kōon wallpapers are in `/usr/share/wallpapers/` (for example `/usr/share/wallpapers/KoonOS/contents/images/3840x2160.png`).

**GNOME Edition:** GNOME on Wayland from the Fedora Silverblue base, with GDM as the login screen. At the first boot, GNOME Initial Setup asks for your language and keyboard and creates your user account, as plasma-setup does in the KDE Edition.

**COSMIC Edition:** the COSMIC desktop by System76, written in Rust, installed from Fedora's own packages (the "COSMIC Desktop" package group): panel, dock, launcher, workspaces, COSMIC Files, Terminal, Text Editor, Store, Media Player and Settings. The login screen is COSMIC's greeter (`cosmic-greeter.service`, which runs greetd with `/etc/greetd/cosmic-greeter.toml`). COSMIC Initial Setup opens at an account's first login for appearance and layout choices; it does not create accounts. You create your account in the installer instead (see [Install from an ISO](#install-from-an-iso)). Bluetooth uses BlueZ, and power profiles use tuned-ppd, as in Fedora's COSMIC packages.

In both, `ujust koon-defaults`, `layout-deepin` and `layout-default` only print a note and change nothing. All other [commands](#commands) work the same, including Secure Boot key enrolment with the password `koonos`.

## Prism

Every edition includes **[Prism](https://github.com/egehansimarikk/prism)** (`prism`, in the application menu or launcher) as the default web browser. Each image build installs the RPM of its latest release and checks it against that release's SHA-256 list. It is a Slint interface over Chromium (through CEF), with profiles, a built-in ad, tracker and cookie-banner blocker, Chrome Web Store extensions, an importer for Firefox, Chrome and Brave, resumable downloads, desktop media controls and sites installed as apps. Firefox stays available; you can make it the default again in your desktop's settings.

Prism replaces Kōon Browser. It does not read Kōon Browser's profile (`~/.local/share/koon-browser/`) or `~/.config/koon-browser-flags.conf`, so bookmarks, history and logins do not move over by themselves. Those files are left untouched.

**Know these limits before you use it:**

- **No Google Safe Browsing:** there are no warnings for phishing or malware sites.
- No Google account sign-in or sync.
- **Widevine is downloaded without asking:** Prism does not ship it. Some minutes into a run, its Chromium downloads it from Google into `~/.local/share/prism/WidevineCdm`, and protected video plays from the next start. A copy from an installed Chrome, Brave, Edge, Vivaldi or Chromium is used too. It is Widevine L3, so a service that demands a certified browser may still refuse.
- **H.264 and AAC are off by default:** the bundled Chromium plays VP9, AV1, Opus, FLAC and MP3, but not these two. **Settings → General → H.264 and AAC → Download…** in Prism fetches a Chromium build that has them (about 120 MB) from `koon-os.duckdns.org`, checks its size and SHA-256 against that host's manifest and uses it after a restart. It is native code that runs inside the browser and is not part of the OS image. **Turn off** and **Remove** undo it.

**Updates** come two ways. The OS image is rebuilt every day with the latest Prism release. If you do not want to wait for it, Kōon Store shows a newer release on its **Installed** page and installs it in your home folder, without a restart of the computer. The menu entry, the dock and the default browser then start that copy. It is removed by itself at the first login after the image has caught up, or whenever you remove it in Kōon Store; your profiles stay. Typing `prism` in a terminal, and Kōon Welcome's **Import Browser Data**, start the image's copy; close the newer one first, and avoid using an older Prism on the same profile. If an update moves Prism to a newer Chromium (CEF) release, a downloaded H.264 and AAC build is no longer used until you download it again.

**WebHID** configurators (VIA, QMK, Wooting and others) use Prism's own device chooser. If a device is listed but your user may not open it, the chooser shows a udev rule command to copy and run in a terminal.

Your profiles are in `~/.local/share/prism/`.

## Welcome window

**Kōon Welcome** (`koon-welcome`, from koon-apps) is the same window in all four editions. It opens at login, in your system language if that is English, Turkish, German, Russian, French, Spanish or Japanese. It shows the system version, kernel, processor, graphics card and memory, and these cards:

- **Sound with Kōon DSP:** opens the equalizer that is part of the image.
- **Gaming Tools:** runs `ujust setup-gaming`.
- **Graphics Check:** whether the NVIDIA driver or `nouveau` is loaded (on Intel or AMD graphics it says no NVIDIA driver is needed).
- **Secure Boot Key (MOK):** whether Secure Boot is on and the Kōon OS key is enrolled, with an **Enroll Key** button when it is not (runs `ujust koon-secureboot`, password `koonos`).
- **WebHID and Controller Rules:** whether the rules are in place, and which connected devices a browser can open.
- **Import Browser Data:** opens Prism, where you can bring bookmarks, passwords and history over from another browser.
- **Developer Tools:** creates the `koon-dev` container (`ujust koon-dev`).
- **Updates and Apps:** opens Kōon Hub.

Untick **Show on startup** to stop it opening at login. The choice is saved in `~/.config/koon-os/welcome.conf`; one made in the KDE Edition's earlier window is kept. Reopen the window any time with `ujust koon-welcome` or from the application menu. In a terminal, `koon-welcome --status` prints the system overview.

## Commands

Run `ujust` to list every command. Commands marked **KDE** exist only in the KDE Edition.

| Command | What it does |
|---|---|
| `ujust koon-welcome` | Opens [Kōon Welcome](#welcome-window). |
| `ujust koon-audio` | Switches between the low-latency buffer (256) and the safe buffer (512), then shows PipeWire settings, outputs, the rate of each playing sound card and a `pw-top` snapshot. The choice survives reboots. |
| `ujust koon-audio status` | Shows the same information without changing anything. `low` and `safe` select a mode directly. |
| `ujust koon-dev` | Creates a `koon-dev` Distrobox with Rust, .NET (C#) and Node.js. Uses Fedora; `ujust koon-dev arch` uses Arch. Running it again installs missing tools (on Arch it also upgrades the container). |
| `ujust koon-gaming` | Adds you to the `gamemode` group and writes a MangoHud config if you have none. If the Steam Flatpak is installed, it also sets up its MangoHud layer. |
| `ujust setup-gaming` | Gaming in one step: installs the Steam, Heroic (Epic, GOG, Amazon), ProtonUp-Qt (Proton-GE) and Vesktop (Discord) Flatpaks if needed, adds the Flatpak NVIDIA GL/Vulkan extension matching your driver, lets Steam's NVIDIA and Mesa shader caches grow to 10 GB and keep them (fewer stutters from recompiling), then runs `ujust koon-gaming`. Undo the cache settings with `flatpak override --user --reset com.valvesoftware.Steam`. It also checks that `vm.max_map_count` is high enough for Proton. |
| `ujust setup-audio` | Hi-Res profile for USB DACs: writes `~/.config/pipewire/pipewire.conf.d/99-koon-hifi.conf` (48 kHz clock, switching from 44.1 to 192 kHz to match the music, best resampler) and restarts PipeWire. PipeWire opens the DAC with its best format, 24 or 32 bits. `ujust setup-audio off` removes it, `status` shows it. An account that ran it on an older image keeps its 192 kHz clock until you run it again. |
| `ujust setup-codecs` | Installs the VLC Flatpak, a media player that brings its own codecs and plays almost any audio or video file. |
| `ujust setup-gpu` | Read-only GPU check: lists the graphics devices, which GPU each screen is on and which one the firmware started (the desktop renders there), what each GPU decodes in hardware (VA-API: H.264, H.265, VP9, AV1), NVIDIA cards older than Turing and whether `nouveau` drives them, the NVIDIA driver and module signer, `nvidia-drm` options, the NVDEC variables, and on hybrid laptops whether `supergfxctl` or `envycontrol` is installed (neither is in the image; the command prints a PRIME offload line instead of layering packages). Needs no password. |
| `koon-auto-update.timer` | Once a day (`koon-auto-update.service`) stages the newest image through the existing stage-only `bootc` update and, when one is waiting, sends a desktop notification to logged-in graphical sessions (once per image). It never reboots. |
| `ujust install-nocturne` | Installs the latest [Nocturne](https://github.com/egehansimarikk/Nocturne) (Deezer desktop client) release into `~/.local`, without a password: it downloads `nocturne-linux-x86_64.tar.gz` to `/tmp/nocturne-install`, checks it against the SHA-256 GitHub records for it, runs its `install.sh` and removes the folder. Run it again to reinstall or update. To remove it, delete `~/.local/bin/nocturne-deezer`, `~/.local/share/applications/nocturne-deezer.desktop` and `~/.local/share/icons/hicolor/256x256/apps/nocturne-deezer.png` (its settings stay in `~/.local/share/Nocturne`). It needs no terminal, so Kōon Hub can run it. |
| `ujust setup-dev` | The same as `ujust koon-dev`: creates or repairs the `koon-dev` Distrobox with Rust, .NET (C#) and Node.js. `ujust setup-dev arch` uses Arch. |
| `ujust koon-audio-eq` | Turns on Kōon DSP's engine (`koondsp-daemon.service`) for your account, now and at every login, and opens Kōon DSP. Pick a preset, or correct your headphones under **Parametric > AutoEQ**. Until you turn the engine on, sound is not changed. Turn it off with `systemctl --user disable --now koondsp-daemon.service`. |
| `ujust koon-secureboot` | Also `ujust enroll-secure-boot-key`. Queues the Kōon OS Secure Boot key with the password `koonos`. At the next boot, choose **Enroll MOK**. It does nothing if Secure Boot is off or the key is already enrolled. |
| `ujust koon-update` | Runs `bootc upgrade` and `flatpak update -y`. The new system image starts at your next reboot. |
| `ujust koon-rollback` | Shows `bootc status`, then, after you type `yes`, queues `bootc rollback`: the previous system image starts at your next reboot. `ujust koon-rollback yes` skips the question. See [Updates and rollback](#updates-and-rollback). |
| `ujust koon-kargs` | Adds kernel arguments from the image that are not set yet. |
| `ujust enable-nouveau` | Lets the open `nouveau` driver run an NVIDIA card older than Turing, and blocks the NVIDIA modules. The system does this by itself when every NVIDIA card is that old. It refuses if a newer NVIDIA card is present. Works after a reboot. |
| `ujust disable-nouveau` | Goes back to the image's NVIDIA driver and blocks `nouveau` again. Works after a reboot. |
| `ujust koon-defaults` | **KDE.** Applies the Kōon theme, panel, wallpaper and settings to your account, after asking. `ujust koon-defaults yes` skips the question. |
| `ujust layout-deepin` | **KDE.** Optional "Deepin Style" desktop in Kōon Dark glass: a 46 px floating, translucent dock centred at the bottom with blur behind it, a compact Kickoff menu, Magic Lamp minimise, Papirus-Dark icons and the dark KvGnomeDark Kvantum theme. Window corners are rounded by Breeze. The same look is also a global theme: pick **Kōon OS Deepin** next to `Kōon OS Dark` in **System Settings > Global Theme** (tick "Use desktop layout from theme" for the dock); its Kvantum theme and KWin effects then apply at once, without logging out. The command first backs up your KDE settings to `~/.config/koon-backup-default/` (once, so the original is never overwritten), then applies that theme and its dock layout without logging you out. The Kōon desktop stays the default for every account. Run it from a terminal inside Plasma. |
| `ujust layout-default` | **KDE.** Goes back to the Kōon desktop from that backup. Without a backup it applies the Kōon defaults, as `ujust koon-defaults yes` does. |

`koon-dev` shares your home folder with the host. Enter it with `distrobox enter koon-dev`.

`koon-gaming` does not install Steam; `ujust setup-gaming` does. Set a game's launch options to `gamemoderun mangohud %command%`.

## Kernel

Every edition runs the [Kōon kernel](https://github.com/egehansimarikk/koon-kernel): Fedora's kernel source with one scheduler patch and a few configuration changes, built in the Copr project `egehansimarikk/koon-kernel` and installed by `files/scripts/koon-kernel.sh` in place of the base image's. `v1.2.3.0` ships `7.3.8-300.koon.fc45`; `uname -r` shows the one you run, with `.koon` in it.

| Feature | What it is for |
|---|---|
| **BORE** scheduler | Favours interactive tasks while the machine is busy (`cat /proc/sys/kernel/sched_bore` prints `1`) |
| **1000 Hz** tick | Finer timing for the desktop and audio |
| **Full preemption** | Lower scheduling latency |
| **NTSYNC** | Windows synchronisation in the kernel, for Wine and Proton versions that use it |
| **`sched_ext`** | Can run BPF schedulers such as `scx_lavd`; the image ships none |

The builds target baseline x86-64, without requiring AVX. The image is rebuilt daily and takes the newest `.koon` kernel; if Copr has none for the Fedora release, the build fails and the published image stays as it was. None of this has been benchmarked on Kōon OS.

## NVIDIA

The [BlueBuild base image](https://github.com/blue-build/base-images) provides the driver. `files/scripts/koon-kernel.sh` replaces the base's kernel with the [Kōon kernel](https://github.com/egehansimarikk/koon-kernel) (see [Kernel](#kernel)) and compiles NVIDIA's open kernel modules for exactly that kernel. `files/scripts/koon-nvidia.sh` adds the matching 32-bit libraries and stops the build if the kernel module and userspace versions differ. If it cannot get that exact version, the build fails and the published image stays as it was; a later daily build picks up a newer base.

- **Services:** `nvidia-persistenced` and `nvidia-powerd` show as `disabled`. This is intended: udev rules start them when an NVIDIA display device is present, so virtual machines boot without failed units.
- **Steam:** the Steam Flatpak uses Flatpak's own NVIDIA libraries. The 32-bit libraries in the image are for software that runs on the host's libraries.
- **Video decoding (NVDEC):** nvidia-vaapi-driver gives Firefox and other VA-API programs the GPU's decoder. While the driver is loaded, every session gets `NVD_BACKEND=direct` and `MOZ_DISABLE_RDD_SANDBOX=1` (Firefox's media process needs its sandbox off for it). Other systems keep the sandbox.
- **Older cards** (Maxwell, Pascal, Volta and earlier) are not supported by the open modules, and the image blocks `nouveau`. When every NVIDIA card in the computer is older than Turing, `koon-legacy-gpu.service` switches it to `nouveau` at the first boot: it changes the kernel arguments and writes `/etc/modprobe.d/nvidia.conf`, and the card has a driver **from the next reboot**. It never reboots by itself. With an older and a newer NVIDIA card together, nothing is changed. By hand: `ujust enable-nouveau` and `ujust disable-nouveau`; after `disable-nouveau` the service leaves the system alone. `nouveau` has no CUDA or NVENC and is slower in games.
- **Do not add another NVIDIA kernel module,** such as `ublue-os/akmods`. It would not match this kernel.

## Performance tuning

Settings are in `/etc/sysctl.d/99-koon-tuning.conf` and, for swap, `/etc/sysctl.d/99-koon-performance.conf`.

| Setting | Value | Why |
|---|---|---|
| `vm.max_map_count` | `2147483642` | Some games run through Proton need many memory maps. SteamOS uses this value. |
| `vm.swappiness` | `180` | Suits zram, Fedora's compressed swap in RAM. See the note below. |
| `vm.page-cluster` | `0` | Reads one page at a time from zram instead of eight; read-ahead only helps disks. |
| `fs.inotify.max_user_watches` | `524288` | File watchers in IDEs, Node.js, Rust and .NET tools. |
| `net.ipv4.tcp_congestion_control` | `bbr` | Mainly affects data your machine sends, especially on lossy links. |
| `net.core.default_qdisc` | `cake` | Fair queueing. No bandwidth limit is set, so it does not shape your router link. |

**About swappiness:** Fedora swaps to zram (compressed RAM), which is much faster than disk. The [kernel documentation](https://docs.kernel.org/admin-guide/sysctl/vm.html#swappiness) says values above 100 can suit in-memory swap. At `180`, the kernel moves idle application memory into zram sooner and keeps more file cache. If you add swap on disk, lower this value. zram compresses with zstd (`/etc/systemd/zram-generator.conf.d/99-koon-zstd.conf`), which fits more into the same RAM than the kernel's default.

**Other defaults:**

- **I/O schedulers** (`/etc/udev/rules.d/60-koon-ioschedulers.rules`): `none` for NVMe drives, `mq-deadline` for SSDs and SD cards, `bfq` for hard disks, which keeps the desktop responsive during large copies. Check one with `cat /sys/block/<drive>/queue/scheduler`.
- **Power profiles:** tuned with tuned-ppd. **Performance**, **Balanced** and **Power Saver** in the desktop's power settings or Quick Settings (`powerprofilesctl` shows and sets the profile from a terminal; `tuned-adm active` shows the tuned profile behind it), also where the firmware has no ACPI platform profile, as in virtual machines and many Clevo laptops.
- **Bluetooth audio** (`/etc/wireplumber/wireplumber.conf.d/99-koon-bluetooth.conf`): SBC-XQ for better sound on headphones that only support SBC, mSBC for wideband calls, and hardware volume.

These settings have not been benchmarked on Kōon OS.

## Updates and rollback

Updates are downloaded in the background (`bootc-fetch-apply-updates.timer`: an hour after boot, then about every eight hours) and apply at your next reboot. The system **never reboots by itself**, so a game or your work is not interrupted. To update now, run `ujust koon-update`. If the command reports missing kernel arguments, run `ujust koon-kargs`. An update made this way does not add *new* kernel arguments by itself, so run `ujust koon-kargs` after rebooting too. With Secure Boot on, background updates are also paused while the system can tell that the [Kōon OS key](#1-secure-boot) is not enrolled.

Images are rechunked: their layers are rebuilt from the final system and compressed with zstd. The first update from an image published before this change downloads nearly the whole image once.

If an update causes problems:

```bash
ujust koon-rollback
systemctl reboot
```

The command shows the installed images and asks before doing anything. A rollback:

- discards an update that is downloaded but not applied yet;
- returns `/etc` to how it was in the previous image, so later changes there are not carried over;
- leaves your home folder as it is (in the Shell Edition, your compositor settings in `~/.config/koon/` stay);
- is cancelled by running the command again before you reboot.

About an hour after you boot the previous image, background updates fetch the newest image again, and the reboot after that applies it. To stay on the previous image, run `sudo systemctl disable --now bootc-fetch-apply-updates.timer` after rebooting, and later turn updates back on with `sudo systemctl enable --now bootc-fetch-apply-updates.timer`.

If the system cannot be started far enough to run a command, pick the previous entry in the boot menu.

**Avoid `rpm-ostree install`.** Once a package is layered, `bootc` refuses to upgrade the system, so background updates stop. Use Flatpak or Distrobox instead. `rpm-ostree reset` removes layered packages and other local overrides.

### Kōon Hub: maintenance and error alerts

All four editions include **Kōon Hub** (`koon-hub`, in the application menu or launcher) from [koon-apps](apps/koon-apps), in English, Turkish, German, Russian, French, Spanish or Japanese, following your locale (the last five translations have not been reviewed by native speakers; command output stays in English). It does without a terminal what the commands above do. When administrator rights are needed, a password window opens.

**System & Maintenance** tab:

- shows the running, downloaded (staged) and previous system images;
- **Check & Stage Update** runs `bootc upgrade`, then `flatpak update`. A new system image starts at your next reboot;
- **Rollback to Previous Version** stops the background update timer first, so an update cannot replace the rollback before you reboot;
- if packages are layered, says so, updates with `rpm-ostree` instead and offers to remove them;
- queues the Secure Boot key and shows what to do at the next boot (password `koonos`).

Other cards run `ujust` recipes such as `setup-gaming`, `koon-audio`, `setup-codecs` and `koon-kargs`. **Kōon Picks** also lists Kōon DSP: it is already in the image, so there is no need to install it there.

**Apps & Gaming** tab:

- installs Steam, Heroic Games Launcher, Lutris and ProtonUp-Qt from Flathub, or uninstalls them after you confirm, and shows how much disk space each uses. Uninstalling keeps games, saves and settings;
- shows, without changing anything, what [Prism](#prism) has for protected video and H.264 and AAC, and which system decoders exist (**Media & Codec Status**).

The **Tools** tab also lists each graphics card, its driver and power state and the graphics profile (**Graphics & GPU Drivers**, read-only).

**Error alerts:** from login, `koon-hub --watch-errors` runs in the background. When background updates, NetworkManager, Bluetooth, PipeWire or the NVIDIA power service fail, when disk space runs low or when the NVIDIA driver is not working, you get a notification and a window with the log and, where there is one, a button that tries to fix it. KDE, GNOME and COSMIC start it from `/etc/xdg/autostart/org.koon.Hub.Watch.desktop`, the Kōon Desktop from its Wayfire session `autostart`.

It also warns about hardware trouble, with advice on what to do:

- **Overheating:** CPU or GPU above 90 °C for about half a minute, with **Use Power Saver** where power profiles are available;
- **Memory pressure:** RAM and swap nearly exhausted, naming the program that uses the most;
- **Drive health:** S.M.A.R.T. warnings reported by UDisks2.

Heat and memory warnings are notifications only, so no window opens over a game; **Show Details** opens the window.

## Install from an ISO

### Download from GitHub Releases (recommended)

Each release, from `v0.1.2` on, has one ISO per edition: `koon-kde-45-x86_64.iso` and `koon-shell-45-x86_64.iso`, and from `v1.2.2.3` on also `koon-gnome-45-x86_64.iso` and `koon-cosmic-45-x86_64.iso` (45 is the Fedora release). Open the [Releases page](https://github.com/egehansimarikk/koon-os/releases) and download **all** `.part-*` files of the edition you want, plus its `.sha256` file, into one folder. GitHub limits release files to 2 GB, so each ISO is split. Put the parts back together and verify them (for another edition, write `koon-shell`, `koon-gnome` or `koon-cosmic` instead of `koon-kde`):

```bash
# Linux / macOS (on macOS, use: shasum -a 256 -c koon-kde-45-x86_64.iso.sha256)
cat koon-kde-45-x86_64.iso.part-* > koon-kde-45-x86_64.iso && sha256sum -c --ignore-missing koon-kde-45-x86_64.iso.sha256
```

```powershell
# Windows (PowerShell); compare the hash with the .iso line of the .sha256 file
cmd /c copy /b koon-kde-45-x86_64.iso.part-* koon-kde-45-x86_64.iso
Get-FileHash koon-kde-45-x86_64.iso -Algorithm SHA256
```

**Update channels.** Pushes to main, the daily build and successful kernel notifications target only `testing`. For a hotfix, run **build** with the exact Copr `kernel_version`. Use the digest map from the successful build summary. After testing all four editions, run **promote-stable** on main. Leave `source` at `testing` for the current set or provide a JSON object mapping `kde`, `shell`, `gnome` and `cosmic` to the tested `sha256:…` digests. A mismatch stops promotion. Promotion copies the same manifests to `stable` and `latest` without rebuilding, then starts **build-iso** from `stable`.

A run that publishes a release, or builds the `stable` images, also uploads each edition's whole ISO to the website's download server, as `koon-os-kde-x86_64.iso`, `koon-os-koon-shell-x86_64.iso`, `koon-os-gnome-x86_64.iso` or `koon-os-cosmic-x86_64.iso` (needs the `VDS_SSH_KEY` secret).

A release is published when a `v*` tag (for example `v0.1.2`) is pushed, or when **build-iso** is run by hand with a `release_tag`. It stays a draft until every edition's ISO is uploaded. Releases before `v0.1.2` have a single KDE ISO named `koon-os-kde-<tag>.iso` with `.part00` files and `SHA256SUMS.txt`.

### Or build the ISO yourself

1. Make sure the `build` workflow has published the images and the packages are public.
2. On GitHub, open **Actions → build-iso → Run workflow**. Choose the `edition`: `all` (every edition), `kde`, `shell`, `gnome` or `cosmic`. A tag push always builds all of them. Leave `release_tag` empty to get artifacts only.
3. Download the artifact of the edition you want from the finished run (`koon-kde-45-x86_64-iso`, `koon-shell-45-x86_64-iso`, `koon-gnome-45-x86_64-iso` or `koon-cosmic-45-x86_64-iso`). You need to be signed in to GitHub, and the artifacts expire after the number of days you chose.
4. Unzip it and check it with `sha256sum -c koon-kde-45-x86_64.iso.sha256` (or the file of your edition).

### Write the ISO to a USB drive

Use **[Fedora Media Writer](https://fedoraproject.org/workstation/download)** (Windows, macOS and Linux; on Linux also `flatpak install flathub org.fedoraproject.MediaWriter`). Choose **Select .iso file** at the bottom of its start screen. It is the most compatible tool for Kōon OS. The hybrid OSTree/bootc installer can fail when a tool writes it in file-copy mode, so with Rufus you must pick **DD Image mode**. Ventoy is not recommended.

With Secure Boot on, the installer of every edition queues the key for enrolment. At the next boot, select **Enroll MOK** and enter `koonos`.

On an installed Kōon OS you can queue the key again with `ujust koon-secureboot` (every edition) or Kōon Welcome's **Enroll Key** button (password `koonos`). `ujust enroll-secure-boot-key`, which the base image defines with the password `bluebuild`, runs `ujust koon-secureboot` in Kōon OS, so its password is `koonos` too.

**User account:** the installer of the Shell and COSMIC Editions has a **Create Account** screen; create your account there. In the KDE and GNOME Editions you create it at the first boot instead (plasma-setup, GNOME Initial Setup). If an installed Shell or COSMIC Edition has no user account (for example, you set only a root password), it asks for a user name and password on the text console before the login screen, in Turkish or English, and creates an administrator account. A Shell system installed from an older ISO without an account gets this question once it boots an updated image. If you only use network accounts, turn it off with `sudo systemctl mask koon-firstboot-user.service`.

After the first boot, run `ujust koon-kargs` if kernel arguments are missing, then reboot.

## Notes

- **Audio:** the rate changes when the audio graph is idle. Play something, then run `ujust koon-audio status` to see the rate your sound card is using. If you hear crackles, use `ujust koon-audio safe`.
- **WebHID:** use [Prism](#prism) or another Chromium-based browser. A Flatpak browser also needs device access, which you can grant in Flatseal ("All devices"). This widens its sandbox. If your device is not detected, add its ID to `/etc/udev/rules.d/99-webhid.rules`.
- **Device security:** the base image includes a `92-viia.rules` file that makes every `hidraw` device, including all keyboards, readable and writable by any user. Kōon OS disables it with an empty file of the same name in `/etc/udev/rules.d/`. Deleting that file restores the broad access, which is not recommended.

## Development

```
recipes/common.yml            shared core for all editions, including Kōon Hub, Welcome, DSP, Store and Prism
recipes/koon-kde.yml          KDE Edition: Plasma, apps, Flatpaks, kernel arguments
recipes/koon-shell.yml        Shell Edition: Wayfire, koon-shell, Kōon Files and Disk, greetd, Flatpaks, kernel arguments
recipes/koon-gnome.yml        GNOME Edition: Silverblue base, Flatpaks, kernel arguments
recipes/koon-cosmic.yml       COSMIC Edition: COSMIC, cosmic-greeter, Flatpaks, kernel arguments
files/system/                 overlay for every edition, copied to / (etc, usr)
files/kde/, files/shell/,     each edition's own overlay
files/gnome/, files/cosmic/
files/firstboot/              first-account guard for the Shell and COSMIC Editions
files/scripts/                build steps (kernel, initramfs, NVIDIA, Kōon apps, Prism, boot splash, OS name)
apps/                         source code of the Kōon apps, one Cargo workspace
files/apps/                   the compiled apps, made by apps/build.sh (not in Git)
branding/                     artwork generator and wallpaper source
.github/workflows/build.yml      compile the apps; build, sign and publish every edition's image
.github/workflows/build-iso.yml  every edition's installer ISO and the release
.github/release-notes.md      release notes template
.github/scripts/              names the installer on the finished ISO
```

To add an edition such as Hyprland:

1. Create `recipes/koon-hyprland.yml` with `name: koon-os-hyprland` and a suitable base image.
2. Add a `files/hyprland/` overlay with `usr/share/koon-os/edition` (`hyprland`) and `usr/share/ublue-os/just/61-koon-edition.just` (with the stand-ins the GNOME and COSMIC Editions have), and add the edition to `files/scripts/koon-branding.sh` and `.github/scripts/koon-iso-branding.sh`.
3. Add the desktop's modules, then put `- from-file: common.yml` **last**. If nothing in the desktop creates the first user account, also copy `files/firstboot/`, enable `koon-firstboot-user.service` (as `koon-shell.yml` and `koon-cosmic.yml` do) and let the ISO show the account screen (the `case` in `koon-iso-branding.sh`).
4. Add `koon-hyprland.yml` to the matrix in `.github/workflows/build.yml`, and the edition to `.github/workflows/build-iso.yml` and the release notes.

Each edition is published as its own image: `ghcr.io/egehansimarikk/koon-os-hyprland:latest`.

The shared core expects what the BlueBuild base images provide, such as `bootc` and the `blujust` recipes.

The artwork is generated by code. Edit `branding/generate.py`, then run `branding/render.sh` (needs `python3` and `rsvg-convert`) to rebuild the SVG and PNG files.

The Kōon apps are Rust programs. `build.yml` tests and compiles them once for all editions, and again only when something in `apps/` changes; [apps/AGENTS.md](apps/AGENTS.md) explains how to work on them. To build an image yourself, run `apps/build.sh` first: the recipes only copy the programs from `files/apps/`. Run it on a system whose glibc is not newer than the image's, such as a `fedora:45` container.

Validate a recipe before pushing. The validator also checks the included `common.yml`.

```bash
bluebuild validate recipes/koon-kde.yml
bluebuild validate recipes/koon-shell.yml
bluebuild validate recipes/koon-gnome.yml
bluebuild validate recipes/koon-cosmic.yml
```

To verify an image from a clone of this repository:

```bash
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-kde:latest
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-shell:latest
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-gnome:latest
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-cosmic:latest
```

## License

The Kōon apps, everything in `apps/`, are licensed under GPL-3.0-or-later; each has its `LICENSE` file. The rest of this repository is licensed under [Apache-2.0](LICENSE).
