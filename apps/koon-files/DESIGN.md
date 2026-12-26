# Kōon Files design

The design system is koon-shell's `DESIGN.md`. This file only records what a
file manager adds to it or does differently.

## Tokens

`ThemeConfig` (`crates/files-ui/src/theme.rs`) is the only place with colours,
radii and the font. `ThemeConfig::apply` sets them on the `Theme` global, and
widgets use nothing else; `tests/theme_tokens.rs` fails on a colour, font or
radius written into a widget.

| Token | Default | Used for |
|---|---|---|
| `surface-base` | `#121216`, 5 % accent, alpha = `glass_opacity` (0.78) | Glass, with `blur = true`: sidebar, toolbar, status bar |
| `surface-opaque` | `#141418` | The same without blur (the default) |
| `surface-panel` | `#121216` at 55 % on the glass | Page with the files |
| `surface-elevated` | `#1c1d24` at 98 % | Menus, cards, tooltips |
| `surface-interactive` / `-hover` / `-pressed` | white at 6 / 11 / 16 % | Controls |
| `border-subtle` / `-glass` / `-strong` | white at 9 / 13 / 18 % | Lines; focus |
| `text-primary` / `-secondary` / `-glass` | `#f4f5f8` / `#b0b6c6` / 82 % primary | Text |
| `text-muted` | `#747b8e` | Disabled items only |
| radii | 6 / 8 / 10 / 14 px | Crumbs / tiles / controls / page, menus, cards |

The accent is resolved in this order: wallpaper palette (`theme.json`), then
`files.toml` or `shell.toml`, then `#8ab4f8`. It marks the current place,
folders, the selection, progress and one primary button per card. The bar under
a device has it only while the device is the current place or busy, so that the
sidebar keeps one accent.

## Measures

| | px |
|---|---|
| Window | 1080 × 700, at least 760 × 460 |
| Toolbar | 52 = 8 + 36 + 8 |
| Controls, list rows, menu rows, places, devices | 36 |
| List header / status bar | 32 / 28 |
| Sidebar | 192 wide; the devices' heading 24 high, 16 above it |
| Bar under a device | 3 high, 4 below its name |
| Path crumb | 28 high, clickable over 36 |
| Grid cell | 116 high, at least 116 wide; tile 56, icon 28 |
| Menu inset | 4 (row radius 10 = card radius 14 − 4) |
| Card | 360 wide, 12 from the page's edge |
| Text | 11 / 12 / 13 / 15 |

Motion: 120 ms for hover, 160 ms for menus, colour and opacity only. Nothing
animates while idle, and nothing polls. The moving bar of a device exists only
while it is being mounted or unmounted.

## Differences from koon-shell

- **`surface-elevated` is 98 % opaque.** In the shell these surfaces sit on a
  wallpaper; here they sit on text, which shows through at 94 %.
- **Solid unless blurred.** koon-shell's `wayfire.ini` blurs only the panel,
  dock and launcher, and glass without blur shows the text of the window
  behind. So glass needs `blur = true` in `files.toml`, next to the Wayfire rule
  in `README.md`. `surface-opaque` has no alpha, unlike the shell's 94 %, for the
  same reason as `surface-elevated`. The contrast tests cover both, with a white
  window behind.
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
