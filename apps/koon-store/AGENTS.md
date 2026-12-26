# AGENTS.md — engineering guide

Kōon Store (Kōon Mağazası): a Linux software center for Kōon apps and Flathub. Rust + Slint,
Material You 3 through the `koon-m3` crate. Wayland first, X11 fallback. License: GPL-3.0-or-later.
Users' docs are in [README.md](README.md); this file is for people (and AIs) changing the code.

## Architecture

```
build.rs            compiles ui/main.slint; finds koon-m3's Slint library (see "koon-m3" below)
packaging/          nfpm.yaml (.deb/.rpm layout), changelog-notes.sh (release notes from CHANGELOG.md)
ui/                 main.slint, components.slint, icons/ — all Slint; text via Strings.t("key")
assets/             koon-store.desktop, koon-store.svg, apps/ (bundled icons of the built-in Kōon apps)
src/main.rs         CLI (`APP_ID`, --help, --version), tracing setup, calls koon_m3::run
src/app.rs          State (`App`), `Message`, `App::update` -> `Task`s. All logic, no blocking
src/view.rs         Window: callbacks -> `Message`s; state -> Slint properties after each batch
src/system_apps.rs  Kōon apps that are part of the system (preinstalled): found, shown, never changed
src/models.rs       The one `AppEntry` model both sources become; search/merge/compare. No I/O, no GUI types
src/builtin.rs      Automatic Kōon registry + manifest priority (below)
src/koon_manifest.rs  Parser for apps-manifest.json (lenient: bad entries skipped, bad JSON is an error)
src/flathub.rs      Flathub API v2 client and response parsing
src/flatpak.rs      The `flatpak` CLI wrapper and output parsers; streams progress
src/install.rs      Installing Kōon apps (AppImage, tar.gz; rpm is download-only), installed.json
src/net.rs          HTTPS through `curl` (the only network code)
src/cache.rs        On-disk cache under $XDG_CACHE_HOME/koon-store (api/ 15 min TTL, icons/)
src/settings.rs     settings.json under $XDG_CONFIG_HOME/koon-store; loading never fails
src/self_update.rs  The store updating itself: release check, install-method detection, apply (below)
src/desktop.rs      Menu entry and icon of an installed Kōon app (only touches files it marked)
src/images.rs       Icon/screenshot decoding off the UI thread into SharedPixelBuffer
src/worker.rs       Turns reporting background work into a Stream; dropping it cancels the work
src/strings.rs      Every user-visible sentence, per language (EN, TR)
src/app_tests.rs    Drives the real window on Slint's testing backend (no display, no network)
```

### The loop

`koon_m3::run(APP_ID, app, boot, view::window)` owns the event loop. Window events and finished
background work become `Message`s; `App::update(msg)` mutates state and returns `Task`s
(network, `flatpak`, disk) whose results come back as more `Message`s. `view.rs` then syncs the
window from the state. Never block in `update` or in a callback: every request, process and file
access is a `Task` on the tokio runtime (`rt`, `process`, `fs` only).

### Off-thread work

- Network, `flatpak` and disk work run as tasks; decoding of images happens off the UI thread.
- Long operations (installs, updates, removals) are streams built with `worker::stream`. Child
  processes use `kill_on_drop`, so cancelling = dropping the stream.
- The **flatpak queue** runs one operation at a time (Flatpak locks its repository); Kōon
  downloads run in parallel. Progress is a bar of unknown length when `flatpak` prints no
  percentages (it does not on a pipe).
- System-scope Flatpak operations rely on polkit for the password prompt; the store never runs `sudo`.

### Networking: `net.rs`

HTTPS only, via the `curl` binary: no reqwest/hyper/TLS in this program. Addresses must be
`https://` (also after redirects); arguments are passed one by one, never through a shell; the only
identifier sent is the `koon-store/<version>` User-Agent. Every download goes through a `.part` file
and is checked against the manifest/GitHub `sha256` when one is known. `flatpak` commands also take
argument lists, with ids validated first and `LC_ALL=C` output so the parsers are locale-proof.

### Kōon app sources: `builtin.rs`

The Kōon list is chosen in this order, and the first that applies wins:

1. **User manifest** (`manifest_url` in settings, or `KOON_STORE_MANIFEST_URL`): used alone; its
   errors are shown, never hidden.
2. **`DEFAULT_MANIFEST_URL`** in `builtin.rs` (the hosted manifest). For registry apps it gives
   version and assets only; identity and each tarball's `exec` come from `APPS`. Registry apps it
   omits are asked of GitHub. A stale saved copy gives way to GitHub when GitHub answers in full.
3. **Built-in registry** (`APPS`): per repository under `egehansimarikk`, `releases/latest` on GitHub
   gives the version and the `.AppImage` / `.tar.gz` / `.rpm` assets with GitHub's SHA-256 digest.
   A repository without a release is still listed.

Answers are cached 15 minutes (`cache.rs`) to stay inside GitHub's 60 anonymous requests/hour; on
network failure the last saved answer is shown and marked old. Adding a Kōon app = a new entry in
`APPS` plus its icon in `assets/apps/`.

### Self-update: `self_update.rs`

Pure logic first, effects last, so most of it is unit-tested without a network:

- `Version` (strict `X.Y.Z`; prereleases and malformed tags are `None`), `parse_latest` (GitHub's
  `releases/latest` JSON → `Release`; drafts/prereleases/odd tags → `None`). **Download and page
  addresses are built from the validated tag, never taken from the API answer.**
- `check` caches the answer 60 min (`Fresh::Reload` reuses one younger than 1 min) and degrades to
  `CheckError::{Offline, RateLimited}`, which the UI shows only after a manual check.
- `classify(&Facts) -> Method` is pure; `detect()` gathers the facts (`current_exe` canonicalized,
  `/run/ostree-booted`, `/proc/self/mountinfo`, `dpkg -S`, `rpm -qf`, writability probe). Order:
  dev (`target/{debug,release}`, `~/.cargo/bin`) → in `/usr` (immutable → deb → rpm → unknown) →
  writable folder outside `/usr` (portable) → unknown.
- `State` is what `App.updater` holds; `State::notice()/buttons()` decide what the window shows, and
  `State::plan()` returns `None` unless an update may actually run (newer, supported method,
  x86_64, not already running). Dev/immutable/unknown never get a `Plan`.
- `apply(Plan)` is a `worker::stream`: download `SHA256SUMS.txt` + the artifact (`net.rs`/`curl`),
  **verify SHA-256 before anything is applied**, then portable = extract the one member to a temp
  file beside the executable → `--version` must print `koon-store <version>` → `rename` over the
  executable; deb/rpm = `pkexec` + an argument list. Privileged tools are found only in
  `/usr/bin`, `/usr/sbin`, `/bin`, `/sbin` (never via the user's `PATH`) and run with an absolute
  file path; the package manager is not `kill_on_drop`.
- File names must match `.github/workflows/release.yml` (`artifact_name`); change both together.

### The shared crates

`koon-m3`, `koon-i18n`, `koon-sys` are **path dependencies** on `../koon-apps/crates`, declared once
in the workspace's `../Cargo.toml` ([its guide](../AGENTS.md)). koon-m3 brings `../koon-theme`, the
palette and controls of all Kōon apps. `build.rs` gives the Slint compiler both as the `@koon` and
`@koon-theme` libraries. A change to either changes the store too: run the store's tests as well.

**No colour is written into the store.** `.slint` files use the roles of `Theme`; the presets in
`settings.rs` are only seeds for a palette.

## Strict rules

- **Versions:** bump only the **patch** number (0.1.0 → 0.1.1) unless the maintainer explicitly says
  otherwise. A release needs `Cargo.toml` version, `../Cargo.lock` (`cargo check`), a `CHANGELOG.md`
  entry and the tag `vX.Y.Z` to agree; the release workflow fails if the tag and `Cargo.toml` differ.
- **Strings:** every user-visible text lives in `src/strings.rs`. Add a key to **both** the English
  and Turkish tables in the same change (a missing Turkish key silently falls back to English; a
  missing English key shows the key). Never hard-code text in `.slint` or in Rust.
- **Dependencies:** keep it light. No Tauri, reqwest, hyper, openssl/rustls, GTK/Qt bindings, or
  async runtimes beyond the current tokio features. Prefer `std`, `curl` and the `flatpak` CLI.
  A new dependency needs a reason in the PR description.
- **Safety:** no `unsafe` (the crate denies it); no shell strings; HTTPS only; `.rpm` files of
  *other* apps are only downloaded, never installed (only the store's own update may call
  `pkexec`); every self-update file is checksum-verified first; tests must not touch the network,
  run `flatpak` or `pkexec`.
- **Docs:** user-visible changes go in `CHANGELOG.md` (`[Unreleased]`) and, if they change behaviour
  described there, in `README.md`.
- **Formatting:** `rustfmt.toml` is authoritative (max width 120); run `cargo fmt`.

## Verify before every commit

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

In this folder they cover the store only; Kōon OS's `build.yml` runs them for the whole workspace.
The workflows in `.github/workflows` belong to the store's former repository and do not run here:
`release.yml` built its releases on a `vX.Y.Z` tag (tarball, `.deb`, `.rpm`, `SHA256SUMS.txt`).
