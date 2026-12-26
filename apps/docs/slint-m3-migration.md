# One frontend: Slint and Material You 3

How the Kōon apps draw their windows, where they started, and why it is built
this way. All of them use [Slint](https://slint.dev), one palette made from the
wallpaper, and one set of pill-shaped controls.

## 1. Where it started

What each program used before the migration. "Blue" means that Kōon Sky
(`#38bdf8`, or a relative of it) was written into the code or its settings.

| Folder | Program | Toolkit | Colours |
|---|---|---|---|
| `koon-apps` | `koon-hub`, `koon-welcome` | Slint (`koon-m3`) | blue as the default accent |
| `koon-apps` | `koon-perf`, `koon-audio` (since replaced by Kōon DSP), `koon-capture`, `koon-clip`, `koon-wall` | iced (`koon-ui`) | blue as the default accent |
| `koon-store` | `koon-store` | Slint (`koon-m3`) | one more blue of its own |
| `koon-disk` | `koon-disk` | Slint | every colour written into the `.slint` files |
| `koon-dsp` | `koondsp-ui` | Slint | Material 3 from a source colour, not from the wallpaper |
| `koon-files` | `koon-files` | Slint | theme file with blue defaults |
| `koon-shell` | `koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-greeter`, `koon-polkit-agent` | iced, `iced_layershell` | blue as the default accent |
| `koon-shell` | `koon-lock` | iced, `iced_sessionlock` with a changed `sessionlockev` | blue as the default accent |
| `koon-shell` | `koon-settings` | iced window | blue as the default accent |

## 2. Slint on shell surfaces

Slint opens ordinary windows (`xdg-shell`) only: neither its winit backend nor
the winit version it uses knows `wlr-layer-shell` or `ext-session-lock-v1`. It
does have an interface for platforms of one's own, `slint::platform`, and
`koon-shell/crates/koon-wayland` implements it on the Smithay client toolkit.
No program uses iced any more.

| Need | How `koon-wayland` does it |
|---|---|
| Panel, dock, launcher, notifications, prompts, login | `Shell::layer`: layer, anchors, margins, exclusive zone, keyboard mode, namespace, screen; all but the last two change while shown |
| Lock screen | `Shell::lock`, `Shell::lock_surface` for each screen |
| Programs that wait in the background | a component without a surface; `show` and `hide` make and remove it |
| Surfaces as large as their content | `Length::Content` follows the component's preferred size |
| Clicks that pass through | `InputRegion::Only` |
| Fractional scales | `wp_fractional_scale_v1` with `wp_viewporter`, else whole scales |
| Drawing | Slint's software renderer into shared memory; only changed areas are drawn and sent |
| Animations | paced by the compositor's frame callbacks; nothing wakes the program when nothing moves |

**Software rendering** is a choice, not a fallback. A panel changes a few
hundred pixels a second, and an OpenGL context in each program
that is always running costs far more memory than that is worth. It also works without a GPU.
The renderer cannot scale or rotate items, so motion is opacity, colour, size
and position.

**The lock.** `ext-session-lock-v1` keeps the session locked when the program
that locked it dies, and refuses a second one. `koon-wayland` reports both
answers of the compositor (`LockUpdate::Locked` and `Finished`) and unlocks only
through `SessionLock::unlock`, which waits until the compositor has done it.
Dropping the lock does not unlock. A compositor allows one lock surface for each
screen, so `koon-lock` drops the surface of a screen that is gone before it makes
another when the screen is back.

`tests/nested` checks all of this against a real compositor: it starts a
headless Wayfire, clicks and types with virtual devices, and kills a program that
holds the lock.

```bash
KOON_NESTED_TEST=1 cargo test -p koon-wayland --test nested
```

Not supported: input methods (`text-input-v3`; compose sequences and dead keys
work), and dragging things in or out.

## 3. One palette

`koon-theme` makes every colour from one seed, with Google's HCT algorithm
(`material-colors`).

```
wallpaper ─ koon-wall ─ ~/.config/koon/theme.toml ─ koon-theme in every open app
                        seed = "#7c5cff"            Palette → Slint's `Theme` global
```

- **Seed:** the colour of the picture that is both common and colourful enough
  for a user interface (Material's scoring). A grey picture has none.
- **Roles:** Material's names, for a dark and a light theme. `success` and
  `warning` are added in the same pattern. A test checks that all text has at
  least 4.5:1 contrast, for several seeds in every style.
- **Data:** `Theme.series(0..5)` are six fixed colours for things that are
  kinds, not states, such as the file systems of a disk. They do not follow the
  wallpaper, and any two can be told apart, with colour blindness too.
- **Without a wallpaper:** warm charcoal and muted sand. Sky blue, the accent
  of older versions, counts as "no choice" where it is still in `theme.json`.
- **Live:** each app watches the folder with inotify and changes its colours
  while it is open. Nothing polls, and no D-Bus is needed.
- **New accounts:** the first `koon-wall --restore`, at login, takes the seed
  from the wallpaper that the session shows (`$KOON_WALLPAPER`).
- **`theme.json` and the D-Bus signal** `org.koon.Wall.ThemeUpdated` stay for
  programs from other repositories, such as Kōon Notes. The apps here read
  `theme.json` only where there is no `theme.toml` yet.

| `theme.toml` | Meaning |
|---|---|
| `seed` | `#rrggbb`; without it, the look without a wallpaper |
| `style` | `tonal` (used if left out), `neutral`, `vibrant`, `expressive` |
| `wallpaper` | the picture that the seed was taken from |
| `mode` | `system` (used if left out), `light`, `dark` |

`accent` in `files.toml` and `shell.toml` (`koon_theme::Accent`) replaces the
seed of the wallpaper for the programs that read these files: a name (`sky`,
`rose`, …) or a colour. The palette made from it has every role, as always.

Light or dark is a choice for all apps at once: the button in one of them
changes `mode`, and the others follow. Older versions kept it in
`appearance.json`, which counts until `theme.toml` has a `mode`.

## 4. One set of controls

`koon-theme/ui` follows the settings pages of the Prism browser: what can be
pressed is a capsule (`border-radius: self.height / 2`), and the current one of
several lies on a soft `secondary-container` pill that slides to it.

| Component | For |
|---|---|
| `KoonWindow` | the window itself |
| `PillRail`, `PillTabs`, `PillTab` | navigation down a side, a few views of one page, one tab alone |
| `PillButton`, `PillIconButton` | actions: filled, tonal, outlined, plain, danger |
| `M3Toggle`, `M3Slider`, `M3Select`, `M3Input`, `M3TextArea` | settings and text |
| `SettingRow`, `ToggleRow` | a setting with its name, and the control at the right |
| `M3Card`, `M3StatusBadge`, `M3Progress`, `M3History` | content |
| `PillScroll`, `PillScrollBar` | scrolling, with a thin capsule as the bar |

Every window but Kōon Clipboard's popup is a `KoonWindow`. On the Kōon Desktop
(`XDG_CURRENT_DESKTOP`, read by `apply_theme`) it asks the compositor for no
title bar, which would repeat the header of the page, and draws a 36 px strip
with the buttons, rounded corners and edges to resize it by. Other desktops keep
their own title bars, and other programs keep Wayfire's. Give heights `+
root.frame-height`, and a side bar the width `root.side-width` and the
`border-bottom-left-radius` `root.corner`.

Text is set in the system's font, or in Inter where it is installed; numbers
that change, paths and logs use JetBrains Mono or the system's monospace font
(`koon_theme::fonts`).

Hover and press put a layer of the text's colour over a control (8 % and 14 %);
the keyboard's focus is a ring around it. Motion takes 120 to 280 ms and stops:
nothing moves while the user does nothing.

```bash
cargo run -p koon-theme --example gallery   # all of them; follows theme.toml
```
