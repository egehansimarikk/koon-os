# Kōon Files

A fast file manager for Kōon OS, written in Rust with [Slint](https://slint.dev).
It takes its colours from the wallpaper like all Kōon apps, light or dark and
optionally translucent, and runs on any Wayland or X11 desktop.

## Build and run

Needs Rust 1.97 or later, `fontconfig` and `xdg-open` (package `xdg-utils`).
Kōon Files is part of the Cargo workspace one folder up (see
[its guide](../AGENTS.md)), so what you build ends up in `../target`.

```sh
cargo run --release -p files-ui              # opens the home folder
cargo run --release -p files-ui -- ~/Music   # opens a folder
```

To install it, copy

| From | To |
|---|---|
| `../target/release/koon-files` | `/usr/bin/` |
| `assets/koon-files.desktop` | `/usr/share/applications/` |
| `assets/koon-files.svg` | `/usr/share/icons/hicolor/scalable/apps/` |

## Shortcuts

| Keys | |
|---|---|
| `Enter`, double click | Open |
| `Ctrl+C` `Ctrl+X` `Ctrl+V` | Copy, cut, paste |
| `Ctrl+Shift+C` | Copy the path as text |
| `F2` | Rename; `Enter` applies, `Escape` cancels |
| `Delete` | Move to the trash |
| `Ctrl+Shift+N` | New folder |
| `Ctrl+A`, `Ctrl`/`Shift`+click, `Shift`+arrows | Select several items |
| `Backspace`, `Alt+Up` | Parent folder |
| `Alt+Left` `Alt+Right` | Back, forward |
| `Ctrl+L` | Type a path (also a click beside the breadcrumbs) |
| `Ctrl+F` | Filter the folder |
| `Ctrl+H` | Show hidden files |
| `Ctrl+1` `Ctrl+2` | List, grid |
| `F5`, `Ctrl+R` | Reload |
| `Escape` | Close the menu, field, question or filter; then deselect |

## Devices

The sidebar lists drives, partitions and USB sticks, and follows by itself when
one is plugged in, mounted or unmounted, here or by another program. It needs
`udisks2`, and a Polkit agent for drives that ask for a password.

A click opens a device and mounts it first if needed; a small ring on the icon
marks one that isn't mounted. The button beside the name unmounts it, after
which it can be unplugged. The running system has no such button. Swap,
unformatted partitions, EFI and `/boot` partitions and image files are left out;
the `[devices]` settings show the last three.

## Settings

`~/.config/koon/files.toml`; every key is optional. See
[assets/files.toml](assets/files.toml) for all of them with their defaults.
Appearance settings that are missing there are taken from koon-shell's
`shell.toml`. A value that can't be used is reported on stderr and replaced by
its default. Colours follow the wallpaper through `~/.config/koon/theme.toml`,
also in an open window; `accent` and `[colors]` in `files.toml` override them.

### Translucent window

The window is solid by default, because text behind it would show through
unless the compositor blurs it, and koon-shell's Wayfire settings blur only the
panel, dock and launcher. To get the translucent look, switch on both:

1. The blur, by adding the window to the rule in
   `~/.config/koon/wayfire/wayfire.ini`. Wayfire applies it to windows opened
   from then on:

   ```ini
   [blur]
   blur_by_default = app_id is "koon-panel" | app_id is "koon-dock" | app_id is "koon-launcher" | app_id is "koon-files"
   ```

2. The translucency, in `~/.config/koon/files.toml`, then open a new window:

   ```toml
   [appearance]
   blur = true
   glass_opacity = 0.78   # 0.50–0.95
   ```

`blur = false` or `performance_mode = true` in `shell.toml` stops the blur for
every window, so the window is solid then too. The power-saver profile and
software rendering also stop it, but without a setting that koon-files could
read: keep `blur = false` if you use them often. The same setting works with any
other compositor that is set up to blur this window.

## Layout

| | |
|---|---|
| `crates/files-core` | Everything about files, without any UI: listing, sorting, filtering, history, places, jobs, trash, and `devices` (UDisks2) |
| `crates/files-ui` | The window. `src/` is the logic, `ui/` the Slint files; also a library, for koon-shell |

Jobs (copy, move, rename, new folder, trash) run on their own threads, report
through a channel and can be cancelled. A copy is written to a hidden `.part`
file and gets its name when it is complete, so neither an error nor cancelling
leaves half a file behind. Moving to another file system copies, compares the
checksums and only then removes the source.

```sh
cargo test -p files-core -p files-ui   # never touches your real trash, files or drives
cargo clippy -p files-core -p files-ui --all-targets
cargo run -p files-ui --example snapshots -- FOLDER OUTPUT_DIR   # pictures of every state
cargo run -p files-core --example devices                        # lists your drives, changes nothing
```

See [DESIGN.md](DESIGN.md) for the design rules.

## Not in v0.1.1

- Encrypted drives are listed but can't be unlocked here, and drives are
  unmounted but not turned off.
- Folders don't refresh when another program changes them; press `F5`.
- Cut, copy and paste work inside one window, not with other apps.
- The trash can be opened, but not restored from or emptied.
- No thumbnails, network mounts, second pane, archives or drag and drop.
- Extended attributes and hard links are not preserved by a copy.
- The [`trash`](https://crates.io/crates/trash) crate is no longer maintained.
  It is used in one file only, `files-core/src/trash.rs`.

## License

GPL-3.0, see [LICENSE](LICENSE).
