# Changelog

All notable changes to Kōon OS are documented in this file.

## v1.2.3.2

- **Steam** ships as an RPM with GameMode, MangoHud, controller rules and 32-bit graphics libraries in all editions. Existing Flatpak installations and their data stay in place.
- **Shell Edition** uses Hyprland 0.57.2 with Kōon Shell 0.1.13 and greetd. The launcher resolves Steam icons with spaces and the panel starts the tray before user applications.
- Kōon Hub 0.2.2 uses native Steam. The first Shell login migrates supported settings and marked startup apps, preserving the original Wayfire files. Custom plugins and arbitrary shell scripts remain in the old directory.

## v1.2.3.1

- **Prism 0.1.4 replaces Kōon Browser** as the default browser in all four editions, and takes its place in the Shell Edition's dock and the KDE Edition's macOS 26 docks. Kōon Browser's bookmarks, history and logins do not move over; its files stay in your home folder. A macOS 26 dock you already have keeps a dead Kōon Browser icon: remove it and pin Prism.
- **Protected video and codecs:** Prism downloads Widevine by itself, without asking. H.264 and AAC are a download you can turn on in Prism's settings.
- **Kōon Hub and Kōon Welcome (`koon-apps v0.2.1`):** Kōon Hub no longer installs Widevine; it has read-only **Media & Codec Status** and **Graphics & GPU Drivers** cards. Kōon Welcome has an **Import Browser Data** card that opens Prism.
- **Kōon Store `v0.1.2`** is now part of every edition, next to the desktop's own software center where there is one.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.3.1"`.

## v1.2.3.0

- **Kōon kernel (every edition):** [`7.3.8-300.koon.fc45`](https://github.com/egehansimarikk/koon-kernel) replaces Fedora's kernel, with the BORE scheduler, a 1000 Hz tick, full preemption, NTSYNC and `sched_ext`. NVIDIA's open modules (`620.85.02`) are rebuilt for it.
- **New Secure Boot key:** the kernel and NVIDIA modules are now signed with Kōon OS's own key instead of BlueBuild's. **With Secure Boot on, enrol it before you restart into the update**, or the new system does not start. A notification reminds you, and background updates pause, on systems that received the image carrying only the certificate.
- **Kōon Welcome and Kōon Hub (`koon-apps v0.2.0`):** both use a new Material You interface. Kōon Welcome is now the same window in all four editions; it replaces the KDE Edition's earlier one and koon-shell's. In the Shell Edition, the keyboard layout is in Kōon Settings and the session language is `LANG=` in `~/.config/koon/wayfire/environment`.
- **Kōon DSP replaces EasyEffects and JamesDSP.** It is part of the image, in the docks and panels, and `ujust koon-audio-eq` turns it on. The two Flatpaks that earlier images installed are removed once, at the first boot after the update (`koon-dsp-migration.service`). Their presets stay in `~/.var/app/`, copies you installed for your account only (`--user`) are left alone, and if you install one again it stays; do not run it together with Kōon DSP.
- **Kōon DSP also replaces Kōon Audio** in the Shell Edition. *Advanced audio settings* in Quick Settings opens it. An equalizer that Kōon Audio had switched on is removed at the next login, because nothing could switch it off any more; its settings stay in `~/.config/koon/audio-eq.json`.
- **NVIDIA cards older than Turing** (GTX 10 series and earlier) now switch to `nouveau` by themselves: the first boot sets it up and it works from the next reboot. `ujust enable-nouveau` and `ujust disable-nouveau` do it by hand.
- **KDE Edition: macOS 26 Dark and Light, polished.**
  - **Glass windows:** both themes use the MacTahoe Kvantum widgets (MacTahoe Dark for the dark theme), with see-through, blurred windows.
  - **Floating dock:** as wide as its icons, with your apps and the Trash; it hides while a window is maximised or moved onto it. If you got Crystal Dock through an earlier image update, it is gone: at your next login Kōon OS removes its autostart entry, and if you use a macOS 26 theme and have no bottom panel, adds the new dock.
  - **Traffic-light buttons in GTK apps too:** GTK 3 and 4 apps get close, minimise and maximise on the left under these themes, and back on the right with Kōon OS Dark.
- **Fixed:** `ujust koon-secureboot` did not notice that a key was already enrolled.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.3.0"`.

## v1.2.2.9

- **Shell Edition on Wayfire (`koon-shell v0.1.7`):** the Kōon Desktop and its login screen now run on the [Wayfire](https://wayfire.org) compositor, which replaces the previous one. Windows open and close with short zoom animations, **Alt+Tab** is a 3D switcher, **Super+Tab** shows every workspace, **Super+W** every window of the current one, and there are four workspaces (**Super+1…4**). The screens switch off after 15 idle minutes through Wayfire itself, so `wlopm` is no longer installed. At your first login after the update, `~/.config/koon/wayfire/` is created with the new defaults; your language, keyboard layout, wallpaper and other variables are taken over from the old `environment` file. Shortcuts or startup programs you added to the previous compositor's files are not carried over: add them to `~/.config/koon/wayfire/wayfire.ini` or `autostart`.
- **KDE Edition: macOS 26 Dark and Light.** Two optional global themes, built on the MacTahoe themes: a translucent menu bar with the global menu, a floating dock that moves away from windows, title bar buttons on the left, blur and Magic Lamp. Kōon OS Dark stays the default. Picking Kōon OS Dark with its layout now also puts the title bar buttons back on the right, which it did not do before.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.9"`.

## v1.2.2.8

- **Power profiles (every edition):** `tuned` with `tuned-ppd` is set up in every edition and replaces power-profiles-daemon in the Shell Edition. **Performance**, **Balanced** and **Power Saver** are all offered, also in virtual machines and on laptops without ACPI platform profiles (many Clevo models).
- **Responsiveness (every edition):** zram swap is compressed with zstd, `vm.swappiness` is `180` and `vm.page-cluster` is `0`. Each drive gets the I/O scheduler that suits it: `none` for NVMe, `mq-deadline` for SSDs and SD cards, `bfq` for hard disks. Bluetooth audio turns on SBC-XQ, mSBC (wideband calls) and hardware volume.
- **Hardware video decoding (every edition):** Firefox and Kōon Browser decode video on the GPU (VA-API); Kōon Browser also runs natively on Wayland. On NVIDIA, `NVD_BACKEND=direct` and `MOZ_DISABLE_RDD_SANDBOX=1` are set while the driver is loaded. The drivers (Mesa with every codec, Intel iHD and i965, nvidia-vaapi-driver) were already in the image; the build now checks them.
- **`ujust setup-gpu`:** also shows which GPU drives the desktop and the screens, what each GPU decodes in hardware, and recognises NVIDIA cards older than Turing (GTX 16 / RTX 20), which the image's driver does not support, with the command that lets `nouveau` drive them.
- **Shell Edition (`koon-shell v0.1.6`):** one terminal and one file manager: kitty replaces foot, and Nautilus (with File Roller, Sushi previews, phones over MTP and Windows shares) replaces PCManFM-Qt and opens folders; File Roller replaces LXQt Archiver. The launcher stays loaded, so **Super** opens it at once; a night light (wlsunset) follows sunset and sunrise; title bars are darker with an accent-coloured border. GTK apps default to the dark theme (adw-gtk3-dark, Papirus-Dark icons). fish, fuzzel, cliphist and JetBrains Mono are installed too. Existing accounts got the new shortcuts, startup programs, root menu and window theme through the compositor config migration of that release (schema 4).
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.8"`.

## v1.2.2.7

- **Update notice (every edition):** once a day `koon-auto-update.timer` stages the newest image, as the background update already did, and sends a desktop notification when one is waiting (once per image). It never restarts the system.
- **Kōon Hub (`koon-apps v0.1.7`):** it tracks the apps you installed from files or GitHub, checks their releases for updates and swaps in the new build with a rollback if it fails. A new **Kōon Picks** tab installs Nocturne and Neiro in one click. Uninstalling removes the menu entry, icons and leftovers.
- **Shell Edition (`koon-shell v0.1.5`):** the screen switches off after 15 idle minutes (`wlopm` is installed for it), a low battery (under 15 %) sends a warning, Kōon Settings has a Shortcuts page, and Quick Settings shows the output sample rate. Existing accounts got the new idle block through the compositor config migration of that release (schema 3).
- **`ujust setup-gpu`:** a read-only check of the GPU, the NVIDIA driver and, on hybrid laptops, switching tools. `ujust setup-gaming` now also checks `vm.max_map_count`.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.7"`.

## v1.2.2.6

- **Fixed: logging in to the Shell Edition.** After the password, the login screen came back instead of the Kōon Desktop.
- **Kōon Hub (`koon-apps v0.1.6`):**
  - It installs apps from `.AppImage` files and from `.tar.gz`, `.tar.xz` and `.tar.zst` archives, and uninstalls them. An AppImage is extracted, so it needs no FUSE (`libfuse.so.2`). Installed apps get a menu entry and icon.
  - It checks for system and Flatpak updates in the background and notifies you, with a tray icon where the desktop has a tray. This starts at login in the KDE, GNOME and COSMIC Editions, not in the Shell Edition.
  - It installs a certificate into the system and into your browsers (Firefox, Chromium and Kōon Browser). The `nss-tools` package it needs for the browsers is now in every edition.
- **Kōon Browser 0.1.2:** **Make default** in its settings works, and system settings now offer it as a default browser.
- **Boot menu:** the entries are taller and further apart, so they do not overlap.
- **`ujust setup-audio`:** its profile now runs at 24-bit / 48 kHz by default instead of 192 kHz, still switching up to 192 kHz. If you used it before, run it once more.
- **fastfetch:** a fuller layout and a new Kōon OS logo, which image updates now keep current. An account that already has `~/.config/fastfetch/config.jsonc` keeps its old layout until that file is removed.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.6"`.

## v1.2.2.5

- **Fixed: Flatpak setup on the Shell, GNOME and COSMIC Editions.** Kōon Hub's **Gaming Setup** and **Multimedia Codecs** cards (`ujust setup-gaming`, `ujust setup-codecs`) could fail with "remote flathub not found" until the first Flatpak setup after boot had run with a network. These editions now add the Flathub remote at boot from a copy in the image, without a network, and both commands add it themselves if it is still missing (in every edition).
- **Audio and video out of the box:** GStreamer's base, good, bad-free and libav plugins are in every edition, so GStreamer apps play FLAC, AAC and ALAC up to 24-bit / 192 kHz without extra installs.
- **Nocturne:** Kōon Hub has a new **Nocturne** card (in **System & Maintenance**) that installs, reinstalls or updates it without a terminal. It runs the new `ujust install-nocturne`, which installs the latest [Nocturne](https://github.com/egehansimarikk/Nocturne) (a Deezer desktop client) into `~/.local`, without a password. WebKitGTK 4.1, which it needs, is now in every edition.
- **Kōon Browser 0.1.1** (and `koon-apps v0.1.3`): it can now tell whether it is the default browser and set itself as one, and the bookmark bar shows on every tab by default (Ctrl+Shift+B hides it).
- **Boot menu:** always shown, for 8 seconds, in every edition, instead of being hidden or shown for 1 second.
- **Build check:** the Shell Edition's build fails if a wallpaper setting (desktop, login or lock screen) names a missing picture.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.5"`.

## v1.2.2.4

- **Kōon Hub in all four editions** (KDE, GNOME, COSMIC and Shell), from `koon-apps v0.1.2`. Its **System & Maintenance** tab shows the running, staged and previous system images, updates the system, rolls it back and queues the Secure Boot key, without a terminal.
- **Error and health alerts:** `koon-hub --watch-errors` starts at login. A notification and a window tell you what is wrong, with a button that tries to fix it:
  - a network, Bluetooth, audio or NVIDIA power service that failed: **Restart Service** (system services ask for your password);
  - a failed background update: **Retry Update** or **Rollback OS**;
  - low disk space: **Clean Caches**, which removes unused Flatpak runtimes and old system logs and leaves your files alone;
  - an NVIDIA driver that Secure Boot rejected: **Enroll Secure Boot Key**; one that fails for another reason: **Rollback OS**.
- **Game launchers:** Kōon Hub's **Apps & Gaming** tab installs and uninstalls Steam, Heroic Games Launcher, Lutris and ProtonUp-Qt from Flathub.
- **Hardware warnings:** the watcher also warns about overheating, memory that is nearly exhausted and drive health problems.
- **Kōon Browser 0.1.0 in all four editions**, next to Firefox.
- **Languages and icons:** Kōon Hub and Kōon Browser speak English, Turkish, German, Russian, French, Spanish and Japanese (the last five have not been reviewed by native speakers). Each Kōon app has its own icon.
- **Update and roll back with `ujust`:** the new `ujust koon-rollback` returns to the previous image, and `ujust koon-update` now uses `bootc upgrade`. Background updates only download and stage; the system never reboots by itself.
- **Shell Edition: existing accounts get new compositor defaults** (schema 2), including the error watcher. A file you edited is first saved as `<name>.bak.<date>-<time>`, then replaced, and a notification says where; copy your changes back from the backup. Pointer and touchpad settings from Kōon Settings are kept, and symbolic links are left alone.
- **Fixed: Secure Boot key enrolment.** In `v1.2.2.3`, `ujust koon-secureboot` could not read the key and reported it as missing.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.4"`.

## v1.2.2.3

- **New: the GNOME Edition** (`koon-os-gnome`): GNOME as Fedora Silverblue ships it. You create your account at the first boot (GNOME Initial Setup).
- **New: the COSMIC Edition** (`koon-os-cosmic`): System76's COSMIC desktop from Fedora's packages, with its own login screen. The installer asks for your account, and a system installed without one asks at the first boot.
- **Four installer ISOs:** each release has one per edition, and run by hand, build-iso's `edition` input also takes `gnome` and `cosmic`.
- **Version:** `/etc/os-release` now says `IMAGE_VERSION="1.2.2.3"`.

## v0.1.2.2

- **Version in the system:** `/etc/os-release` records the Kōon OS version as `IMAGE_VERSION="0.1.2.2"`. `VERSION_ID` stays Fedora's.
- **Shell Edition: a user account is always there.** The installer shows the account screen, and a system installed without an account asks for one at the first boot.
- **Shell Edition: `koon-shell v0.1.4`.** **Kōon Settings** (`koon-settings`): appearance, panel and dock, displays, keyboard, network and Bluetooth, and an About page with Secure Boot key enrolment. A display layout applied there is kept at the next login, and the accent colour follows the wallpaper picked in Kōon Wallpapers. `wl-clipboard`, `wlr-randr` and `kanshi` are installed for copying from the launcher, display settings and saved monitor layouts.
- **Shell Edition: the Kōon apps** (`koon-apps v0.1.0`): Kōon Hub, Performance, Audio, Capture, Clipboard and Wallpapers.
- **Shell Edition shortcuts changed:** **Print** now selects a region and **Shift+Print** takes the whole screen (they were the other way round), **Super+V** opens the clipboard history, and reloading the compositor moved to **Super+Ctrl+R**.
- **One Secure Boot password: `koonos`.** `ujust enroll-secure-boot-key` now runs `ujust koon-secureboot`, so every button and command uses the same password as the installer.
- **`build-iso`:** run by hand, the `edition` input builds one ISO (`kde` or `shell`) or both (`all`).
- **KDE Edition: Kōon Dark in koon-shell's colours.** The night `#0b0e17` surfaces and sky blue `#38bdf8` accent of the Shell Edition, flat title bars, blur behind panels and menus, a translucent Konsole and double-click to open. **Meta+Space** opens KRunner. Run `ujust koon-defaults` to apply this to an existing account (add Meta+Space in **System Settings > Keyboard > Shortcuts > KRunner**).
- **`ujust setup-gaming`** also installs Heroic, ProtonUp-Qt and Vesktop. **New in both editions:** `ujust setup-codecs` installs VLC.

## v0.1.2.1

- **Shell Edition: `koon-shell v0.1.2`.** A system tray in the panel (StatusNotifierItem: Steam, Discord, VPN clients…), the `koon-welcome` window at first login, and a locked-down login screen: the compositor runs the greeter with no shortcuts, so **Super+Enter** cannot open a terminal there. The boot splash, login screen, lock screen and desktop now share the Kōon OS wallpaper and its night colour. Text editor, image viewer, media player, archive manager and process monitor are installed.
- **KDE Edition: Kōon OS Deepin, redesigned.** Kōon Dark colours under glass: a 46 px floating, translucent dock with blur behind it, a compact Kickoff menu, the dark KvGnomeDark Kvantum theme and Papirus-Dark icons. Picking it in **System Settings > Global Theme** now applies the Kvantum theme and KWin effects at once, without logging out.
- **New commands in both editions:** `ujust setup-gaming`, `ujust setup-audio` and `ujust setup-dev`.
