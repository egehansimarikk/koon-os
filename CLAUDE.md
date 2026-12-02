# CLAUDE.md

Rules for coding sessions in `egehansimarikk/koon-os`. User documentation is in `README.md` and `README.tr.md`.

## 1. Project identity and stack

Kōon OS is an immutable, KDE Plasma-focused Fedora Atomic distribution built with [BlueBuild](https://blue-build.org). Image: `ghcr.io/egehansimarikk/koon-os-kde`.

- **Base:** `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open`, `image-version: latest`. That is Fedora 45 Kinoite as of December 2026, and it moves to new Fedora releases by itself.
- **Recipes:** `recipes/koon-kde.yml` (the edition) and `recipes/common.yml` (core shared by every edition).
- **Layout:** `files/system/` is copied to `/`. Build scripts are in `files/scripts/`. Packages are installed with the `dnf` module.
- **Theme:** global theme `org.koonos.desktop`, colour scheme `KoonDark.colors`, Plymouth theme `koon` (not `koon-os`), Konsole `Koon.profile` and `Koon.colorscheme`. The login screen is Plasma Login Manager; SDDM is not installed.
- **Welcome app:** `/usr/bin/koon-welcome` (PySide6, Turkish and English). Its four cards run `koon-gaming`, `koon-audio`, `koon-dev` and `koon-kargs` in Konsole through `/usr/libexec/koon/run-recipe`.
  - A new card must be added to `RECIPES` and both `STRINGS` tables in `koon-welcome`, and to the allowlist in `run-recipe`.
  - `ujust koon-defaults` is a terminal command, **not** a card. So are `koon-audio-eq` and `koon-secureboot` (the latter is allowlisted for the Secure Boot row).
  - The window rebuilds itself when the `TR / EN` button is pressed, so every visible string must come from `STRINGS` through `self.t`, and widget state that must survive a rebuild is kept in `state_texts` and `shown_results`.
- **Commands:** `ujust` recipes are in `files/system/usr/share/ublue-os/just/60-koon.just`.
- **Artwork:** PNGs and logo SVGs are generated. Edit `branding/generate.py`, then run `branding/render.sh`.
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
- **Kernel arguments:** keep the four in `koon-kde.yml` (`rd.driver.blacklist=nouveau`, `modprobe.blacklist=nouveau`, `nvidia-drm.modeset=1`, `nvidia-drm.fbdev=1`). `bootc` applies `kargs.d`, but `rpm-ostree rebase` does not; `ujust koon-kargs` adds what is missing.
- **Plymouth:** `files/scripts/koon-plymouth.sh` runs `plymouth-set-default-theme koon` **without `-R`**. In a build container, `-R` targets the build host's kernel and fails.
- **Module order:** `initramfs` **must always be the final step of the build**. It is the last module in `recipes/common.yml`, and `- from-file: common.yml` must stay the last entry in `recipes/koon-kde.yml`. Add edition modules above that line. Do not add a second `initramfs` module.
- **OS identity:** `files/scripts/koon-branding.sh` writes it to `/usr/lib/os-release`; see the rule below. Keep it after every module that installs packages.
- **Image size:** `build.yml` sets `build_chunked_oci: true` and `--compression-format zstd`. Keep both.
  - Keep `rechunk_clear_plan: true`. With the previous image as the baseline, `rpm-ostree` panics in `ostree-ext/src/chunking.rs` (seen with 2026.2 and 2026.3). A first rechunked build does not show this, so before removing the line, confirm two builds in a row pass.
  - Without rechunking, `dnf remove` saves nothing: the files still ship in the base image's layers.
  - Before adding a package to a `remove:` list, dry-run it in the base image (`dnf remove --assumeno`) and read everything it takes with it. Never remove NVIDIA, PipeWire, Plasma or anything `koon-welcome` and `run-recipe` need.
  - A dry run does not execute uninstall scripts, and a plain container lacks BlueBuild's empty `/var/lib/alternatives`. Test a removal with `mkdir -p /var/lib/alternatives` first, or with a real build. `koon-akonadi-records.sh` must stay before the module that removes Akonadi.
  - Keep Nushell (`/usr/libexec/bluebuild/nu`): `default-flatpaks` runs it after boot. Do not set `nushell-version` or add a removal for it.
  - Do not add `rm -rf /var/cache/*` to build scripts. BlueBuild mounts the package caches there during each module, so they never reach a layer.
- **Installed systems:** never tell users or scripts to `rpm-ostree install`. Layered packages stop `bootc` updates. Add packages to a recipe.

### OS branding (do not break repository resolution)

- **Never change `ID=fedora`, `VERSION_ID` or `PLATFORM_ID`**, and do not add `ID_LIKE`. Tools use them to recognise Fedora and to pick repositories and containers. Do not hardcode `VERSION_ID` either (45 today); it follows the base image. Fedora 45 has no `PLATFORM_ID` line, so none is added.
- **Do not bring back the BlueBuild `os-release` module** with `ID`. Change names and links in `koon-branding.sh`, which fails the build if the base's `ID` is not `fedora` or a protected line changes. `PRETTY_NAME` also titles the installed system's boot menu entries.
- **Keep the installed `PRETTY_NAME` ASCII** (`Koon OS (KDE Plasma)`): GRUB's text menu draws `ō` as a gap. `NAME` stays `Kōon OS`. The installer's own `PRETTY_NAME`, set by the ISO script, keeps `ō` because the web installer displays it.
- **The script is in `common.yml` and sets KDE values** (`PRETTY_NAME`, `VARIANT`, `VARIANT_ID=kde`). A second edition must make those per edition first.
- **ISO:** `bluebuild generate-iso` has no product name option. Its `--variant` picks Fedora's installer packages and must stay `kinoite`. `.github/scripts/koon-iso-branding.sh` renames the finished ISO's boot menus (including the copy in the UEFI partition) and adds `images/product.img`.
  - The installer is Anaconda's **web UI**, even with `WEB_UI=false`. Its header and welcome text come from the installer's `os-release`, not from `.buildstamp`. Override only `NAME` and `PRETTY_NAME` there; Anaconda selects its profile with `ID` and `VARIANT_ID`.
  - Keep the boot menu titles and `.buildstamp`'s `Product=` ASCII (`Koon OS`). GRUB's text menu draws `ō` as a gap, and `Product=` also goes into a Latin-1 HTTP User-Agent, device names and boot entry names.
  - Keep the volume label, `inst.stage2` arguments and the version unchanged.
  - Run it before the `sha256` step. It rewrites the media checksum, which the default "Test this media" entry verifies.
  - After a change here, or a new Fedora release, boot the ISO in a VM. Matching files do not show which text the installer displays.

## 3. Secure Boot (document and preserve)

The image's kernel carries both a Fedora and a BlueBuild signature. The NVIDIA modules are signed by **BlueBuild only**, so with Secure Boot on, its Machine Owner Key (MOK) must be enrolled once. The certificate is `/etc/pki/akmods/certs/akmods-blue-build.der`. It is not the Universal Blue key.

On the next boot after queuing the key: **Enroll MOK > Continue > Yes**, enter the password, then reboot. The password depends on how the key was queued:

| How the key was queued | Password |
|---|---|
| `ujust enroll-secure-boot-key`, on a running Kōon OS | `bluebuild` |
| ISO installer (`ENROLLMENT_PASSWORD` in `build-iso.yml`) | `koonos` |
| `ujust koon-secureboot`, or the welcome window's **Enroll key** button | `koonos` |
| Manual `sudo mokutil --import`, before rebasing (see README) | chosen by the user |

`universalblue` is **not** the password for any of these.

- `ujust enroll-secure-boot-key` comes from the base image (`/usr/share/bluebuild/justfiles/30-secureboot.just`). It does not exist before the system runs Kōon OS, so the rebase instructions must keep the manual method.
- Always keep Secure Boot enrolment in `README.md`, `README.tr.md` and any onboarding text, including the welcome app if it gains setup guidance. Never remove it while shortening or restructuring docs.
- The READMEs cover the manual, ISO, `ujust koon-secureboot` and `ujust enroll-secure-boot-key` methods. Keep all four.
- `koon-secureboot` is allowlisted in `run-recipe` and run by the welcome window's Secure Boot row, which is not a card. It reads the key from `/etc/pki/akmods/certs/akmods-blue-build.der`.
- If the base image changes, check the password and key in its files before editing these docs.

## 4. Fast ISO download (`aria2c`, 16 connections)

Browser and `gh run download` artifact downloads use one stream and have been heavily throttled. Whenever documenting or scripting retrieval of the `build-iso.yml` ISO, use this command unchanged. It needs `aria2c`, `unzip` and a signed-in `gh`.

```bash
mkdir -p ~/Downloads/koon-iso && cd ~/Downloads/koon-iso
RUN_ID=$(gh run list --workflow=build-iso.yml --repo egehansimarikk/koon-os --status success --limit 1 --json databaseId -q '.[0].databaseId')
ART_ID=$(gh api "repos/egehansimarikk/koon-os/actions/runs/${RUN_ID}/artifacts" --jq '.artifacts[0].id')
aria2c -x 16 -s 16 -k 2M -o koon-os-kde-latest-iso.zip "$(curl -sI -H "Authorization: Bearer $(gh auth token)" "https://api.github.com/repos/egehansimarikk/koon-os/actions/artifacts/${ART_ID}/zip" | awk '/^[Ll]ocation:/ {print $2}' | tr -d '\r')"
unzip -o koon-os-kde-latest-iso.zip && rm koon-os-kde-latest-iso.zip
```

- Keep URLs as plain text. A Markdown link inside the command breaks it.
- Then verify the ISO: `sha256sum -c *.iso.sha256`.
- The command takes the newest successful run, whatever its image tag; the `latest` in the zip name is only a local filename. The ISO inside is named `koon-os-kde-<tag>.iso`.
- Artifacts expire after 1, 7 (default) or 30 days. If the download fails for an expired artifact, run `build-iso` again.
- Never print, log or commit the `gh` token or the temporary download URL.

## 5. Conventions

- **Docs:** `README.md` (English) and `README.tr.md` (Turkish) must say the same thing. Update both in one change.
- **UI text:** every welcome app string needs `en` and `tr` entries with the same placeholders. Desktop entries need their `Name[tr]` and `Comment[tr]` lines kept current. `tr_*` locales get Turkish; all others get English.
- **New executables:** set the executable bit in git. For files under `files/system/`, also add them to the `chmod` snippet in `common.yml`.
- **Overlay hygiene:** everything in `files/system/` ships. `python3 -m py_compile` writes `__pycache__` next to the source, so use the check below instead.
- **Security:** keep `files/system/etc/udev/rules.d/92-viia.rules` free of rules; it overrides a base rule that opens every HID device to all users. Never commit `cosign.key` or `cosign.private`.
- **CI:** a push to `main` publishes the image (Markdown-only pushes are skipped), and `build.yml` also rebuilds daily. Work on a branch and open a pull request; same-repository pull requests get a real build. `build-iso.yml` runs only by hand.

## 6. Checks before committing

```bash
bluebuild validate recipes/koon-kde.yml   # if installed; say so if it is not
python3 -c 'import sys; [compile(open(f, encoding="utf-8").read(), f, "exec") for f in sys.argv[1:]]' \
    files/system/usr/bin/koon-welcome files/system/usr/libexec/koon/missing-kargs
for f in files/scripts/*.sh .github/scripts/*.sh files/system/usr/libexec/koon/run-recipe files/system/usr/bin/ujust; do bash -n "$f"; done
```

Run `shellcheck` on those shell files when available. The repository has no automated tests. A passing check or container build does not prove that the image boots, loads NVIDIA or shows the desktop correctly; state what was not tested on a VM or real hardware.
