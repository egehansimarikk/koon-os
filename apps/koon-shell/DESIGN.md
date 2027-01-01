# Kōon Shell Design System (`DESIGN.md`)

Single source of truth for Kōon Shell visual language, layout tokens, motion, and compositor performance budgets across `koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-lock`, `koon-greeter`, `koon-polkit-agent`, and `koon-settings`. The palette and the controls are shared with all Kōon apps: `../koon-theme` and `../docs/slint-m3-migration.md`.

## 1. Visual Direction
- **Aesthetic:** end-4's illogical-impulse: Material You 3 surfaces in the colours of the wallpaper, opaque unless `appearance.transparency.enable` is on, or its Waffle family. The apps' controls are `koon-theme`'s. Dark by default; `mode` in `theme.toml` makes it light.
- **Hierarchy by elevation, not heavy borders:** Separate panels, popovers, and cards using subtle surface luminance shifts and a 1px rim (`Look.rim`), never thick opaque frames or harsh drop shadows.
- **Calm density:** High legibility at 1080p 100% scaling without oversized mobile-style padding.

## 2. Color Tokens
All colors MUST come from semantic tokens: `Theme` (`@koon-theme`) and, for the shell's surfaces, `Look` (`@koon-shell/shell.slint`). No hex values inside components.

| Token | Usage |
| :--- | :--- |
| `Look.glass-surface` | Panel, dock, launcher and login card: `surface`, opaque or as transparent as `appearance.transparency` says, over the compositor's blur |
| `Look.raised-surface` | Popovers, menus, toasts, dialogs: `surface-container` at 0.94, no blur |
| `Look.rim` | 1px outline of both: `on-surface` at 13% |
| `Look.scrim` | Over everything that a modal dialog keeps from being used |
| `Theme.surface-container-high`, `-highest` | Cards and fields inside a surface |
| `Theme.on-surface` | Primary labels, clock, headings |
| `Theme.on-surface-variant` | Secondary metadata, inactive icons, hints |
| `Theme.outline`, `outline-variant` | Edges of controls, dividers on opaque surfaces (on glass: `on-surface` at 24%) |
| `Theme.primary` / `on-primary` | The one main action, sliders, focus, the logo |
| `Theme.secondary-container` / `on-secondary-container` | What is selected or on: the current page, tile, row or workspace |
| `Theme.error`, `error-container`, `on-error-container` | Destructive actions, critical battery, authentication errors |
| `Theme.success`, `Theme.warning` | Connected or charging; warnings and thermal or power alerts |

**Where the palette comes from** (`koon_core::look`): `[appearance].accent` of `shell.toml` if it names a colour, else the wallpaper's seed in `~/.config/koon/theme.toml`, else warm charcoal with muted sand. The login screen has no user and takes the seed from its own wallpaper. All text in a role on its own surface has at least 4.5:1 contrast; a test in `koon-theme` checks it.

*Rule:* the palette changes while a program runs. Never assume a hue, never cache a colour in Rust.

### Surfaces
- **Glass** has one flat colour and the rim, no gradient and **no shadow**: a shadow shows through a translucent card.
- Without blur, in light mode and in performance mode every surface is opaque.
- **One accent moment per surface:** in the search that is the selected row. Tabs, tiles and keycaps stay neutral.

## 3. Typography
- **UI Font:** `Inter` (fallback: `Cantarell`, `Noto Sans`, sans-serif)
- **Mono Font:** `JetBrains Mono` (fallback: monospace) — numeric metrics, PIDs, clock if monospace option enabled
- **Scale** (`Theme.text-*`):
  - `text-caption`: `12px` (panel items, captions, secondary lines)
  - `text-body`: `14px` (body, settings rows, notifications)
  - `text-heading`: `16px` / weight `600` (section titles, dialog headers, the search of the overview)
  - `text-title`: `24px` / weight `600` (page titles, the name on the login card)
  - The clock of the lock and login screen: `64px` / weight `600`
- **Numbers** that change in place (clocks, percentages, timers) never move their neighbours: Slint has no setting for `tnum`, so use `Digits` for the large clock, `Theme.mono`, or a fixed width.

## 4. Spacing & Layout Grid (4px Base)
- **Scale:** `4px` (`space-1`), `8px` (`space-2`), `12px` (`space-3`), `16px` (`space-4`), `20px` (`space-5`), `24px` (`space-6`).
- **Outer Screen Margins:**
  - Bar: docked and hugging the corners, floating with a gap, or square (`bar.cornerStyle`), at any edge.
- **Component Heights & Exclusive Zones:**
  - Bar: `40px` deep, `46px` wide when vertical; the taskbar of Waffle `48px`. `exclusive-zone` = depth plus the gap of a floating bar, 0 while it hides.
  - Dock: `dock.height` (`60px`) plus its gaps; an exclusive zone only while it is pinned.
  - Search of the overview: one line of `600px` × `52px` above the workspaces, without tabs, labels or hints. Only what was typed opens the list below it, as high as its rows need, at most `480px` in all. Rows `48px` with `36px` icon tiles (`28px` icons), section headings `24px`. The list sits `8px` inside the card.
  - `koon-notify`: pop-ups in groups, `12px` from the edges and the bar.
  - Sidebars `460px`; their cards `radius-window`, `8px` from the edges. Measures of the Waffle family are in `ui/waffle.slint`.
  - `koon-polkit-agent`: dialog width `420px`, modal centered.
- **Touch/Click Targets:** Minimum interactive area `28px × 28px` in the panel and `36px × 36px` in settings/dialogs.

## 5. Corner Radius (Concentric Rule)
Inner radius = `outer_radius - padding` (minimum `4px`).

- `Theme.radius-small`: `8px` — tiles behind app icons, tooltips
- `Theme.radius-item`: `16px` — list rows, tiles
- `Theme.radius-card`: `20px` — `koon-dock`, menus, toasts, cards
- `Theme.radius-window`: `28px` — launcher, sidebars, dialogs, login card
- Capsules (`border-radius: self.height / 2`) — buttons, tabs, fields, switches, sliders, badges, the active workspace

## 6. Blur & Transparency (Performance-First)
Blur on high-DPI or NVIDIA setups is a frequent source of frame drops. Keep it disciplined:

- **Default:** blur only on **large shell surfaces**; the layer rules are in `assets/hyprland/hyprland.conf`.
- **Budget:**
  - blur passes: up to `3` (`[effects] blur_passes`), never more
  - **Disable blur** on small transient tooltips and high-frequency scrolling lists.
- **Low-Power / Safe Fallback:** If blur is disabled in settings or running under software rendering, surfaces are opaque (`koon_core::look`).
- **No stacked blur:** Never render a blurred popover inside an already blurred full-screen surface.

## 7. Motion & Animation Rules
Short, snappy, and interruptible. Animations must never block input.

- **Easing** (`Curve`):
  - Surfaces that come: `settle`, `cubic-bezier(0.25, 0.46, 0.25, 1)`; when they go: `leave`, `cubic-bezier(0.4, 0, 1, 1)`. `hyprland.conf` has both too
  - Things that move inside a surface: `decelerate`, `cubic-bezier(0.2, 0, 0, 1)`
  - The sliding pill and the switch: `springy`, which overshoots a little
- **Durations** (`Theme.*`, shorter with `motion = "fast"`, near zero with `"reduced"` and in light mode):
  - `fast` `120ms`: hover, press, focus, menus and cards that close
  - `medium` `200ms`: menus and cards that open, notifications, login card, panels that close
  - `spring` `280ms`: panels that open (sidebars, action and notification center, start menu), the pill that slides to the current item
  - Windows and workspaces: Hyprland's curves in `hyprland.conf`
- **One of both moves a surface, never both:** what slides out of an edge or a button does it by itself (`Slide`, `no_anim` in `hyprland.conf`). What fills the screen or comes as a whole (overview, task view, session screen, widget overlay, cheat sheet, media controls, on-screen keyboard, wallpaper selector, prompt) is moved by Hyprland on the GPU, `240ms` in and `180ms` out, also after the shell has let go of it. What darkens the screen only fades. `[effects] pace` follows `motion`.
- **Forbidden:** Animations longer than `300ms` for everyday UI (Hyprland's window animations are the exception), continuous idle pulsing/breathing animations, and animating `blur_radius` or layout geometry every frame. Animate opacity, colour and position; Slint's software renderer cannot scale or rotate.

## 8. Performance Rules for Shell Components
- **Zero idle polling:** No tight loops refreshing system stats faster than `1s` (network/CPU) or `15s` (battery/disk). Pause timers when the widget is hidden or screen is locked.
- **Dirty-only redraws:** Shell bars and docks must only redraw when state actually changes (clock minute/second tick, window focus event, audio volume event).
- **Process budget:** Keep each resident layer-shell daemon lean; do not spin up a webview/Electron process for any shell component.

## 9. Guardrails for AI Coding Agents
1. **Before editing UI:** Read this file first and reuse existing semantic tokens.
2. **One component per task:** Do not refactor `koon-panel`, `koon-dock`, and `hyprland.conf` in the same PR unless explicitly requested.
3. **Always verify visually:** After modifying layout, padding, or `exclusive-zone`, state exact pixel values changed and ask for a screenshot check against a maximized browser window.
4. **No silent fallbacks:** If an effect or font is missing, fail visibly in logs with a readable message instead of degrading into unstyled boxes.
