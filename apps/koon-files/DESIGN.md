# Kōon Files design

The design system is that of all Kōon apps: `../koon-theme`, explained in
`../docs/slint-m3-migration.md`. This file only records what a file manager adds
to it or does differently.

## Tokens

Colours, text sizes and the shared controls come from `koon-theme`'s `Theme`.
What `files.toml` can change on top of them is in `Look` (`ui/look.slint`);
`ThemeConfig` (`crates/files-ui/src/theme.rs`) sets both. Widgets use nothing
else: `tests/theme_tokens.rs` fails on a colour, font or radius written into a
widget.

| Role of `Theme` | Key in `[colors]` | Used for |
|---|---|---|
| `surface-container-low` | `surface-base` with blur, `surface-opaque` without | Sidebar, toolbar, status bar |
| `surface` | `surface-panel` | Page with the files |
| `surface-container-high` | `surface-elevated` | Menus, cards |
| `surface-container-highest` | `surface-interactive` | Fields, tiles, tracks of bars |
| `outline-variant` / `outline` | `border-subtle` / `border-strong` | Lines / the item with the keyboard |
| `on-surface` / `on-surface-variant` | `text-primary` / `text-secondary` | Text |
| `error` / `warning` | `accent-danger` / `accent-warning` | Icons of notices and conflicts |
| `secondary-container` | | The current place and selected files |
| `primary` | | Folders, progress, one filled button per card |

| Radius of `Look` | px | Used for |
|---|---|---|
| `radius-sm` | 14 | Crumbs, tooltips, the rename field |
| `radius-tile` | 16 | Tiles behind file icons |
| `radius-md` | 18 | Files, devices and menu rows: capsules in the list |
| `radius-lg` | 20 | Page, menus, cards |

`accent = "auto"` follows `theme.toml`, which `koon-wall` writes, while the
window is open. Any other accent, from `files.toml` or `shell.toml`, is the seed
of a palette of its own. Light or dark is always that of `theme.toml`. Colours
in `[colors]` replace those of the dark palette only.

## Measures

| | px |
|---|---|
| Window | 1080 × 700, at least 760 × 460 |
| Toolbar | 52 = 8 + 36 + 8 |
| Controls, list rows, menu rows, places, devices | 36 |
| List header / status bar | 32 / 28 |
| Sidebar | 208 wide; the devices' heading 24 high, 16 above it |
| Bar under a device | 3 high, 2 below its name |
| Path crumb | 28 high, clickable over 36 |
| Grid cell | 116 high, at least 116 wide; tile 56, icon 28 |
| Menu inset | 4 |
| Card | 384 wide, 12 from the page's edge |
| Text | 12 / 14 / 16 |

Motion: 120 ms for hover and menus, colour and opacity only. Nothing
animates while idle, and nothing polls. The moving bar of a device exists only
while it is being mounted or unmounted.

## Differences from koon-shell

- **Solid unless blurred.** koon-shell's `wayfire.ini` blurs only the panel,
  dock and launcher, and glass without blur shows the text of the window
  behind. So glass needs `blur = true` in `files.toml`, next to the Wayfire rule
  in `README.md`. Menus and cards are always opaque, as they lie on text. The
  contrast tests cover glass with a white window behind the dark look and a
  black one behind the light look.
- **Blur is only a rule of the compositor.** The window does not detect or
  request it. `XDG_CURRENT_DESKTOP` says nothing about the rule, and Wayfire has
  no blur protocol. The one winit speaks, `org_kde_kwin_blur`, is KDE's own and
  gone from KWin 6.7. Its successor `ext-background-effect-v1` also tells whether
  there is blur; it is worth using once winit and Wayfire support it. The price:
  the user sets two things, and glass stays glass if the blur stops later.
- **Server-side decorations**, as set in `wayfire.ini`. The window draws no
  title bar, rounded corners or shadow of its own.
- **No tabular figures.** Slint cannot switch on `tnum`. The percentage has a
  fixed width and is right aligned, as are the sizes, so that nothing moves.
