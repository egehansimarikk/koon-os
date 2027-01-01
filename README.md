# Kōon OS

**English** · [Türkçe](README.tr.md) · [Download Portal](https://koon-os.duckdns.org) · [Releases](https://github.com/egehansimarikk/koon-os/releases)

![Kōon OS wallpaper](files/system/usr/share/wallpapers/KoonOS/contents/screenshot.png)

An immutable, daily-driver Linux desktop for developers, gamers and Hi-Res audio listeners. Built with [BlueBuild](https://blue-build.org) on Fedora Atomic.

Kōon OS comes in four editions, each with its own image and installer ISO. They share the base system, the Kōon kernel, NVIDIA drivers, audio tuning, boot theme and most `ujust` commands; only the desktop differs.

| Edition | Desktop | Image | Base |
|---|---|---|---|
| **KDE Edition** | KDE Plasma 6 (Wayland) | `ghcr.io/egehansimarikk/koon-os-kde:latest` | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open` |
| **Shell Edition** | The Kōon Desktop: [koon-shell](apps/koon-shell) on Hyprland, with all [Kōon apps](#kōon-apps). No KDE or GNOME. | `ghcr.io/egehansimarikk/koon-os-shell:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |
| **GNOME Edition** | GNOME (Wayland), as in Fedora Silverblue | `ghcr.io/egehansimarikk/koon-os-gnome:latest` | `ghcr.io/blue-build/base-images/fedora-silverblue-nvidia-open` |
| **COSMIC Edition** | COSMIC (Wayland), System76's desktop written in Rust, from Fedora's packages | `ghcr.io/egehansimarikk/koon-os-cosmic:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |

Every edition also includes [Kōon Hub](#kōon-hub-maintenance-and-error-alerts) (visual `bootc` maintenance and error alerts), [Kōon Welcome](#welcome-window), [Kōon DSP](apps/koon-dsp), [Kōon Store](apps/koon-store) and the [Prism](#prism) browser.

## Latest Release: v1.2.3.2

- **Steam** ships as an RPM with GameMode, MangoHud, controller rules and 32-bit graphics libraries in all editions. Existing Flatpak installations and their data stay in place.
- **Shell Edition** uses Hyprland 0.57.2 with Kōon Shell 0.1.13 and greetd. The launcher resolves Steam icons with spaces and the panel starts the tray before user applications.

For older releases and detailed migration notes, see [CHANGELOG.md](CHANGELOG.md) or the [Releases page](https://github.com/egehansimarikk/koon-os/releases).

## Features

- **Immutable and atomic:** image-based updates with rollback.
- **No terminal needed for maintenance:** [Kōon Hub](#kōon-hub-maintenance-and-error-alerts) updates and rolls back the system with `bootc`, and alerts you when something breaks.
- **Kōon kernel:** Fedora's kernel with the BORE scheduler, a 1000 Hz tick, full preemption, NTSYNC and `sched_ext`, signed with Kōon OS's own Secure Boot key. See [Kernel](#kernel).
- **NVIDIA:** open kernel modules built for the image's kernel (GTX 16, RTX 20 and newer, including RTX 50). Older cards automatically switch to the open `nouveau` driver on first boot. Includes CUDA, VA-API and 32-bit libraries. See [NVIDIA](#nvidia).
- **Hi-Res audio:** PipeWire runs at 48 kHz by default (24-bit or better where supported) and switches from 44.1 to 192 kHz to match playback, with a switchable 256/512 sample buffer. [Kōon DSP](apps/koon-dsp), a system-wide parametric equalizer with AutoEQ, is built in.
- **Gaming:** Native Steam, GameMode, MangoHud and controller rules are built in. `ujust setup-gaming` adds Heroic, ProtonPlus and Vesktop.
- **Peripherals:** non-root WebHID access for QMK/VIA/Vial, ATK, FGG and Wooting devices.
- **Web:** [Prism](#prism), a Chromium-based browser with WebHID support, is the default in every edition.
- **Development:** Distrobox, Podman, Git, ripgrep, fd, btop, fastfetch and Zsh, plus a one-command Rust, .NET (C#) and Node.js container (`ujust koon-dev`).
- **Power & responsiveness:** `tuned` with `tuned-ppd` (**Performance**, **Balanced**, **Power Saver**), zstd-compressed zram (`vm.swappiness=180`), per-drive I/O schedulers and SBC-XQ/mSBC Bluetooth audio.
- **Signed:** published images are signed with `cosign`, and the kernel and NVIDIA modules are signed for Secure Boot.

## Install from an ISO

Download the latest ISOs directly from the [Kōon OS Download Portal](https://koon-os.duckdns.org) or from [GitHub Releases](https://github.com/egehansimarikk/koon-os/releases).

### From GitHub Releases

GitHub limits release files to 2 GB, so each ISO is split into `.part-*` files. Download **all** parts of your edition (`koon-kde`, `koon-shell`, `koon-gnome` or `koon-cosmic`) and its `.sha256` file into one folder, then merge and verify them:

```bash
# Linux / macOS (on macOS, use: shasum -a 256 -c koon-kde-45-x86_64.iso.sha256)
cat koon-kde-45-x86_64.iso.part-* > koon-kde-45-x86_64.iso && sha256sum -c --ignore-missing koon-kde-45-x86_64.iso.sha256
```

```powershell
# Windows (PowerShell); compare the hash with the .iso line of the .sha256 file
cmd /c copy /b koon-kde-45-x86_64.iso.part-* koon-kde-45-x86_64.iso
Get-FileHash koon-kde-45-x86_64.iso -Algorithm SHA256
```

### Write the ISO to a USB drive

Use **[Fedora Media Writer](https://fedoraproject.org/workstation/download)** (choose **Select .iso file**). With Rufus, you must pick **DD Image mode**. Ventoy is not recommended.

- **Secure Boot:** the installer queues the Kōon OS key automatically. At the next boot, choose **Enroll MOK** and enter `koonos`.
- **User account:** in the Shell and COSMIC Editions, create your account in the installer. In the KDE and GNOME Editions, create it at first boot. If a Shell or COSMIC install has no account, a first-boot console prompt creates one (mask `koon-firstboot-user.service` if you only use network accounts).
- After first boot, run `ujust koon-kargs` if kernel arguments are missing, then reboot.

## Rebase from Fedora Atomic

You can rebase from an existing **x86_64 Fedora Atomic** system matching the desktop ([Kinoite](https://fedoraproject.org/atomic-desktops/kinoite/) → KDE, [Silverblue](https://fedoraproject.org/atomic-desktops/silverblue/) → GNOME, [COSMIC Atomic](https://fedoraproject.org/atomic-desktops/cosmic/) → COSMIC). For the **Shell Edition**, a fresh ISO install is recommended.

Replace `koon-os-kde` below with your chosen edition (`koon-os-shell`, `koon-os-gnome`, `koon-os-cosmic`).

### 1. Secure Boot (skip if disabled)

The Kōon kernel and NVIDIA modules are signed with Kōon OS's key. Enroll it **before** rebooting into Kōon OS:

```bash
curl -fsSLo /tmp/koon-os.der \
  https://github.com/egehansimarikk/koon-os/raw/refs/heads/main/files/system/etc/pki/akmods/certs/koon-os.der
sudo mokutil --import /tmp/koon-os.der
```

### 2. Rebase to the unverified image

```bash
rpm-ostree rebase ostree-unverified-registry:ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 3. Rebase to the signed image

```bash
rpm-ostree rebase ostree-image-signed:docker://ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 4. Finish setup

```bash
ujust koon-kargs      # required: adds missing kernel arguments
ujust koon-defaults   # optional (KDE Edition): Kōon desktop, panel and fastfetch settings
systemctl reboot
```

## Editions & Look and Feel

### KDE Edition

- **Default theme:** **Kōon OS Dark** (Breeze with `#0b0e17` night surfaces, `#38bdf8` sky blue accent, Papirus-Dark icons), floating bottom panel, blur, translucent Konsole, double-click to open, and NumLock on.
- **Shortcuts:** **Meta+Space** KRunner, **Meta+E** Dolphin, **Ctrl+Alt+T** Konsole.
- **Optional themes:** **Kōon OS Deepin** (`ujust layout-deepin`) and **macOS 26 Dark / Light** (built on MacTahoe with blurred Kvantum windows, top menu bar, auto-hiding floating dock, and left-side traffic-light buttons in KDE & GTK apps).
- **Login & boot:** Plasma Login Manager (no SDDM), custom dark GRUB theme (8-second timeout), Plymouth audio-level splash, and 12 extra wallpapers.
- **Leaner image:** extra Plasma wallpapers, Akonadi/MariaDB and AWS Python libraries are removed.

### Shell Edition

Runs the **Kōon Desktop**: [koon-shell](apps/koon-shell) (written in Rust) on [Hyprland](https://hypr.land), with no Plasma or GNOME session. Its look and its surfaces follow [end-4's illogical-impulse](https://github.com/end-4/dots-hyprland), with a second, Waffle panel family (**Ctrl+Super+P**); see [its README](apps/koon-shell/README.md).

- **Components:** `koon-panel` (with system tray), `koon-dock`, the search in the overview (**Super**), `koon-notify` (**Super+N**), `koon-lock` (**Super+L**), `koon-settings`, and the locked-down `koon-greeter` login screen (via `greetd`).
- **Everyday apps:** kitty (**Super+Enter**), Nautilus (with Sushi previews, MTP & SMB) + **Kōon Files**, File Roller, FeatherPad, LXImage-Qt, mpv, qps, btop, fish and [Prism](#prism) (plus Firefox Flatpak).
- **Key shortcuts:** **Alt+Tab** window switcher, **Super+Tab** overview, **Super+/** all shortcuts, **Super+1…0** switch workspace, **Super+Q** close, **Super+A** right sidebar, **Super+B** left sidebar, **Super+V** clipboard history, **Print** region screenshot (**Shift+Print** full screen, **Super+Shift+R** instant replay when enabled).
- **Config files:** `~/.config/koon/impulse.json` (most options), `~/.config/koon/shell.toml` and `~/.config/koon/hyprland/` (`settings.ini`, `autostart`, `environment`).

### GNOME and COSMIC Editions

Both keep their upstream Fedora look and login screens (GDM for GNOME, `cosmic-greeter` for COSMIC) while shipping the full Kōon OS base, kernel, NVIDIA drivers, audio tuning, `ujust` commands, Kōon Hub, Kōon Welcome, Kōon DSP, Kōon Store and Prism.

### Kōon apps

Built from [`apps/`](apps/AGENTS.md) and updated with the OS image:

| App | Editions | Purpose |
|---|---|---|
| **Kōon Hub** (`koon-hub`) | All | System updates, rollback, `ujust` recipes, Flatpak gaming launchers, error & hardware health watcher |
| **Kōon Welcome** (`koon-welcome`) | All | First-login system overview and quick setup cards |
| **Kōon DSP** (`koondsp`) | All | System-wide parametric equalizer with AutoEQ headphone correction |
| **Kōon Store** (`koon-store`) | All | Software center for Kōon apps and Flathub |
| **Kōon Performance** (`koon-perf`) | Shell | Power profiles and live system readings |
| **Kōon Capture** (`koon-capture`) | Shell | Screenshots and instant replay |
| **Kōon Clipboard** (`koon-clip`) | Shell | Clipboard history and quick notes (**Super+V**) |
| **Kōon Wallpapers** (`koon-wall`) | Shell | Wallpaper gallery with dynamic accent colors |
| **Kōon Files** (`koon-files`) | Shell | Fast list/grid file manager (English UI; Nautilus remains default) |
| **Kōon Disk** (`koon-disk`) | Shell | Drive health (SMART) and partition manager (Turkish UI) |

## Prism

**[Prism](https://github.com/egehansimarikk/prism)** is the default browser in all editions (Slint UI over Chromium/CEF), with profiles, ad/tracker/cookie-banner blocking, Chrome Web Store extensions, WebHID, and data import from Firefox/Chrome/Brave.

**Important limits:**
- **No Google Safe Browsing** and no Google account sign-in/sync.
- **Widevine L3** is downloaded automatically into `~/.local/share/prism/WidevineCdm` (or reused from installed Chrome/Brave/Edge/Vivaldi/Chromium).
- **H.264 & AAC** are optional: enable them in **Settings → General → H.264 and AAC → Download…** (~120 MB from `koon-os.duckdns.org`, SHA-256 verified).

Updates arrive with the daily OS image, or faster via Kōon Store's **Installed** page. Profiles are stored in `~/.local/share/prism/`.

## Welcome Window & Kōon Hub

- **Kōon Welcome** (`koon-welcome`) opens at first login in all editions (English, Turkish, German, Russian, French, Spanish, Japanese) with cards for Kōon DSP, Gaming Tools, Graphics Check, Secure Boot Key (`koonos`), WebHID rules, Import Browser Data, Developer Tools and Kōon Hub.
- **Kōon Hub** (`koon-hub`) provides graphical `bootc upgrade`, `bootc rollback`, layered-package warnings, Flatpak gaming launchers, read-only **Media & Codec Status** and **Graphics & GPU Drivers** views, and the background error watcher (`koon-hub --watch-errors`) for failed services, updates, low disk space, overheating (>90 °C), memory pressure and SMART warnings.

## Commands

Run `ujust` to list everything. Commands marked **KDE** only apply to the KDE Edition.

| Command | What it does |
|---|---|
| `ujust koon-welcome` | Opens [Kōon Welcome](#welcome-window--kōon-hub). |
| `ujust koon-audio [status\|low\|safe]` | Switches PipeWire buffer between `256` (low) and `512` (safe) and shows sample rates. |
| `ujust setup-audio [off\|status]` | Writes the Hi-Res USB DAC PipeWire profile (48 kHz base, 44.1–192 kHz switching). |
| `ujust koon-audio-eq` | Enables `koondsp-daemon.service` and opens Kōon DSP. |
| `ujust setup-gaming` | Installs Heroic, ProtonPlus, Vesktop and NVIDIA Flatpak extensions, checks `vm.max_map_count` and runs `ujust koon-gaming`. |
| `ujust koon-gaming` | Adds you to `gamemode` and sets up MangoHud config/layer. |
| `ujust setup-codecs` | Installs the VLC Flatpak. |
| `ujust setup-gpu` | Read-only GPU, driver, VA-API decode and hybrid graphics check. |
| `ujust koon-dev [arch]` / `ujust setup-dev` | Creates or updates the `koon-dev` Distrobox (Rust, .NET, Node.js). |
| `ujust install-nocturne` | Installs/updates [Nocturne](https://github.com/egehansimarikk/Nocturne) (Deezer client) into `~/.local`. |
| `ujust koon-secureboot` | Queues the Kōon OS Secure Boot key (password `koonos`). Also `ujust enroll-secure-boot-key`. |
| `ujust koon-update` | Runs `bootc upgrade` and `flatpak update -y`. |
| `ujust koon-rollback [yes]` | Rolls back to the previous system image on next reboot. |
| `ujust koon-kargs` | Adds missing kernel arguments from the image. |
| `ujust enable-nouveau` / `disable-nouveau` | Switches legacy (pre-Turing) NVIDIA GPUs between `nouveau` and NVIDIA modules. |
| `ujust koon-defaults [yes]` | **KDE.** Applies Kōon theme, panel, wallpaper and fastfetch defaults. |
| `ujust layout-deepin` / `layout-default` | **KDE.** Switches between Kōon OS Deepin and the default Kōon desktop. |

## Kernel & NVIDIA

- **[Kōon kernel](https://github.com/egehansimarikk/koon-kernel):** built via Copr (`egehansimarikk/koon-kernel`) with the **BORE** scheduler (`sched_bore=1`), **1000 Hz** tick, **full preemption**, **NTSYNC**, and **`sched_ext`**. Targets baseline x86-64 (no AVX required). Run `uname -r` to see your active `.koon` kernel version.
- **NVIDIA:** open kernel modules are built specifically for the active Kōon kernel, with matching 32-bit libraries and NVDEC/VA-API (`NVD_BACKEND=direct`). Pre-Turing cards (GTX 10 and older) automatically switch to `nouveau` via `koon-legacy-gpu.service` on first boot (takes effect after reboot). Do not layer external NVIDIA akmods such as `ublue-os/akmods`.

## Updates and Rollback

Background updates (`bootc-fetch-apply-updates.timer` and `koon-auto-update.timer`) stage the newest image and notify you without ever rebooting automatically.

```bash
ujust koon-rollback
systemctl reboot
```

Avoid `rpm-ostree install` — layered packages block `bootc` updates. Use Flatpak or Distrobox instead.

## Boot Menu & Notes

- **GRUB boot menu:** always shown for 8 seconds with the Kōon theme (`koon-grub-theme.service`). Disable with `sudo systemctl disable koon-grub-theme.service && sudo /usr/libexec/koon/grub-theme remove`.
- **WebHID:** use Prism or grant device access to Flatpak browsers in Flatseal. Add custom IDs to `/etc/udev/rules.d/99-webhid.rules`.
- **Device security:** Kōon OS disables the base image's overly permissive `92-viia.rules` via an empty override in `/etc/udev/rules.d/`.

## Development

```text
recipes/common.yml            shared core for all editions
recipes/koon-{kde,shell,gnome,cosmic}.yml
files/system/                 shared / overlay
files/{kde,shell,gnome,cosmic}/
files/firstboot/              first-account guard (Shell & COSMIC)
files/scripts/                build steps (kernel, initramfs, NVIDIA, apps, Prism, branding)
apps/                         Kōon apps Rust Cargo workspace (see apps/AGENTS.md)
files/apps/                   compiled apps from apps/build.sh (gitignored)
branding/                     artwork generator (generate.py, render.sh)
.github/workflows/            build.yml, build-iso.yml, promote-stable
```

### Release channels & CI

- Pushes to `main`, daily builds and kernel triggers publish to `testing`.
- After verifying all four editions, run **promote-stable** on `main` (copying manifests to `stable` and `latest` without rebuilding, then triggering **build-iso**).
- Release and `stable` runs upload full ISOs to the download server (requires `VDS_SSH_KEY`).
- GitHub Releases are published on `v*` tags or manual **build-iso** runs with `release_tag`.

### Validate & verify

```bash
bluebuild validate recipes/koon-kde.yml
bluebuild validate recipes/koon-shell.yml
bluebuild validate recipes/koon-gnome.yml
bluebuild validate recipes/koon-cosmic.yml

cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-kde:latest
```

To build locally, run `apps/build.sh` inside a `fedora:45` container first (so glibc matches the image).

## License

Everything inside `apps/` is licensed under **GPL-3.0-or-later**. The rest of the repository is licensed under [Apache-2.0](LICENSE).
