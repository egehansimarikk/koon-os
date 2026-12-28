# AGENTS.md

Rules for the Kōon apps: one Cargo workspace with one `Cargo.lock`. [`../AGENTS.md`](../AGENTS.md) covers the image they go into. Every app keeps its own layout and its own guide (`AGENTS.md`, or else `README.md`) in its folder; read that before you change the app.

## 1. Apps

| Folder | App | Programs (Cargo package, if named differently) | Editions |
|---|---|---|---|
| `koon-apps` | Kōon Hub and Kōon Welcome | `koon-hub`, `koon-welcome` | all |
| `koon-apps` | Utilities of the Kōon Desktop | `koon-perf`, `koon-capture`, `koon-clip`, `koon-wall` | Shell |
| `koon-disk` | Kōon Disk: disk health and partitions | `koon-disk` | Shell |
| `koon-dsp` | Kōon DSP: the equalizer | `koondsp-daemon`, `koondsp-ui` | all |
| `koon-files` | Kōon Files: a file manager | `koon-files` (`files-ui`) | Shell |
| `koon-shell` | The Kōon Desktop | `koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-lock`, `koon-greeter`, `koon-polkit-agent`, `koon-settings` | Shell |
| `koon-store` | Kōon Store: the software center | `koon-store` | all |

`koon-theme` is the look that the apps share: a Material You 3 palette made from the wallpaper (`~/.config/koon/theme.toml`) and pill-shaped Slint controls. [`docs/slint-m3-migration.md`](docs/slint-m3-migration.md) explains both.

Kōon Store uses `koon-m3`, `koon-i18n` and `koon-sys` from `koon-apps/crates`, and `koon-shell` uses `koon-m3`; the other apps share only `koon-theme`, settings and crates.io dependencies.

`koon-kernel`, Prism, Neiro, Nocturne and Kōon Notes stay in their own repositories.

## 2. UI & Motion Skill Priority

When editing `.slint` files, styling, or animations, apply skills in strict priority order:

1. **`shell-perf-guard` (Highest — veto):** Governs redraw cost, layout stability, and frame pacing. It overrides any visual or animation choice that causes stutter, excessive repaints, or heavy blur/CPU/GPU overhead.
2. **`slint-ui-design` (Structure & tokens):** Governs layout, component hierarchy, spacing, and Material You 3 theming/tokens.
3. **`tactile-motion` (Feel & polish):** Governs timing, easing, press feedback, and state transitions within the limits set by `shell-perf-guard` and `slint-ui-design`.

If rules conflict, follow the higher priority above. In large or frequently updated lists, keep transitions minimal instead of fighting the frame budget.

## 3. Commands

They need Rust 1.97 or newer, a C compiler, clang, make, pkg-config, and the development files of PipeWire, fontconfig and libxkbcommon. `.github/workflows/build.yml` has Fedora's package names.

```bash
cargo run -p koon-hub           # one program
cargo test -p koondsp-core      # one crate
cargo fmt --all
./check.sh                      # what CI checks: format, Clippy, tests, data files
./build.sh                      # release builds of all apps, into ../files/apps
./build.sh koon-files           # of one app
```

Without `-p`, Cargo works on all crates, from an app's folder too. Only in `koon-disk` and `koon-store`, which are single crates, it means the app. Do not run `check.sh` as root.

A full `target/` takes about 20 GB. `cargo clean` empties it.

## 4. Rules

- **One root manifest.** `Cargo.toml` here has the members, the shared dependencies, the lints, the profiles and the patches; Cargo reads `[profile]` and `[patch]` nowhere else. Never give an app its own `[workspace]` or `Cargo.lock`.
- **Shared dependencies** are declared in `[workspace.dependencies]`, once, and used with `workspace = true`. Do not add a second major version of a crate that is already there.
- **Features:** a shared dependency has only the features that every app using it wants. What one app wants on top (a Slint renderer, the runtime of zbus) is turned on in the crate that all other crates of that app depend on: `koon-core`, `koondsp-core`, `files-core`, `koon-sys`, `koon-ipc` or `koon-m3`.
- **Never build a release with `--workspace`.** Cargo merges the features of everything it builds in one call, so Kōon Disk, which draws in software, would also get the OpenGL renderer. `build.sh` calls Cargo once per app.
- **Versions:** each app has its own, in every one of its `Cargo.toml` files. When the app changes for users, bump the **patch** number by default (do not bump minor/major unless explicitly requested), then run `cargo check` for `Cargo.lock`.
- **A new program, desktop entry or icon** has to be added where the app's files are listed: `build.sh` (`koon-files`, `koon-disk`, `koon-store`, and every program), `koon-shell/scripts/install.sh`, `koon-dsp/scripts/stage.sh` or `koon-apps/Makefile`. Then check `../files/scripts/koon-<app>.sh`; `koon-apps.sh` fails on a file it does not know.
- **License:** the apps are GPL-3.0-or-later, the rest of the repository Apache-2.0. Do not copy code from here to there.

## 5. How they reach the image

1. The `apps` job of `.github/workflows/build.yml` runs `check.sh` and `build.sh` in a Fedora container and hands `files/apps` to the four image builds. It skips both while this folder and the workflow are unchanged.
2. `../files/scripts/koon-shell.sh`, `koon-files.sh`, `koon-disk.sh`, `koon-dsp.sh`, `koon-apps.sh` and `koon-store.sh` copy the files into the image and check them. No version is pinned: the image has what this folder has. To go back, revert the commit.

The container's Fedora must not be newer than that of the base images (glibc), and its Rust not older than `rust-version`.

## 6. The apps' former repositories

Each app was moved here from a repository of its own. Those still have the `.deb`, `.rpm`, AppImage and `.tar.gz` downloads for other distributions, which the updaters of Kōon Disk, Kōon DSP and Kōon Store look for. On Kōon OS these updaters install nothing.

- GitHub runs only the workflows in `../.github`. Those in the apps' folders show how the downloads were built. Keep them: tests of `koondsp-ui` and `koon-dist` read them.
- Kōon Notes gets `koon-m3` and other crates from the former `koon-apps` repository, not from here.
