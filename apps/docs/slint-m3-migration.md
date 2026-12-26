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
| `koon-apps` | `koon-perf`, `koon-audio`, `koon-capture`, `koon-clip`, `koon-wall` | iced (`koon-ui`) | blue as the default accent |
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
Dropping the lock does not unlock.

`tests/nested` checks all of this against a real compositor: it starts a
headless Wayfire, clicks and types with virtual devices, and kills a program that
holds the lock.

```bash
KOON_NESTED_TEST=1 cargo test -p koon-wayland --test nested
```

Not supported: input methods (`text-input-v3`; compose sequences and dead keys
work), and dragging things in or out.
