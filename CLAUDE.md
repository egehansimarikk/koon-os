# CLAUDE.md

Rules for coding sessions in `egehansimarikk/koon-os`. User documentation is in `README.md` and `README.tr.md`.

## 1. Project identity and stack

Kōon OS is an immutable Fedora Atomic distribution built with [BlueBuild](https://blue-build.org), in four editions (KDE and Shell since v0.1.2, GNOME and COSMIC since v1.2.2.3; current version v1.2.2.3; the Shell Edition pins koon-shell `v0.1.4` and koon-apps `v0.1.0`). Each has its own image and ISO:

| Edition | Recipe | Image | Base (`image-version: latest`) |
|---|---|---|---|
| KDE Edition (KDE Plasma 6, Wayland) | `recipes/koon-kde.yml` | `ghcr.io/egehansimarikk/koon-os-kde` | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open` |
| Shell Edition (Kōon Desktop: koon-shell on labwc) | `recipes/koon-shell.yml` | `ghcr.io/egehansimarikk/koon-os-shell` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` (no desktop) |
| GNOME Edition (GNOME, Wayland, as in Silverblue) | `recipes/koon-gnome.yml` | `ghcr.io/egehansimarikk/koon-os-gnome` | `ghcr.io/blue-build/base-images/fedora-silverblue-nvidia-open` |
| COSMIC Edition (COSMIC from Fedora's packages) | `recipes/koon-cosmic.yml` | `ghcr.io/egehansimarikk/koon-os-cosmic` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` (no desktop) |

- **Never rename the images.** Installed systems update from these names. (`ghcr.io/ublue-os/base-nvidia-open`, `fedora-base-nvidia-open` and `fedora-silverblue-nvidia-open` do not exist, and Universal Blue's NVIDIA images stopped updating on 2026-11-07; every base is BlueBuild's, so they share the kernel modules and Secure Boot key.)
- **Bases:** Fedora 45 as of December 2026; all of them move to new Fedora releases by themselves.
- **Recipes:** one per edition, plus `recipes/common.yml` (core shared by every edition, included last).
- **Layout:** `files/system/` (every edition) is copied to `/` by `common.yml`; `files/kde/`, `files/shell/`, `files/gnome/` and `files/cosmic/` (each edition's own) are copied by the edition's recipe first. `files/firstboot/` (the first-account guard, see Shell Edition) is copied only by `koon-shell.yml` and `koon-cosmic.yml`. Build scripts are in `files/scripts/`. Packages are installed with the `dnf` module.
  - Put a file in `files/system/` only if every edition uses it. KDE and Plasma files go to `files/kde/`, Kōon Desktop files to `files/shell/`. A file only some editions use goes to a shared overlay that their recipes copy, as `files/firstboot/` does.
  - Each edition overlay ships `usr/share/koon-os/edition` (`kde`, `shell`, `gnome` or `cosmic`; read by `koon-branding.sh`) and `usr/share/ublue-os/just/61-koon-edition.just`.
- **Keep the KDE Edition Plasma only.** labwc, koon-shell, koon-apps, greetd and their tools belong in `koon-shell.yml`, never in `koon-kde.yml`. The GNOME and COSMIC Editions stay stock desktops: no Kōon theme, welcome window, koon-shell, koon-apps or Plasma packages in `koon-gnome.yml` or `koon-cosmic.yml`.
- **Theme (KDE Edition):** global theme `org.koonos.desktop`, colour scheme `KoonDark.colors`, Plymouth theme `koon` (not `koon-os`), Konsole `Koon.profile` and `Koon.colorscheme` (opacity 0.88 with blur). The KDE Edition's login screen is Plasma Login Manager. SDDM is installed in no edition, so never add SDDM theme files.
  - `KoonDark.colors` and `Koon.colorscheme` use koon-shell's palette from its `crates/koon-core/src/theme.rs` (base `#0b0e17`, glass `#0f1422`, surface `#141a2b`, hover `#1e2639`, accent sky `#38bdf8`, indigo `#6366f1`). Keep them in step with it. Header and Window share `#0f1422`, which gives flat title bars: Breeze 6 has no separator or size-grip setting. The logo, wallpapers, Plymouth and GRUB keep the violet and cyan brand.
  - New-account defaults are in `files/kde/etc/skel/.config/` (`kdeglobals` with double-click, `kwinrc` with blur, contrast and `AllowTearing`, `breezerc`, `konsolerc`, `kglobalshortcutsrc` with Meta+Space for KRunner). `koon-defaults` merges all but `kglobalshortcutsrc`, which kglobalaccel would overwrite. Keep `SingleClick` the same in `kdeglobals` and `org.koonos.desktop`'s `defaults`.
  - KDE Connect: the base's default firewall zone `FedoraWorkstation` opens 1025-65535, so no `firewall-offline-cmd` is run. It would copy the zone to `/etc` and hide Fedora's later changes.
- **Welcome app (KDE Edition only, `files/kde/`):** `/usr/bin/koon-welcome` (PySide6, Turkish and English). Its four cards run `koon-gaming`, `koon-audio`, `koon-dev` and `koon-kargs` in Konsole through `/usr/libexec/koon/run-recipe`.
  - A new card must be added to `RECIPES` and both `STRINGS` tables in `koon-welcome`, and to the allowlist in `run-recipe`.
  - `ujust koon-defaults` is a terminal command, **not** a card. So are `koon-audio-eq` and `koon-secureboot` (the latter is allowlisted for the Secure Boot row).
  - The window rebuilds itself when the `TR / EN` button is pressed, so every visible string must come from `STRINGS` through `self.t`, and widget state that must survive a rebuild is kept in `state_texts` and `shown_results`.
  - The Shell Edition's `/usr/bin/koon-welcome` is a different program, from the koon-shell release. Never put the KDE one in `files/system/`.
- **Kōon OS Deepin (KDE Edition):** global theme `org.koonos.deepin` (Kōon Dark glass: `KoonDark`, Papirus-Dark, Kvantum `KvGnomeDark` from `kvantum-data`, blur, 46 px floating translucent dock with Kickoff). `ujust layout-deepin` (`/usr/libexec/koon/layout`) applies it with the preset in `usr/share/koon-os/presets/deepin-style`. A global theme cannot set Kvantum's file or KWin effect settings, so `/usr/libexec/koon/kvantum-sync` merges the same preset when the theme changes: at login (autostart) and through the user unit `koon-theme-sync.path` (watches `~/.config/kdeglobals`, enabled globally in `koon-kde.yml`). Keep the theme's `defaults`, the preset and these scripts in step.
- **Commands:** `ujust` recipes for every edition are in `files/system/usr/share/ublue-os/just/60-koon.just`. Edition-specific ones are in each overlay's `usr/share/ublue-os/just/61-koon-edition.just`, which the justfile imports.
  - The KDE file has `koon-welcome`, `koon-defaults`, `layout-deepin` and `layout-default`. The Shell file's `koon-welcome` opens koon-shell's welcome window; its other three are `[private]` stubs that print a note and exit 0, so they never fail there. The GNOME and COSMIC files have all four as such stubs (they have no welcome window). A new KDE-only recipe needs a stub in each of the other three files.
  - **Atomic maintenance:** `koon-update` (`bootc upgrade`, then `flatpak update -y`) and `koon-rollback [yes]` (`bootc status`, a typed `yes`, then `bootc rollback`) are in `60-koon.just`. Without a terminal `koon-rollback` changes nothing unless given `yes`. It stops `bootc-fetch-apply-updates.timer` and its service before the rollback, in the same elevated shell, so an update cannot be staged over it before the reboot; keep that.
  - A recipe that needs root picks `elevate=sudo` when stdin is a terminal and `pkexec` otherwise (`koon-gaming`, `koon-update`, `koon-rollback`, `koon-secureboot`). `koon-dev`'s `sudo` runs inside the container.
  - `setup-gaming` (Steam, Heroic, ProtonUp-Qt and Vesktop Flatpaks, NVIDIA Flatpak GL extension, shader-cache overrides, then `koon-gaming`), `setup-audio` (`~/.config/pipewire/pipewire.conf.d/99-koon-hifi.conf`, 192 kHz), `setup-dev` (calls `koon-dev`) and `setup-codecs` (VLC Flatpak) are in `60-koon.just`, not in the root justfile, which only holds the `enroll-secure-boot-key` override. `koon-audio` multiplies its buffers by 4 while `99-koon-hifi.conf` exists; keep that file name in both recipes.
- **Shell Edition:**
  - `files/scripts/koon-shell.sh` installs the koon-shell release (`koon-shell-linux-x86_64.tar.gz`, `v0.1.4`) with its `VERSION` and `SHA256` pinned. Change both together to update; the `.sha256` asset alone proves nothing, since it comes from the same place. The script fails if the archive holds anything but directories and files under `usr/` plus `etc/pam.d/koon-lock` (which it requires), or a file that already exists. It checks that the eight programs (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-lock`, `koon-greeter`, `koon-welcome`, `koon-settings`) and `start-koon-desktop` are mode `0755`, that `usr/share/applications/koon-settings.desktop` is there, mode `0644`, with `Exec=koon-settings`, that the greeter's kiosk config `/usr/share/koon/labwc-greeter.xml` is there, mode `0644`, and has its own bindings without `<default />` (comments stripped first), and the SELinux types with `matchpathcon`: `bin_t`, `usr_t` (session file, kiosk config, `koon-settings.desktop`), and `etc_t` for the PAM file (SELinux is off in the build container, so `restorecon` cannot label; files are labelled from the policy at commit and deploy).
  - koon-shell `v0.1.4` works with koon-apps (panel badges, Quick Settings rows), defaults to `accent = "auto"` (follows `koon-wall`; do not pin an accent in `/etc/xdg/koon/shell.toml`), saves display layouts for `kanshi`, and changes shortcuts (`Print` region, `Super+V`, reload `Super+Ctrl+R`). `~/.config/koon/labwc/` is seeded only once; existing accounts get later changes to `rc.xml` and `autostart` through the labwc config migration (below).
  - **labwc config migration:** `files/scripts/koon-labwc-migration.sh` (a `script` module after the `files` and `chmod` modules in `koon-shell.yml`) copies the release's `rc.xml` and `autostart` to `/etc/xdg/koon/labwc/` with `.version`, and sets `Exec=/usr/libexec/koon/koon-session` in `koon-desktop.desktop` (the file keeps its name for the greeter's `default_session`). `koon-session` runs `/usr/libexec/koon/labwc-migrate` before `start-koon-desktop`; a failure there must never stop the login. Do not turn it into a systemd user service: greetd starts the session directly, so it would race labwc.
    - `.version` is `SCHEMA` in the build script, a counter for changes to those two files. **Do not use the Kōon OS version:** every release would back up and replace customised files.
    - **A new koon-shell that changes either file fails the build** until `SCHEMA` is raised, both checksums in the script are updated and the new lines are added to `files/shell/usr/share/koon-os/labwc-stock.sha256`. Never remove old lines there: they mark unedited files.
    - Behaviour (keep the READMEs in step): nothing when the account's `.version` is not older (also after a rollback); without `rc.xml` only the stamp is written, so `start-koon-desktop` still seeds every file (it overwrites an own `autostart`, which is backed up first); stock files are replaced; edited files are backed up as `<name>.bak.<timestamp>` and replaced; symlinks are left. A non-stock `<libinput>` element (Kōon Settings) is carried into the new `rc.xml`, without a backup if it is the only change. `environment` is user data (`koon-welcome`, Kōon Settings): never overwrite it.
    - The notice waits in `~/.config/koon/labwc/.migration-notice` until `labwc-migrate --notify` can send it (Turkish or English).
  - koon-shell `v0.1.3` adds the settings app `koon-settings` (Kōon Settings, with its `.desktop` entry; its About page's Secure Boot button runs `ujust enroll-secure-boot-key`). It uses `wl-clipboard` (`wl-copy`, in the launcher), `wlr-randr` (display page) and `kanshi` (saved monitor layouts; labwc forgets them), all three installed by `koon-shell.yml`. `v0.1.2` added a StatusNotifierItem system tray (in `koon-panel`), the welcome window `koon-welcome` (started by `start-koon-desktop` until `~/.config/koon/welcome-shown` exists; its Secure Boot button runs `ujust enroll-secure-boot-key`) and the greeter kiosk config. `v0.1.1` brought its own notification centre (`koon-notify`), Quick Settings and OSD (in `koon-panel`), lock screen (`koon-lock`, PAM service `/etc/pam.d/koon-lock`) and greeter (`koon-greeter`). Do not add `mako`, `swaylock` or `tuigreet` back. Quick Settings needs `bluez` and `power-profiles-daemon` (enabled by Fedora's presets); `swayidle` runs `koon-lock` when idle.
  - **koon-apps:** `files/scripts/koon-apps.sh` (after `koon-shell.sh`) installs the release (`koon-apps-linux-x86_64.tar.gz`, `v0.1.0`) the same way: `VERSION` and `SHA256` pinned (change both; `KOON_APPS_VERSION` and `KOON_APPS_SHA256` override them for a one-off build), and the archive must hold exactly the listed files. **Do not run its `install.sh`:** `--system` installs to `/usr/local` (under `/var`, not updated with the image) and it has no prefix option.
    - **labwc does not run XDG autostart.** The two entries in `/etc/xdg/autostart` do nothing here; koon-shell's labwc autostart starts `koon-clip --daemon` and `koon-wall --restore`, and the script fails if it no longer does.
    - `koon-hub` reads `/usr/share/ublue-os/just/60-koon.just` and runs `ujust setup-gaming`, `setup-codecs` and `koon-audio-eq` **without a terminal**. Keep those names and that path, and never rely on `sudo` asking in them: use `pkexec` when stdin is not a terminal, as `koon-gaming` does.
    - `koon-hub` offers `rpm-ostree install` for a missing `gamemode` or `mangohud`. Keep both in `common.yml` so that never appears.
    - Not installed (the apps probe for them): `swww`, `gpu-screen-recorder`, `wf-recorder`, `supergfxctl`.
  - Login: greetd runs `labwc -c /usr/share/koon/labwc-greeter.xml -s koon-greeter` (`files/shell/etc/greetd/config.toml`). Keep `-c`: without the kiosk config labwc's default bindings work on the login screen (Super+Enter opens a terminal). koon-shell's example copies the file to `/etc/greetd/`; here it is read from `/usr`, so image updates keep it current. greetd runs it as the user `greetd`, which Fedora's package creates. koon-shell's example says `greeter` (Arch's name); that user does not exist on Fedora. `greetd` is labelled `xdm_exec_t`. The greeter has no user config and reads `[greeter]` (`default_session = "koon-desktop"`) from `/etc/xdg/koon/shell.toml`. `greetd.service` is enabled with the `systemd` module.
  - Shell defaults: `files/shell/etc/xdg/koon/shell.toml` (read before koon-shell's own). Its `[lock]` and `[greeter]` `wallpaper`, and `KOON_WALLPAPER` from `files/shell/etc/profile.d/koon-wallpaper.sh` (greetd sources `/etc/profile`), all point to the `KoonOS` wallpaper, whose night colour `#0b0e17` matches Plymouth and GRUB. Keep them together.
  - **First account:** the greeter can only log in to an existing account, root is locked, and the Shell Edition has no first-boot wizard (the KDE Edition's base has `plasma-setup`, the GNOME Edition's GNOME Initial Setup). The COSMIC Edition has the same two layers (see COSMIC Edition). Keep both:
    - Installer: `.github/scripts/koon-iso-branding.sh` shows the account screen (see ISO below). A recipe or `files/` change does not affect the installer.
    - Installed system: `koon-firstboot-user.service` (in `files/firstboot/`, shared with the COSMIC Edition; enabled in `koon-shell.yml` and `koon-cosmic.yml`) runs `/usr/libexec/koon/firstboot-user` on tty1 before the login screen (`greetd.service` here, `cosmic-greeter.service` in the COSMIC Edition; both are in its `Before=`), and asks for an administrator account (Turkish or English) only if no account with UID 1000-60513 and a login shell exists. Keep the account creation a single `useradd` with the password hash, and do not add `Conflicts=` against the login screen.
    - Do not replace it with `initial-setup`: its GUI pulls in `anaconda-gui` and `weston`, and its unit does not check whether an account exists.
  - Everyday apps in `koon-shell.yml`: `featherpad`, `lximage-qt`, `mpv`, `lxqt-archiver` (with `zip`, `unzip`, `7zip`) and `qps`, besides `pcmanfm-qt`, `foot` and the Firefox Flatpak. Portals: `usr/share/xdg-desktop-portal/koon-portals.conf` (`XDG_CURRENT_DESKTOP=Koon`).
  - The base lacks the static Noto Sans fonts that `koon-grub-theme.sh` needs, so `koon-shell.yml` installs `google-noto-sans-fonts` and `google-noto-sans-mono-fonts`. Do not remove them. `koon-gnome.yml` and `koon-cosmic.yml` install them for the same reason.
- **GNOME Edition:** GNOME as Fedora Silverblue ships it, from the base, with GDM. GDM starts GNOME Initial Setup at the first boot when no account exists, so this edition, like the KDE Edition, has no `koon-firstboot-user` and its ISO keeps the account screen hidden. `koon-gnome.yml` lists `gnome-initial-setup` so that it stays if the base drops it; keep it.
- **COSMIC Edition:**
  - COSMIC comes from Fedora's repositories on the desktop-less base: the `cosmic-desktop` package group (`group-install`), plus `cosmic-session`, `cosmic-greeter`, `xdg-desktop-portal-cosmic`, PipeWire, NetworkManager, polkit, `upower`, `bluez` and the static Noto Sans fonts. The base already has `xdg-desktop-portal-gtk` and Firefox (RPM).
  - Power profiles: `cosmic-settings` requires `ppd-service`, and the group install picks `tuned-ppd`. **Do not add `power-profiles-daemon`** (unlike the Shell Edition): it conflicts with `tuned-ppd` and the `install` step fails.
  - Login: Fedora's `cosmic-greeter.service` (`Alias=display-manager.service`) runs greetd with `/etc/greetd/cosmic-greeter.toml` as the user `cosmic-greeter`; it is enabled with the `systemd` module (Fedora's presets enable it too). **Never enable `greetd.service` here** (the `greetd` package comes with `cosmic-greeter`): it is also `display-manager.service`.
  - First account: COSMIC Initial Setup (in the group) only runs inside an account, at its first login; Fedora's package does not create accounts, and the greeter cannot. So the Shell Edition's two layers apply: `koon-firstboot-user.service` from `files/firstboot/` (enabled in `koon-cosmic.yml`) and the ISO's account screen (`90-koon-cosmic.conf`). Keep both.
- **Artwork:** PNGs and logo SVGs are generated. Edit `branding/generate.py`, then run `branding/render.sh`. The login background and Plasma avatar go to `files/kde/`, the rest to `files/system/`.
  - That includes the six extra wallpapers (`KoonAurora` … `KoonDusk`, with their `metadata.json`) and the GRUB theme images. `KoonOS` stays the default wallpaper.
  - Keep new wallpapers flat and smooth: the six together are about 2.8 MB. Noise or photos would multiply that.
- **GRUB theme:** `usr/share/grub/themes/koon` (`theme.txt` is hand-written). `files/scripts/koon-grub-theme.sh` makes the `.pf2` fonts from Noto Sans at build time and fails if `theme.txt` names a missing font or image. `koon-grub-theme.service` runs `/usr/libexec/koon/grub-theme` at boot to copy it to `/boot/grub2/themes/koon` and write `/boot/grub2/console.cfg`.
  - The system boots through **bootupd's fixed GRUB config**, which sources `console.cfg`. There is no `/etc/default/grub`. **Never run `grub2-mkconfig`** or add `/etc/default/grub` settings: that would replace the fixed config.
  - The script never overwrites a `console.cfg` without its marker line, and does nothing if `grub.cfg` does not source `console.cfg`.
  - **With Secure Boot on, Fedora's GRUB refuses `loadfont`** ("prohibited by secure boot policy") and sets `lockdown=y`; PNGs still load. `console.cfg` skips the fonts then, and GRUB uses its built-in ASCII font. Keep `theme.txt` texts ASCII (the build checks) and the layout within 800x600, which OVMF and some firmware pick for `gfxmode=auto`.
  - Boot menu titles come from `PRETTY_NAME`, which stays ASCII (see OS branding).

## 2. BlueBuild and NVIDIA rules (do not break)

- **Never add `ublue-os/akmods` or any second NVIDIA kernel module.** The base already has `nvidia-open` modules, built for its kernel and signed with the BlueBuild key. Another module risks a kernel or Secure Boot key mismatch.
- **32-bit libraries go only through `files/scripts/koon-nvidia.sh`.** It pins the driver packages to the base's version and adds `vulkan-loader.i686`. It uses the negativo17 `fedora-nvidia` **and** `fedora-multimedia` repos for that step only. Without `fedora-multimedia`, the 64-bit `mesa` packages get downgraded. Keep its checks. If the matching driver is unavailable, the build must fail; do not unpin it.
- **Do not enable `nvidia-persistenced` or `nvidia-powerd`** with systemd presets, `systemctl enable` or the `systemd` module. Their `disabled` state is intentional: udev rules start them on NVIDIA hardware, so VMs (Virt-Manager, QEMU/KVM) boot without failed units.
- **Kernel arguments:** keep the four in every edition recipe (`rd.driver.blacklist=nouveau`, `modprobe.blacklist=nouveau`, `nvidia-drm.modeset=1`, `nvidia-drm.fbdev=1`). `bootc` applies `kargs.d`, but `rpm-ostree rebase` does not; `ujust koon-kargs` adds what is missing.
- **Plymouth:** `files/scripts/koon-plymouth.sh` runs `plymouth-set-default-theme koon` **without `-R`**. In a build container, `-R` targets the build host's kernel and fails.
- **Module order:** `initramfs` **must always be the final step of the build**. It is the last module in `recipes/common.yml`, and `- from-file: common.yml` must stay the last entry in every edition recipe. Add edition modules above that line. Do not add a second `initramfs` module.
- **OS identity:** `files/scripts/koon-branding.sh` writes it to `/usr/lib/os-release`; see the rule below. Keep it after every module that installs packages.
- **Image size:** `build.yml` sets `build_chunked_oci: true` and `--compression-format zstd`. Keep both.
  - Keep `rechunk_clear_plan: true`. With the previous image as the baseline, `rpm-ostree` panics in `ostree-ext/src/chunking.rs` (seen with 2026.2 and 2026.3). A first rechunked build does not show this, so before removing the line, confirm two builds in a row pass.
  - Without rechunking, `dnf remove` saves nothing: the files still ship in the base image's layers.
  - Before adding a package to a `remove:` list, dry-run it in the base image (`dnf remove --assumeno`) and read everything it takes with it. Never remove NVIDIA, PipeWire, Plasma or anything `koon-welcome` and `run-recipe` need.
  - A dry run does not execute uninstall scripts, and a plain container lacks BlueBuild's empty `/var/lib/alternatives`. Test a removal with `mkdir -p /var/lib/alternatives` first, or with a real build. `koon-akonadi-records.sh` must stay before the module that removes Akonadi.
  - Keep Nushell (`/usr/libexec/bluebuild/nu`): `default-flatpaks` runs it after boot. Do not set `nushell-version` or add a removal for it.
  - Do not add `rm -rf /var/cache/*` to build scripts. BlueBuild mounts the package caches there during each module, so they never reach a layer.
- **Installed systems:** never tell users or scripts to `rpm-ostree install`. Layered packages stop `bootc` updates. Add packages to a recipe.
- **Background updates stage only; never force a reboot.** The bases enable `bootc-fetch-apply-updates.timer` (and mask `rpm-ostreed-automatic.timer`); `common.yml` enables it too. `files/system/usr/lib/systemd/system/bootc-fetch-apply-updates.service.d/10-koon-stage-only.conf` runs `bootc upgrade --quiet`. Never add `--apply`. `bootc upgrade --check` is no substitute: it downloads only metadata.

### OS branding (do not break repository resolution)

- **Kōon OS version:** `KOON_VERSION` in `koon-branding.sh`, written to os-release as `IMAGE_VERSION` (no `v`). Never put it in `VERSION` or `VERSION_ID`. For a release, change it together with this file's section 1, the "What's new" heading in both READMEs and `.github/release-notes.md`; merge, wait for green CI on `main`, then tag `v<version>`.
- **Never change `ID=fedora`, `VERSION_ID` or `PLATFORM_ID`**, and do not add `ID_LIKE`. Tools use them to recognise Fedora and to pick repositories and containers. Do not hardcode `VERSION_ID` either (45 today); it follows the base image. Fedora 45 has no `PLATFORM_ID` line, so none is added.
- **Do not bring back the BlueBuild `os-release` module** with `ID`. Change names and links in `koon-branding.sh`, which fails the build if the base's `ID` is not `fedora` or a protected line changes. `PRETTY_NAME` also titles the installed system's boot menu entries.
- **Keep the installed `PRETTY_NAME` ASCII** (`Koon OS (KDE Plasma)`, `Koon OS (Shell Edition)`, `Koon OS (GNOME)`, `Koon OS (COSMIC)`): GRUB's text menu draws `ō` as a gap. `NAME` stays `Kōon OS`. The installer's own `PRETTY_NAME`, set by the ISO script, keeps `ō` because the web installer displays it.
- **The script is in `common.yml` and picks the edition's values** (`PRETTY_NAME`, `VARIANT`, `VARIANT_ID=kde`, `shell`, `gnome` or `cosmic`) from `/usr/share/koon-os/edition`. It fails on a missing or unknown edition; a new edition must be added to its `case`.
- **ISO:** `bluebuild generate-iso` has no product name option. Its `--variant` picks Fedora's installer packages, not the installed desktop, and must stay `kinoite` for **every** edition. `.github/scripts/koon-iso-branding.sh <iso> kde|shell|gnome|cosmic` renames the finished ISO's boot menus (including the copy in the UEFI partition) and adds `images/product.img`.
  - ISO names: `koon-<edition>-<fedora>-x86_64.iso`, with `<fedora>` from the image's `org.opencontainers.image.version` label (never hardcoded). A release carries all four, split into `.part-NN` files, with one `<iso>.sha256` each covering the ISO and its parts. Its notes come from `.github/release-notes.md` (placeholders `@KDE_ISO@`, `@SHELL_ISO@`, `@GNOME_ISO@`, `@COSMIC_ISO@`, `@FEDORA@`, `@PASSWORD@`; the workflow fails on any left over). The edition list is in `build-iso.yml` three times: the `edition` input's options, the `editions` array in `prepare` and the ISO name check; plus one `prepare` output and one release-notes variable per edition.
  - `build-iso.yml`: `prepare` checks the images and creates a new release as a **draft**; one `iso` job per edition builds and uploads; `publish` makes the release public only after every one succeeds. Releases before v0.1.2 have a single `koon-os-kde-<tag>.iso` with `.partNN` files and `SHA256SUMS.txt`; releases from v0.1.2 up to, but not including, v1.2.2.3 have only the KDE and Shell ISOs.
  - The installer is Anaconda's **web UI**, even with `WEB_UI=false`. Its header and welcome text come from the installer's `os-release`, not from `.buildstamp`. Override only `NAME` and `PRETTY_NAME` there; Anaconda selects its profile with `ID` and `VARIANT_ID`.
  - Keep the boot menu titles and `.buildstamp`'s `Product=` ASCII (`Koon OS`, the same for every edition). GRUB's text menu draws `ō` as a gap, and `Product=` also goes into a Latin-1 HTTP User-Agent, device names and boot entry names.
  - Keep the volume label, `inst.stage2` arguments and the version unchanged.
  - Because the variant is `kinoite`, Anaconda uses its Fedora Kinoite profile, which hides the account screen (`anaconda-screen-accounts`, `UserSpoke`). For `shell` and `cosmic` only, the branding script adds `etc/anaconda/conf.d/90-koon-<edition>.conf` to `product.img` to show it again; conf.d is read after the profile. The KDE and GNOME ISOs keep it hidden (plasma-setup and GNOME Initial Setup create the account). The web installer accepts a root password instead of an account, which is why the first-boot service exists. On a new Fedora release, check the profile's hidden lists.
  - Run it before the `sha256` step. It rewrites the media checksum, which the default "Test this media" entry verifies.
  - After a change here, or a new Fedora release, boot the ISO in a VM. Matching files do not show which text the installer displays.

## 3. Secure Boot (document and preserve)

This applies to every edition: their BlueBuild bases ship the same kernel signing, NVIDIA modules, key and `30-secureboot.just`. The image's kernel carries both a Fedora and a BlueBuild signature. The NVIDIA modules are signed by **BlueBuild only**, so with Secure Boot on, its Machine Owner Key (MOK) must be enrolled once. The certificate is `/etc/pki/akmods/certs/akmods-blue-build.der`. It is not the Universal Blue key.

On the next boot after queuing the key: **Enroll MOK > Continue > Yes**, enter the password, then reboot. The password depends on how the key was queued:

| How the key was queued | Password |
|---|---|
| `ujust enroll-secure-boot-key`, on a running Kōon OS (overridden to run `koon-secureboot`) | `koonos` |
| ISO installer (`ENROLLMENT_PASSWORD` in `build-iso.yml`) | `koonos` |
| `ujust koon-secureboot` (every edition), or the KDE welcome window's **Enroll key** button | `koonos` |
| The Shell Edition's welcome window and Kōon Settings Secure Boot button (runs `ujust enroll-secure-boot-key`) | `koonos` |
| Manual `sudo mokutil --import`, before rebasing (see README) | chosen by the user |

`universalblue` is **not** the password for any of these, and neither is `bluebuild` any more (see below).

- The base image defines `ujust enroll-secure-boot-key` (`/usr/share/bluebuild/justfiles/30-secureboot.just`) with the password `bluebuild`. Kōon OS's root justfile (`files/system/usr/share/ublue-os/justfile`, which sets `allow-duplicate-recipes`) redefines it as `enroll-secure-boot-key: koon-secureboot`, so it uses `koonos`, as koon-shell's windows state. Keep that override in the root justfile: a root recipe shadows imported ones. Neither command exists before the system runs Kōon OS, so the rebase instructions must keep the manual method.
- Always keep Secure Boot enrolment in `README.md`, `README.tr.md` and any onboarding text, including the welcome app if it gains setup guidance. Never remove it while shortening or restructuring docs.
- The READMEs cover the manual, ISO, `ujust koon-secureboot` and `ujust enroll-secure-boot-key` methods. Keep all four.
- `koon-secureboot` is allowlisted in `run-recipe` and run by the welcome window's Secure Boot row, which is not a card. It reads the key from `/etc/pki/akmods/certs/akmods-blue-build.der`.
- If the base image changes, check the password and key in its files before editing these docs.

## 4. Fast ISO download (`aria2c`, 16 connections)

Browser and `gh run download` artifact downloads use one stream and have been heavily throttled. Whenever documenting or scripting retrieval of a `build-iso.yml` ISO, use this command unchanged except for `EDITION` (`kde`, `shell`, `gnome` or `cosmic`). A run has one artifact per edition, so the command picks it by name. It needs `aria2c`, `unzip` and a signed-in `gh`.

```bash
EDITION=kde   # or shell, gnome, cosmic
mkdir -p ~/Downloads/koon-iso && cd ~/Downloads/koon-iso
RUN_ID=$(gh run list --workflow=build-iso.yml --repo egehansimarikk/koon-os --status success --limit 1 --json databaseId -q '.[0].databaseId')
ART_ID=$(gh api "repos/egehansimarikk/koon-os/actions/runs/${RUN_ID}/artifacts" --jq "[.artifacts[] | select(.name | startswith(\"koon-${EDITION}-\"))][0].id")
aria2c -x 16 -s 16 -k 2M -o "koon-${EDITION}-iso.zip" "$(curl -sI -H "Authorization: Bearer $(gh auth token)" "https://api.github.com/repos/egehansimarikk/koon-os/actions/artifacts/${ART_ID}/zip" | awk '/^[Ll]ocation:/ {print $2}' | tr -d '\r')"
unzip -o "koon-${EDITION}-iso.zip" && rm "koon-${EDITION}-iso.zip"
```

- Keep URLs as plain text. A Markdown link inside the command breaks it.
- Then verify the ISO: `sha256sum -c koon-${EDITION}-*.iso.sha256`.
- The command takes the newest successful run, whatever its image tag. If that run did not build your edition, `ART_ID` is `null` and the download fails; pick an older run. The ISO inside is named `koon-<edition>-<fedora>-x86_64.iso`.
- Artifacts expire after 1, 7 (default) or 30 days. If the download fails for an expired artifact, run `build-iso` again.
- Never print, log or commit the `gh` token or the temporary download URL.

## 5. Conventions

- **Docs:** `README.md` (English) and `README.tr.md` (Turkish) must say the same thing. Update both in one change.
- **UI text:** every welcome app string needs `en` and `tr` entries with the same placeholders. Desktop entries need their `Name[tr]` and `Comment[tr]` lines kept current. `tr_*` locales get Turkish; all others get English.
- **New executables:** set the executable bit in git. For files under `files/system/`, also add them to the `chmod` snippet in `common.yml`; under `files/kde/`, to the one in `koon-kde.yml`; under `files/shell/`, to the one in `koon-shell.yml`; under `files/firstboot/`, to the ones in `koon-shell.yml` and `koon-cosmic.yml`.
- **Overlay hygiene:** everything in `files/system/` and the edition overlays (`files/kde/`, `files/shell/`, `files/gnome/`, `files/cosmic/`, `files/firstboot/`) ships. `python3 -m py_compile` writes `__pycache__` next to the source, so use the check below instead.
- **Security:** keep `files/system/etc/udev/rules.d/92-viia.rules` free of rules; it overrides a base rule that opens every HID device to all users. Never commit `cosign.key` or `cosign.private`.
- **CI:** a push to `main` builds, signs (cosign) and publishes all four images (Markdown-only pushes are skipped), and `build.yml` also rebuilds daily. Work on a branch and open a pull request; same-repository pull requests get a real build of all four. A new image's GHCR package starts private: make it public, or `build-iso` and installed systems cannot pull it. `build-iso.yml` runs by hand or on a `v*` tag push (which publishes a release).

## 6. Checks before committing

```bash
bluebuild validate recipes/koon-kde.yml     # if installed; say so if it is not
bluebuild validate recipes/koon-shell.yml
bluebuild validate recipes/koon-gnome.yml
bluebuild validate recipes/koon-cosmic.yml
python3 -c 'import sys; [compile(open(f, encoding="utf-8").read(), f, "exec") for f in sys.argv[1:]]' \
    files/kde/usr/bin/koon-welcome files/system/usr/libexec/koon/missing-kargs files/shell/usr/libexec/koon/labwc-migrate
for f in files/scripts/*.sh .github/scripts/*.sh files/kde/usr/libexec/koon/run-recipe files/kde/usr/libexec/koon/layout files/kde/usr/libexec/koon/kvantum-sync files/shell/etc/profile.d/koon-wallpaper.sh files/shell/usr/libexec/koon/koon-session files/firstboot/usr/libexec/koon/firstboot-user files/system/usr/bin/ujust; do bash -n "$f"; done
```

Run `shellcheck` on those shell files when available. The repository has no automated tests. A passing check or container build does not prove that the image boots, loads NVIDIA or shows the desktop correctly; state what was not tested on a VM or real hardware.
