# Kōon Store

[![CI](https://github.com/egehansimarikk/koon-os/actions/workflows/build.yml/badge.svg)](https://github.com/egehansimarikk/koon-os/actions/workflows/build.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

A fast, standalone software center for **Kōon OS** and other Linux desktops, written in
Rust with [Slint](https://slint.dev) and the shared Material You 3 crate `koon-m3`.
Wayland first, with an X11 fallback.

> **Türkçe özet — Kōon Mağazası.** Kōon Mağazası, Kōon OS ve diğer Linux masaüstleri için
> hızlı bir yazılım merkezidir. Kōon uygulamaları kendiliğinden yüklenir (Kōon
> sunucusundaki liste, yedek olarak GitHub Releases; isteğe bağlı kendi `apps-manifest.json`
> adresiniz de kullanılabilir), Flathub uygulamaları Flathub API v2 ile gezilir ve `flatpak` komutuyla
> güvenle kurulur, güncellenir, kaldırılır ve başlatılır (kullanıcı veya sistem kapsamı).
> Ağ erişimi yalnızca HTTPS ile `curl` üzerinden yapılır. Arayüz Türkçe ve İngilizcedir;
> Material You 3 temasının birden çok vurgu rengi vardır. GNU GPL v3.0 ile lisanslıdır.
> Kurulum için aşağıdaki [Installation](#installation) bölümüne bakın.

## Overview

The store covers two sources:

- **Kōon apps**, which load by themselves: from the hosted Kōon manifest, completed and
  backed up by a built-in registry that reads each app's latest GitHub release.
- **Flathub**, through its public API (v2) and the `flatpak` command.

It does not manage RPM/DNF/OSTree packages, has no accounts or reviews, and runs no
background service.

## Features

- **Automatic Kōon Apps.** Nothing to configure: the store reads the hosted Kōon manifest (or
  each app's latest GitHub Release) and offers install, update and uninstall of AppImage,
  `.tar.gz` and `.rpm` files. A download is checked against its SHA-256 when the source gives
  one. Point the store at your own [`apps-manifest.json`](#apps-manifestjson) to override
  the list.
- **Flathub browsing and safe Flatpak management.** Search and browse Flathub through API v2;
  install, update, uninstall and launch apps with the `flatpak` CLI, in **user** or **system**
  scope. Commands are built as argument lists (never through a shell) and app ids are validated.
- **Task queue.** Installs, updates and removals show live progress in a task drawer and can be
  cancelled.
- **HTTPS-only networking.** All network access goes through `curl`; `http://` addresses are
  refused, also after redirects. No TLS/HTTP stack is built into the program.
- **XDG-friendly.** Settings in `$XDG_CONFIG_HOME`, API answers and icons cached in
  `$XDG_CACHE_HOME` (15 minutes), the last good answer shown when offline.
- **Material You 3 theming.** Light, dark or system theme, and multi-color accents
  (system wallpaper, blue, violet, teal, green, amber, coral, slate).
- **Self-updating, the way it was installed.** Kōon Store checks GitHub Releases for a newer
  version (at most once an hour, quietly) and shows a small notice. A portable copy replaces
  itself, a `.deb`/`.rpm` install is upgraded through `pkexec`, and anything else only links to
  the release. See [Updating Kōon Store](#updating-kōon-store).
- **English and Turkish** interface.

## Screenshots

_Screenshots will be added here._

<!--
![Home](docs/screenshots/home.png)
![App page](docs/screenshots/app.png)
-->

## Installation

Download the latest files from the [Releases page](https://github.com/egehansimarikk/Koon-Store/releases).
Every release lists the SHA-256 sums in `SHA256SUMS.txt`:

```sh
sha256sum -c SHA256SUMS.txt --ignore-missing
```

Releases are built for **x86_64** Linux.

**Debian / Ubuntu (`.deb`)**

```sh
sudo apt install ./koon-store_<version>_amd64.deb
```

**Fedora / openSUSE (`.rpm`)**

```sh
sudo dnf install ./koon-store-<version>-1.x86_64.rpm
```

**Any distribution (`.tar.gz`)**

```sh
tar xzf koon-store-<version>-x86_64-linux.tar.gz
cd koon-store-<version>-x86_64-linux
./koon-store
# optional: desktop entry and icon for the current user
install -Dm644 assets/koon-store.desktop ~/.local/share/applications/koon-store.desktop
install -Dm644 assets/koon-store.svg ~/.local/share/icons/hicolor/scalable/apps/koon-store.svg
```

**Runtime requirements.** `curl` (all network access goes through it) and, to install Flathub
apps, `flatpak` with the `flathub` remote:

```sh
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
```

Flathub set up system-wide works too: until you choose a scope in Settings, the store uses the
installation Flathub is in (yours, if it is in both). The store tells you in a banner when
`flatpak` or Flathub is missing, and browsing still works.

## Updating Kōon Store

On start (unless you switch it off in Settings → *Kōon Store updates*), and when you press
**Check now** or Ctrl+R, the store asks GitHub for the latest release of
`egehansimarikk/Koon-Store`. The answer is cached for an hour, a failure (offline, GitHub's rate
limit) is silent, and only stable `vX.Y.Z` releases newer than the running version count. A small
notice shows `current → new`, how this copy was installed, and a button.

How the store was installed is detected from where the program runs:

| Detected | How | What the button does |
| --- | --- | --- |
| **Portable** (tarball, a folder you can write, outside `/usr`) | `koon-store` is replaced in place | *Update now*, then *Restart*. Your launcher (`~/.local/share/applications/koon-store.desktop`, keeping its `Exec=` line) and icon are refreshed only if they already exist |
| **`.deb`** (`/usr/bin/koon-store` owned by the `koon-store` dpkg package) | `pkexec apt-get install -y <file>` (or `dpkg -i`) | *Update now* asks for the administrator password |
| **`.rpm`** (owned by the `koon-store` rpm package) | `pkexec dnf install -y <file>` (or `rpm -Uvh`) | *Update now* asks for the administrator password |
| **Immutable / OSTree / bootc** (`/run/ostree-booted`, or a read-only `/usr`) | nothing is written | System builds update with the OS image: *View release* and *Check now* |
| **Development build** (inside a Cargo `target/` folder, or `~/.cargo/bin`) | never overwritten | *View release* |
| **Unknown** (somewhere only an administrator can write, owned by no package) | nothing is written | *View release* |

Every update downloads the matching release file **and** `SHA256SUMS.txt` over HTTPS (`curl`,
GitHub only), and refuses to continue unless the SHA-256 of the file matches. A portable update
also runs the new program with `--version` before it replaces the old one. The checksum file
comes from the same release, so it protects against damaged or swapped downloads, not against a
compromised release. Updates are published for x86_64 only; other machines get *View release*.

## Building from source

Requires Rust 1.97 or newer (edition 2024) and the Linux development libraries Slint's
windowing backends need. On Debian/Ubuntu:

```sh
sudo apt install build-essential pkg-config libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libfontconfig1-dev libwayland-dev libegl1-mesa-dev libgl1-mesa-dev
```

```sh
cargo run --release                  # the window
cargo run -- org.mozilla.firefox     # open straight to an app (also: koon:<id>)
cargo run -- --help
cargo test --locked
```

Kōon Store is part of the Cargo workspace one folder up (see [its guide](../AGENTS.md)): run these
in this folder, and find what they build in `../target`. `koon-m3` and its sibling crates come from
`../koon-apps/crates`, so a change there is in the next build of the store.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Ctrl+F, Ctrl+K | Focus the search field |
| Ctrl+R | Refresh |
| Esc | Close dialog, then task drawer, then app page, then clear search |

## Settings

Stored in `$XDG_CONFIG_HOME/koon-store/settings.json` (usually
`~/.config/koon-store/settings.json`), written when you change something:

| Key | Values |
| --- | --- |
| `theme` | `system`, `light`, `dark` |
| `accent` | `system` (wallpaper), `blue`, `violet`, `teal`, `green`, `amber`, `coral`, `slate` |
| `flatpak_scope` | `user` or `system`. Absent until you choose: then `system` if Flathub is set up only system-wide, else `user` |
| `manifest_url` | optional address of your own manifest; empty (the default) uses the [default list](#where-the-kōon-apps-come-from) |
| `check_updates` | `true` (default) or `false`: look for a new Kōon Store on start. "Check now" and Ctrl+R still work |

`KOON_STORE_MANIFEST_URL` overrides `manifest_url` for one run. In Settings the
address is hidden until you choose "Use my own manifest address…"; "Reset to
default" clears it.

The accent is a seed colour from which `koon-theme` makes a whole Material You 3
palette, surfaces included. "System" uses the palette of the wallpaper, as every
Kōon app does, and follows it live. The accent itself is only on Install and
Update buttons and focus rings, and a soft tone of it marks the current page, so
icons and screenshots stay the colourful part.

## Files

| Where | What |
| --- | --- |
| `$XDG_CONFIG_HOME/koon-store/settings.json` | settings |
| `$XDG_CACHE_HOME/koon-store/` | API answers (15 min; the latest Kōon Store release 60 min) and icons; "Clear cache" in Settings empties it |
| `$XDG_CACHE_HOME/koon-store/self-update/` | the file of an update while it is installed; emptied afterwards |
| `~/.local/share/koon-store/apps/<id>/` | Kōon apps the store installed |
| `~/.local/share/koon-store/installed.json` | which Kōon apps and versions those are |
| `~/Downloads/` (or `XDG_DOWNLOAD_DIR`) | `.rpm` files saved on request |

## Where the Kōon apps come from

Nothing needs to be configured. On start the store loads the Kōon apps and
Flathub's popular apps together, and picks the Kōon list in this order:

1. **Your own address** (Settings, or `KOON_STORE_MANIFEST_URL`), if you set
   one. It is used alone; if it fails, the error is shown rather than hidden.
2. **The hosted manifest**, `https://koon-os.duckdns.org/apps-manifest.json`
   (`DEFAULT_MANIFEST_URL` in `src/builtin.rs`), refreshed by the server every
   15 minutes. For an app of the built-in list it gives the version and
   downloads; name, summary, icon and the program inside an archive stay the
   store's. An app it leaves out is asked of GitHub.
3. **The built-in list** (`APPS` in `src/builtin.rs`): Prism, Neiro, Nocturne,
   Kōon DSP, Kōon Notes and the Kōon Suite (`koon-apps`). Used when the hosted
   manifest cannot be. For each, the store asks GitHub for `releases/latest` of
   the repository under `egehansimarikk` and offers its `.AppImage`, `.tar.gz`
   and `.rpm` files, checked against GitHub's SHA-256 digest. A repository
   without a release is still listed.

A download is checksum-verified when its asset has a `sha256` or GitHub's
`digest` field, as those of the hosted manifest do.

Answers are cached for 15 minutes in `$XDG_CACHE_HOME/koon-store/api/`. If a
server cannot be reached, the last saved answer is shown and marked old; for the
hosted manifest, GitHub is tried first.

## Kōon apps that are part of the system

A Kōon app that is already installed system-wide, such as the ones preinstalled on Kōon OS, shows
as installed with a **System** label and an **Open** button. The store does not install a second
copy, and never updates or removes the system's. It looks for `prism`, `neiro`, `nocturne-deezer`,
`koondsp-ui`, `koon-notes` and `koon-hub` (the Kōon Suite) in `/usr/bin`, `/usr/local/bin`, `/bin`
and `PATH`, ignoring everything in your home folder. Where there is `rpm`, the owning package gives
the version, and a program of the same name from another package is ignored. If you also installed
a copy from the store, that one is shown, so you can remove it.

**Prism is the exception.** A browser must not wait for the next system update, so when the system's
Prism is older than the latest release, the store offers the update and installs it in your home
folder. Its menu entry has the same name as the system's (`prism.desktop`), so dock pins and the
default browser start the newer copy. `koon-store --tidy` removes the copy, but not your profiles,
once the system's is as new; Kōon OS runs it at every login.

## `apps-manifest.json`

The format of a manifest, for your own address. It must
be `https://`; for testing a manifest before publishing, an absolute path or
`file://` address works too.

```json
{
  "schema": 1,
  "apps": [
    {
      "id": "prism",
      "name": "Prism",
      "summary": "The Kōon browser",
      "description": "A fast browser.\nLonger text, shown on the app page.",
      "version": "1.4.2",
      "developer": "Kōon",
      "license": "GPL-3.0-or-later",
      "icon": "https://example.org/prism.png",
      "homepage": "https://example.org/prism",
      "repo": "https://github.com/egehansimarikk/Prism",
      "categories": ["Network", "WebBrowser"],
      "flatpak_id": "org.koon.Prism",
      "screenshots": ["https://example.org/prism-1.png"],
      "assets": [
        {
          "arch": "x86_64",
          "type": "appimage",
          "url": "https://example.org/Prism-1.4.2-x86_64.AppImage",
          "sha256": "<64 hex characters>",
          "size": 52428800
        },
        {
          "arch": "aarch64",
          "type": "tar.gz",
          "url": "https://example.org/prism-1.4.2-aarch64.tar.gz",
          "exec": "prism/bin/prism"
        },
        { "arch": "x86_64", "type": "rpm", "url": "https://example.org/prism-1.4.2.x86_64.rpm" }
      ]
    }
  ]
}
```

Fields (all optional except what is marked):

| Field | Meaning |
| --- | --- |
| `id` | **Required** unless `name` is given (then a slug of it is used). Letters, digits, `.`, `_`, `-`; becomes a folder name. |
| `name` | Display name. Defaults to `id`. |
| `summary` | One line for cards. Defaults to the first sentence of `description`. |
| `description` | Plain text for the app page. |
| `version` | Compared with the installed version to offer an update. GitHub's `tag_name` (`v1.4.2`) is read too. |
| `developer`, `license` | Shown as chips on the app page. |
| `icon`, `screenshots` | `https://` addresses; others are ignored. |
| `homepage`, `repo` | `https://` links. |
| `categories` | Free text. |
| `flatpak_id` | If the app is also a Flatpak: used to install it from Flathub when there is no download for this machine, and to merge the Kōon and Flathub entries in search. |
| `assets[]` | Downloads. `arch`: `x86_64`, `aarch64` or `any` (guessed from the address when missing). `type`: `appimage`, `tar.gz` (also `tgz`) or `rpm` (guessed from the address when missing). `sha256` (or `digest`, `sha256:<hex>`): checked after download when present. `platform`: anything but `linux`, `any` or `all` is ignored. `exec`: for archives, the program to start, relative to the archive root. `size`: bytes, for the progress bar. |

What is also accepted: a bare array instead of `{"apps": [..]}`, `apps` as an
object keyed by id, `assets` as an object keyed by architecture, and common
alternative key names (`title`, `author`, `website`, `downloads`, …). An entry
without a usable id or name is skipped and the rest still load. Only invalid
JSON, or a file with no list of apps, is an error, and Flathub keeps working
either way. When the network fails, the last good copy is shown with a note.

How downloads are handled:

- **AppImage:** saved to `~/.local/share/koon-store/apps/<id>/` and made executable.
- **tar.gz:** the file list is checked first (no absolute paths or `..`), then
  extracted into the same folder. Give `exec` for the store to be able to
  start it; without it the app installs but has no Open button.
- **rpm:** after an explicit confirmation it is only *downloaded* to your
  Downloads folder. Kōon Store never installs system packages.
- **Application menu:** an AppImage, or an archive with a program, gets
  `applications/<name>.desktop` and an icon under `icons/hicolor/` in
  `$XDG_DATA_HOME` (`~/.local/share`). The release's own `.desktop` file is used
  when valid, with `Exec=` and `Icon=` rewritten to absolute paths. The store
  only changes entries it wrote; another working launcher of the same name is
  left alone, and a broken one is kept as `<name>.desktop.orig`.
- Older versions are removed after a new one is in place. Uninstall removes the
  folder, the menu entry and the icon.

## Known limits

- `flatpak` prints no percentages when its output is not a terminal, so Flatpak
  installs show an indeterminate bar with the current step ("Installing
  runtime/…"). Kōon downloads show real progress.
- System-scope Flatpak operations rely on polkit to ask for permission.
- Flatpak operations run one at a time; Kōon downloads run in parallel.

## Contributing

Bug reports and feature requests are welcome through the
[issue templates](https://github.com/egehansimarikk/Koon-Store/issues/new/choose). Before sending
a change, read [CLAUDE.md](CLAUDE.md) (the engineering guide, for humans too) and run:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Unit tests cover the manifest, Flathub responses, `flatpak` output, search and merging,
settings, the cache and the installer. `src/app_tests.rs` drives the real window on Slint's
testing backend (no display needed). They never touch the network or run `flatpak`.

## License

Kōon Store is free software, licensed under the **GNU General Public License v3.0 or later**
(GPL-3.0-or-later). See [LICENSE](LICENSE) for the full text.
