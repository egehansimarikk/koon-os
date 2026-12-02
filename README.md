# Kōon OS

**English** · [Türkçe](README.tr.md)

![Kōon OS wallpaper](files/system/usr/share/wallpapers/KoonOS/contents/screenshot.png)

An immutable, daily-driver Linux desktop for developers, gamers and Hi-Res audio listeners. Built with [BlueBuild](https://blue-build.org) on Fedora Atomic.

| Edition    | Image                                        | Base                                                           |
|------------|----------------------------------------------|----------------------------------------------------------------|
| KDE Plasma | `ghcr.io/egehansimarikk/koon-os-kde:latest`  | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open`    |

## Features

- **Immutable and atomic:** image-based updates with rollback.
- **NVIDIA:** open kernel modules built for the image's kernel, for GTX 16 series, RTX 20 series and newer, including RTX 50. Older cards are not supported. Includes CUDA, VA-API and the 32-bit libraries. `nouveau` is blocked and Wayland modesetting is on.
- **Hi-Res audio:** PipeWire sample rate switching from 44.1 to 192 kHz, with a switchable 256 or 512 sample buffer. EasyEffects and JamesDSP are installed.
- **Gaming:** GameMode, MangoHud and Steam controller/VR rules are built in.
- **Peripherals:** non-root WebHID access for selected mouse and keyboard vendors, including QMK/VIA/Vial, ATK, FGG and Wooting.
- **Development:** Distrobox, Podman, Git, ripgrep, fd, btop, fastfetch and Zsh, plus a one-command Rust, C# and Node.js container.
- **Desktop:** Breeze with the Kōon Dark colours and Papirus-Dark icons, a floating panel, a Kōon Konsole profile, single-click, short window animations, NumLock on, and a Kōon fastfetch layout.
- **Branding:** Kōon boot menu, boot splash, login screen, lock screen and About page, plus seven Kōon wallpapers.
- **Welcome window:** a system overview with one-click setup cards, in English and Turkish.
- **Apps:** Flatseal, EasyEffects, JamesDSP and Vesktop are installed as Flatpaks after boot. The full, unfiltered Flathub is the system remote, so apps such as Steam, Discord and OBS Studio can be installed straight away.
- **Leaner image:** the extra Plasma wallpapers, the KDE PIM database server (Akonadi with MariaDB) and the AWS Python libraries are removed. The default Breeze, Fedora and Kōon wallpapers stay. KDE PIM apps installed from Flathub are separate from these packages; software that expects Akonadi on the host will not find it.
- **Signed:** the build workflow signs published images with cosign.

## Install

There are two ways: a [fresh install from an ISO](#install-from-an-iso), or a rebase from an existing system.

To rebase, you need an existing **Fedora Atomic** system on x86_64, such as [Fedora Kinoite](https://fedoraproject.org/atomic-desktops/kinoite/). You cannot rebase a traditional (non-atomic) distribution. Coming from another desktop edition, such as Silverblue, is not recommended.

### 1. Secure Boot

Skip this step if Secure Boot is disabled. The kernel and NVIDIA modules are signed with the BlueBuild key, which you must enrol **before** rebooting into Kōon OS.

```bash
curl -fsSLo /tmp/akmods-blue-build.der \
  https://github.com/blue-build/base-images/raw/refs/heads/main/files/base/etc/pki/akmods/certs/akmods-blue-build.der
sudo mokutil --import /tmp/akmods-blue-build.der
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
ujust koon-defaults   # optional: Kōon desktop, panel and fastfetch settings
systemctl reboot
```

New user accounts get the full desktop and the welcome window automatically. Accounts that already existed keep their own panel and wallpaper until you run `ujust koon-defaults`. Run it from a terminal inside Plasma. It asks for confirmation because it **replaces your theme, panels, desktop widgets and wallpaper**. It first backs up the files it changes to `~/.config/koon-backup-*`.

The boot splash, login screen, lock screen default and About page are system-wide. An account that never chose its own theme or icons may also pick up the Kōon colours and icons on its own.

## Look and feel

| Where | What you get |
|---|---|
| Boot menu | A dark GRUB theme with the Kōon logo, in the boot splash's colours. See [Boot menu](#boot-menu). |
| Boot | A Plymouth theme with the Kōon logo and an audio level animation. The firmware and Fedora logos are not drawn. |
| Login | The desktop wallpaper with the Kōon logo, in Kōon Dark colours. |
| Desktop | The **Kōon OS Dark** global theme: Kōon Dark colours (Breeze Dark with violet and cyan accents), Papirus-Dark icons and the 4K wave wallpaper. |
| Wallpapers | Six more in **System Settings → Wallpaper**: Aurora, Horizon, Rings, Spectrum, Minimal and Dusk (a light one). |
| Panel | Floating, at the bottom: launcher, Dolphin, Konsole, your default browser, System Settings, EasyEffects, system tray with the volume control always shown, and clock. |
| Konsole | The **Kōon** profile and colour scheme. |
| About This System | Kōon logo, name and project link. |

The EasyEffects panel icon may show as a placeholder until its Flatpak has finished installing.

Kōon OS uses **Plasma Login Manager**, as Fedora Kinoite 45 does. SDDM is not installed. The login screen has no system-wide default avatar; set your picture in **System Settings → Users**, where the Kōon avatar is one of the choices. You can change the login background in **System Settings → Login Screen**.

### Boot menu

Fedora hides the boot menu after a successful boot. To see it, press **Esc** or **F8** (or hold **Shift**) while the computer starts.

`/boot` is set up by the installer, not shipped in the image. At each start, `koon-grub-theme.service` copies the theme there and writes `/boot/grub2/console.cfg`. The menu therefore shows the theme from the second boot after installing, rebasing or an update that changes it. The service does not touch the boot entries or run `grub2-mkconfig`. With Secure Boot on, Fedora's GRUB does not load other fonts, so the menu text uses GRUB's smaller built-in font.

For the plain text menu:

```bash
sudo systemctl disable koon-grub-theme.service
sudo /usr/libexec/koon/grub-theme remove
```

## Welcome window

It opens at login for new accounts, in Turkish for `tr_*` locales and in English for all others. It shows the image version, kernel, processor, memory, and:

- which GPU is active, and whether the NVIDIA driver is loaded (on Intel or AMD graphics it says `nvidia-open` is not needed)
- whether Secure Boot is on and the Kōon OS key is enrolled, with an **Enroll key** button when it is not
- whether kernel arguments are missing
- whether PipeWire Hi-Res rate switching is available
- whether the WebHID rules are in place, and which connected devices a browser can open

The **TR / EN** button in the bottom bar switches the window's language at once. The window still starts in your system language.

Cards run `koon-gaming`, `koon-audio`, `koon-dev` and `koon-kargs` in a Konsole window, one at a time. The **Enroll key** button runs `ujust koon-secureboot` the same way. Each card then shows whether its command completed, failed or was closed early. The window also links to this repository, the documentation, [Ko-fi](https://ko-fi.com/egehansimarikk) and [Kreosus](https://kreosus.com/egehansimarikk).

Untick **Show on startup** to stop it opening at login. The choice is saved in `~/.config/koon-os/welcome.conf`. Reopen the window any time with `ujust koon-welcome` or from the application menu. In a terminal, `koon-welcome --status` prints the system checks.

## Commands

Run `ujust` to list every command.

| Command | What it does |
|---|---|
| `ujust koon-welcome` | Opens the welcome window. |
| `ujust koon-audio` | Switches between the low-latency buffer (256) and the safe buffer (512), then shows PipeWire settings, outputs, the rate of each playing sound card and a `pw-top` snapshot. The choice survives reboots. |
| `ujust koon-audio status` | Shows the same information without changing anything. `low` and `safe` select a mode directly. |
| `ujust koon-dev` | Creates a `koon-dev` Distrobox with Rust, .NET (C#) and Node.js. Uses Fedora; `ujust koon-dev arch` uses Arch. Running it again installs missing tools (on Arch it also upgrades the container). |
| `ujust koon-gaming` | Adds you to the `gamemode` group and writes a MangoHud config if you have none. If the Steam Flatpak is installed, it also sets up its MangoHud layer. |
| `ujust koon-audio-eq` | Installs EasyEffects from Flathub if needed and writes a flat 10-band preset, `Koon IEM Flat`, as a starting point for in-ear monitors. It never replaces an existing preset. Import your AutoEQ correction on top, and check the sample rate with `ujust koon-audio status`. |
| `ujust koon-secureboot` | Queues the Kōon OS Secure Boot key with the password `koonos`. At the next boot, choose **Enroll MOK**. It does nothing if Secure Boot is off or the key is already enrolled. |
| `ujust koon-update` | Runs `rpm-ostree upgrade` and `flatpak update -y`. |
| `ujust koon-kargs` | Adds kernel arguments from the image that are not set yet. |
| `ujust koon-defaults` | Applies the Kōon theme, panel, wallpaper and settings to your account, after asking. `ujust koon-defaults yes` skips the question. |
| `ujust layout-deepin` | Optional "Deepin Style" desktop: a floating, centred dock, blur, Magic Lamp minimise, Papirus icons and the Kvantum widget style. It first backs up your KDE settings to `~/.config/koon-backup-default/` (once, so the original is never overwritten), then restarts `plasmashell` without logging you out. The Kōon desktop stays the default for every account. Run it from a terminal inside Plasma. |
| `ujust layout-default` | Goes back to the Kōon desktop from that backup. Without a backup it applies the Kōon defaults, as `ujust koon-defaults yes` does. |

`koon-dev` shares your home folder with the host. Enter it with `distrobox enter koon-dev`.

`koon-gaming` does not install Steam. To add it, run `flatpak install flathub com.valvesoftware.Steam`, then run `ujust koon-gaming` again. Set a game's launch options to `gamemoderun mangohud %command%`.

## NVIDIA

The [BlueBuild base image](https://github.com/blue-build/base-images) provides the driver: open kernel modules compiled for its own kernel and signed with the BlueBuild Secure Boot key. `files/scripts/koon-nvidia.sh` adds the matching 32-bit libraries and stops the build if the kernel module and userspace versions differ. If it cannot get that exact version, the build fails and the published image stays as it was; a later daily build picks up a newer base.

- **Services:** `nvidia-persistenced` and `nvidia-powerd` show as `disabled`. This is intended: udev rules start them when an NVIDIA display device is present, so virtual machines boot without failed units.
- **Steam:** the Steam Flatpak uses Flatpak's own NVIDIA libraries. The 32-bit libraries in the image are for software that runs on the host's libraries.
- **Do not add another NVIDIA kernel module,** such as `ublue-os/akmods`. It would not match this kernel or the enrolled Secure Boot key.

## Performance tuning

Settings are in `/etc/sysctl.d/99-koon-tuning.conf`.

| Setting | Value | Why |
|---|---|---|
| `vm.max_map_count` | `2147483642` | Some games run through Proton need many memory maps. SteamOS uses this value. |
| `vm.swappiness` | `150` | Suits zram, Fedora's compressed swap in RAM. See the note below. |
| `fs.inotify.max_user_watches` | `524288` | File watchers in IDEs, Node.js, Rust and .NET tools. |
| `net.ipv4.tcp_congestion_control` | `bbr` | Mainly affects data your machine sends, especially on lossy links. |
| `net.core.default_qdisc` | `cake` | Fair queueing. No bandwidth limit is set, so it does not shape your router link. |

**About swappiness:** Fedora swaps to zram (compressed RAM), which is much faster than disk. The [kernel documentation](https://docs.kernel.org/admin-guide/sysctl/vm.html#swappiness) says values above 100 can suit in-memory swap. At `150`, the kernel moves idle application memory into zram sooner and keeps more file cache. If you add swap on disk, lower this value.

These settings have not been benchmarked on Kōon OS.

## Updates and rollback

Updates are downloaded in the background and apply at your next reboot. To update now, run `ujust koon-update`. If the command reports missing kernel arguments, run `ujust koon-kargs`. An update made this way does not add *new* kernel arguments by itself, so run `ujust koon-kargs` after rebooting too.

Images are rechunked: their layers are rebuilt from the final system and compressed with zstd. The first update from an image published before this change downloads nearly the whole image once.

If an update causes problems:

```bash
rpm-ostree rollback
systemctl reboot
```

**Avoid `rpm-ostree install`.** Once a package is layered, `bootc` refuses to upgrade the system, so background updates stop. Use Flatpak or Distrobox instead. `rpm-ostree reset` removes layered packages and other local overrides.

## Install from an ISO

### Download from GitHub Releases (recommended)

Open the [Releases page](https://github.com/egehansimarikk/koon-os/releases) and download **all** `.iso.part*` files and `SHA256SUMS.txt` into one folder. GitHub limits release files to 2 GB, so the ISO is split. Put the parts back together and verify them (replace `<tag>` with the version in the file names):

```bash
# Linux / macOS (on macOS, use: shasum -a 256 -c SHA256SUMS.txt)
cat koon-os-kde-<tag>.iso.part* > koon-os-kde-<tag>.iso && sha256sum -c --ignore-missing SHA256SUMS.txt
```

```powershell
# Windows (PowerShell); compare the hash with SHA256SUMS.txt
cmd /c copy /b koon-os-kde-<tag>.iso.part* koon-os-kde-<tag>.iso
Get-FileHash koon-os-kde-<tag>.iso -Algorithm SHA256
```

A release is published when a `v*` tag (for example `v0.1.0`) is pushed, or when **build-iso** is run by hand with a `release_tag`.

### Or build the ISO yourself

1. Make sure the `build` workflow has published the image and the package is public.
2. On GitHub, open **Actions → build-iso → Run workflow**. Leave `release_tag` empty to get an artifact only.
3. Download the artifact from the finished run. You need to be signed in to GitHub, and the artifact expires after the number of days you chose.
4. Unzip it and check it with `sha256sum -c koon-os-kde-latest.iso.sha256`.

### Write the ISO to a USB drive

Use **[Fedora Media Writer](https://fedoraproject.org/workstation/download)** (Windows, macOS and Linux; on Linux also `flatpak install flathub org.fedoraproject.MediaWriter`). Choose **Select .iso file** at the bottom of its start screen. It is the most compatible tool for Kōon OS. The hybrid OSTree/bootc installer can fail when a tool writes it in file-copy mode, so with Rufus you must pick **DD Image mode**. Ventoy is not recommended.

With Secure Boot on, the installer queues the key for enrolment. At the next boot, select **Enroll MOK** and enter `koonos`.

On an installed Kōon OS you can queue the key again with `ujust koon-secureboot` or the welcome window's **Enroll key** button (password `koonos`). The base image's `ujust enroll-secure-boot-key` also works, with the password `bluebuild`.

After the first boot, the welcome window shows whether kernel arguments are missing. Use the **Kernel arguments** card (or run `ujust koon-kargs`), then reboot.

## Notes

- **Audio:** the rate changes when the audio graph is idle. Play something, then run `ujust koon-audio status` to see the rate your sound card is using. If you hear crackles, use `ujust koon-audio safe`.
- **WebHID:** use a Chromium-based browser. A Flatpak browser also needs device access, which you can grant in Flatseal ("All devices"). This widens its sandbox. If your device is not detected, add its ID to `/etc/udev/rules.d/99-webhid.rules`.
- **Device security:** the base image includes a `92-viia.rules` file that makes every `hidraw` device, including all keyboards, readable and writable by any user. Kōon OS disables it with an empty file of the same name in `/etc/udev/rules.d/`. Deleting that file restores the broad access, which is not recommended.

## Development

```
recipes/common.yml            shared core for all editions
recipes/koon-kde.yml          KDE Plasma edition: apps, Flatpaks, kernel arguments
files/system/                 overlay copied to / (etc, usr)
files/scripts/                build steps (NVIDIA, boot splash, OS name)
branding/                     artwork generator and wallpaper source
.github/workflows/build.yml      build, sign and publish
.github/workflows/build-iso.yml  installer ISO, on demand
.github/scripts/              names the installer on the finished ISO
```

To add an edition such as Hyprland:

1. Create `recipes/koon-hyprland.yml` with `name: koon-os-hyprland` and a suitable base image.
2. Add the desktop's modules, then put `- from-file: common.yml` **last**.
3. Add `koon-hyprland.yml` to the matrix in `.github/workflows/build.yml`.

Each edition is published as its own image: `ghcr.io/egehansimarikk/koon-os-hyprland:latest`. Keep desktop-specific files in a separate folder, such as `files/hyprland/`. The KDE settings in `files/system/` are read only by KDE programs.

The shared core expects what the BlueBuild base images provide, such as `bootc` and the `blujust` recipes.

The artwork is generated by code. Edit `branding/generate.py`, then run `branding/render.sh` (needs `python3` and `rsvg-convert`) to rebuild the SVG and PNG files.

Validate a recipe before pushing. The validator also checks the included `common.yml`.

```bash
bluebuild validate recipes/koon-kde.yml
```

To verify an image from a clone of this repository:

```bash
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-kde:latest
```
