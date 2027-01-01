# koon-shell — notes for Claude Code sessions

Part of the Cargo workspace in `apps/` of
https://github.com/egehansimarikk/koon-os ([its guide](../AGENTS.md)), formerly
https://github.com/egehansimarikk/koon-shell · License: GNU GPL v3.0
(`GPL-3.0-or-later`) · Shared dependencies are in `../Cargo.toml`; each crate
has its own `version` (keep the ten equal).

Pure-Rust Wayland desktop shell for Kōon OS, currently **v0.1.13**. **Hyprland**
is the compositor (`assets/hyprland/hyprland.conf`, Lua). Our components are `wlr-layer-shell`
clients built with **Slint 1.19** on our own `koon-wayland`, except `koon-lock`
(`ext-session-lock-v1`, also through `koon-wayland`) and `koon-settings`
(a regular xdg window on Slint's winit backend, app id `koon-settings`). No
external desktop helpers: `koon-notify` replaces mako, `koon-lock` swaylock,
`koon-greeter` (greetd) SDDM/GDM, `koon-polkit-agent` polkit-kde. Palette and
controls come from `../koon-theme`, the update loop from
`../koon-apps/crates/koon-m3`; `../docs/slint-m3-migration.md` explains both.

## Layout

```
crates/koon-wayland   lib: Slint on layer-shell and session-lock surfaces
                      (`Shell`, `LayerWindow`, `LockSurface`, `set_scrolling`);
                      tests/nested runs it in a headless Wayfire
crates/koon-core      lib: `impulse` (the options, see below), `look` (palette,
                      opacity, pace), `ui` (event loop, overlays, popovers),
                      `ui/*.slint` (parts the programs share: shell, ii, session,
                      clock, notes), `theme_sync` (palette for GTK, Qt, kitty,
                      fuzzel, editors), `finder` (the search of
                      overview and start menu), `shelf` + `previews` (programs
                      and window pictures of dock and taskbar), `clock_face` +
                      `shapes` + `outline` (the clock, as paths), `services`,
                      `ai`, `boards`, `weather` (what asks other servers),
                      `pictures`, `session_screen`, `media`, `art`, icons,
                      .desktop/session parsing, launcher history, calc,
                      `launch`, config (+ `save_patch`, toml_edit), IPC, D-Bus
                      (`dbus::*`), audio, brightness, PAM (dlopen), users,
                      keyboard, toplevels, `state` (DND), `display` (wlr-randr),
                      `sysinfo`, `setup` (session env file, wallpaper, [input]),
                      `hyprland` (settings.ini editor, sockets, screens, window
                      capture), `keybinds`, `autostart`, `night_light`, `perf`
crates/koon-panel     bin (daemon): `bar` or `taskbar`, `tray`, `desktop`
                      (wallpaper widgets) + `corners`, `overlay`, `osk`, `osd`,
                      `tools` (region tools, wallpaper, dark mode), `upkeep`
                      (updates, programs in conflict), `views/` (one module for
                      each panel); `--ctl <cmd>` IPC client
crates/koon-dock      bin (daemon): dock of the Illogical Impulse family, one on
                      each screen, with window previews
crates/koon-launcher  bin: tells the panel to open the search (`views/search.rs` of the
                      overview, or the start menu); no window of its own
crates/koon-notify    bin (daemon): org.freedesktop.Notifications server, pop-ups,
                      and the history for the panel (`org.koon.Notify`)
crates/koon-lock      bin: ext-session-lock-v1 lock screen, PAM auth (`lock` =
                      what is shown, `screens` = the lock and its surfaces)
crates/koon-greeter   bin: greetd greeter (full-screen Overlay layer surface)
crates/koon-polkit-agent  bin (daemon, Background start): polkit authentication
                      agent (`agent` D-Bus, `helper` = polkit-agent-helper-1
                      conversation, `request` model); modal Overlay dialog.
                      `--demo` (password `koon`), `--process PID`
crates/koon-settings  bin: Kōon Settings (sidebar, pages, TR/EN
                      `strings::Text`, names of the options in
                      `pages/labels.rs`; `--page <id>`; sound/power/night/
                      startup state in `system.rs`, the clock in `datetime.rs`;
                      single instance via IPC socket `settings`)
assets/session/       start-koon-desktop (session script), koon-shell.desktop
assets/applications/  koon-settings.desktop
assets/hyprland/     hyprland.conf, settings.ini, invert.frag, autostart,
                      environment (KEY=value, loaded by the session script)
assets/config/        shell.toml (documented default user config)
assets/greeter/       greetd.toml example, hyprland-greeter.conf (no shortcuts)
assets/pam/           koon-lock PAM service (installed to /etc/pam.d)
scripts/install.sh    the only place that defines the install layout (CI uses it)
```

## Commands

```sh
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings   # CI enforces this
cargo fmt --all                                         # CI checks formatting
cargo test --workspace                                  # KOON_SHOTS=<folder> also saves pictures of the windows
KOON_NESTED_TEST=1 cargo test -p koon-wayland --test nested   # needs wayfire
../build.sh koon-shell                                  # release build + staged install layout
./assets/session/start-koon-desktop                     # nested Hyprland test session
RUST_LOG=debug ../target/debug/koon-panel               # one component, in any wlroots session
../target/debug/koon-greeter                            # demo mode without greetd (Esc quits)
../target/debug/koon-panel --ctl volume-up              # talk to the running panel
../target/debug/koon-settings --page dock               # settings (any compositor)
busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig   # live reload
```

The first five work on every app of the workspace; `-p koon-panel` picks one crate.

Build deps: `pkg-config` + libxkbcommon dev headers (SCTK's build script needs
them). Wayland, xkbcommon, fontconfig **and libpam** are `dlopen`ed at
runtime; binaries only link libc. Do **not** add the `pam`/`pam-sys` crates:
they need `libpam0g-dev`/`pam-devel` + libclang (bindgen) and pull in the
unmaintained `users` crate. `koon_core::pam` binds the few functions needed.

## Design System & Quality Gates

- **UI & Appearance (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-lock`, `koon-polkit-agent`, `koon-settings`, themes/styles):**
  - Read `DESIGN.md` before making changes and follow `skills/ui-design-gate/SKILL.md`.
  - Keep changes scoped to **one component per task** unless explicitly asked otherwise.
  - Use semantic tokens only: `Theme` of `koon-theme` and `Look` of `koon-core/ui/shell.slint` (no hex colours in components; the palette is dynamic: `shell.toml` → wallpaper → fallback).
  - Respect the 4px spacing grid, `<= 300ms` motion budget, blur limits (`kawase`, max 2–3 passes, no stacked blur), and explicit layer-shell `exclusive-zone` math (`visual_height + edge_margin`).
  - End UI tasks with exact pixel changes and ask for a screenshot check against a maximized browser window.

- **Session, Hyprland & Packaging (`settings.ini`, `autostart`, `environment`, `start-koon-desktop`, `koon-shell.desktop`, `koon-polkit-agent`, `koon-lock`, `etc/pam.d/koon-lock`, `greetd.toml`, `koon-portals.conf`):**
  - Run the checks in `skills/wayland-session-audit/SKILL.md` across the entire startup chain before finishing.
  - Never fix one startup file in isolation without verifying paths, `PATH`, `koon-polkit-agent` single-launch wiring, `xdg-user-dirs-update`, `XDG_CURRENT_DESKTOP=Koon`, and `etc/pam.d/koon-lock`.
  - Avoid recommending `~/.local` hybrid overrides for immutable `bootc` targets; the image gets everything `../build.sh` stages.
  - Include the real-hardware verification checklist (`command -v`, `echo "$XDG_CURRENT_DESKTOP"`, `pgrep -af "polkit|koon-"`, `pkexec true`, `loginctl lock-session`).
- **Performance, Animations & Compositor Effects (`koon-panel`, `koon-dock`, `koon-notify`, `koon-launcher`, `koon-lock`, `koon-wayland`, `koon-core::dbus`, `koon-core::perf`, `assets/hyprland/settings.ini`):**
  - Follow `skills/shell-perf-guard/SKILL.md`: draw no frames when idle, prefer D-Bus streams over polling (`>= 1s` CPU/network, `>= 15s` battery/disk), never block `update()`, never resize a surface per frame, and keep `kawase` blur at 2–3 passes max.
  - Run `cargo check --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`, then report timers added/removed, idle frame behavior, and the `pidstat` idle CPU check.
- **Image Builds, Version Pins & Channels (`recipes/`, `Containerfile*`, `build_files/`, `.github/workflows/build.yml`, `promote-stable.yml`, `build-iso.yml`):**
  - Follow `skills/bootc-testing-only/SKILL.md`: target **only** `:testing` (e.g., `ghcr.io/egehansimarikk/koon-os-shell:testing`) and leave other editions untouched unless the change is explicitly shared.
  - Never promote to `:stable`/`:latest` or modify/trigger `promote-stable.yml` or `build-iso.yml` without explicit approval.
  - Integrate prebuilt archives cleanly at image build time (never suggest `~/.local` hybrid overrides for immutable `bootc` systems) and run syntax/workflow checks before finishing.
  - End tasks with the diff summary, channel safety confirmation, and `sudo bootc switch ghcr.io/egehansimarikk/koon-os-shell:testing` / `sudo bootc status` commands.

## Rules

- **Colours and controls come from `koon-theme`** (`import { … } from
  "@koon-theme"`), the shell's surfaces from `Look` in
  `@koon-shell/shell.slint`. Never hard-code a colour or a radius. Names, sizes
  and roles are in `DESIGN.md`. `assets/hyprland/settings.ini` and
  `assets/kitty/kitty.conf` hold copies of the colours without a wallpaper: update
  them if that look changes. Check surfaces over a colourful *and* a near-white
  wallpaper, dark and light.
- **A program** is an `App` (one window) or a `Program` (no window, or several)
  of `koon_m3`: `update(message) -> Task` changes the state, `sync` copies it to
  the window. Streams, D-Bus calls and timers are `Task`s. `koon_core::ui` runs
  it: `run_overlay` for one overlay that comes and goes (greeter,
  prompt), `run` for the rest. `connect!` turns callbacks into messages;
  `ui_bindings!` and `session_bindings!` fill the shared
  globals, which the crate's root `.slint` file must export.
- `sync` runs after every message, and Slint redraws only what differs. Keep
  what is expensive to compare in the state: a `ModelRc` (`ui::refreshed`,
  `sync_model`) and pictures. Built-in icons come from `icons::glyph`, others
  from `pictures::Scalable::at` in the size on screen: the software renderer
  scales pictures badly and draws an SVG file anew every time.
- `build.rs` includes `../../../koon-theme/compile_ui.rs`, which knows `@koon-theme`
  and `@koon-shell`.
- **Options (`koon_core::impulse`).** Defaults are in `assets/config/impulse.json`,
  flat dotted keys; the user's differences in `~/.config/koon/impulse.json`. It is the
  only source for what it has: never add a second key to `shell.toml`. Old
  `shell.toml` keys are read by `Options::inherit`. A new option needs its default, its
  entry in `impulse-activation.json` (when it takes effect), a name in
  `koon-settings/src/pages/labels.rs` (a test compares them) and code that uses it. Save
  with `Options::save` in `spawn_blocking`, then `dbus::shell::emit_reload`.
- **Two families** (`panelFamily`): code that both have is shared (`shelf`, `previews`,
  `finder`, `controls`); `Options::waffle()` tells them apart. The parts of Waffle are in
  `ui/waffle.slint`, those of the other in `koon-core/ui/ii.slint`.
- Fonts: the default one is set by `ui::init_fonts` (`appearance.fonts.main`, else
  Inter or the system's), the monospace one is `Theme.mono`
  (`appearance.fonts.monospace`).
- **Live config:** every component starts with `Look::load()` and follows
  `look::stream()` (`shell.toml`, `theme.toml`, power profile). Long-running ones
  (panel, dock, notify) also follow `dbus::shell::reload_stream` and on
  `ReloadConfig` reload `Config` and their surfaces (the dock re-sends its
  exclusive zone, including 0). Writers (`koon-settings`) use
  `config::save_patch` (edits keys in place, rejects results that don't
  parse) in `spawn_blocking`, then `dbus::shell::emit_reload`. New config
  keys need `#[serde(default)]`-compatible defaults and an entry in
  `assets/config/shell.toml` (a test parses it).
- Shared logic (anything two components could use, or anything that touches
  the system) goes in `koon-core`; binaries stay thin UI shells. Exception:
  the greetd client stays in `koon-greeter` because `greetd_ipc` is
  GPL-3.0-only and must not leak into every binary.
- Never block `update()`: system queries are `async` (tokio) and go through
  `Task::perform`. Blocking work
  (greetd socket) runs in `tokio::task::spawn_blocking`. The only sync
  spawn is `launch::spawn_shell`, which returns immediately.
- Launch processes via `koon_core::launch` (detached, no zombies).
- Surfaces: `Shell::layer(LayerOptions, new)` makes a component with a surface that
  exists only while it is shown; `update` changes size, margins, input region
  and keyboard mode while it is. Popovers use exclusive zone 0 so the compositor
  keeps them clear of the panel/dock. In the panel the
  tray menu, cards and views share one click catcher, and only one of them is open.
- Popovers (sidebars, tray menu, cards) are a
  `ui::Popover` with a `Slide`: closing gives up the keyboard and the catcher at
  once, and the surface goes when the card has slid out. Opening it again
  meanwhile keeps the surface.
- Animations are Slint's `animate`, with `Theme.fast`, `medium` or `spring` and a
  `Curve`. They are paced by the compositor's frames and stop by themselves (0 %
  idle CPU). `Look.calm` skips what is only decoration. What must happen after a
  motion is a `Task::after` of the same length, not a frame counter.
  A new surface that moves something by itself starts that with `Entrance.play()`.
- Self-sizing surfaces use `Length::Content` and the component's preferred size.
  Never animate that size.
- Each expiring toast has one `Task::after`, no tick.
- What opens over the windows from the panel is a view (`koon-panel/src/views`): one module, one `.slint` file and one
  surface each, only one open at a time. `views::timers` counts by the clock; only a visible timer has a tick.
- `$XDG_RUNTIME_DIR/koon-keep-awake` keeps the screens on and unlocked (`services::keep_awake`); swayidle's
  commands look for it and the session removes it at login.
- The search selects the row under the pointer only after the pointer has
  moved, so rows that appear or scroll beneath a
  resting pointer don't steal the selection.
- A hidden bar or dock leaves a strip of a few pixels at the edge (its input region)
  that brings it back. The input region never covers more than what can be used.
- Window lists: a component that shows no titles uses
  `toplevel::states_stream_on` (on its own connection, so `set_rectangle` can name its surface), one that shows only the focused window
  `toplevel::active_stream`. Plain `toplevel::stream` reports every title
  change, and each report is a redraw.
- Status sources are streams that yield only when what is shown changes:
  `clock::stream(Precision::of(format))` (timerfd), `audio::stream`
  (`pactl subscribe`, polls only without it), `dbus::network::stream` and
  `dbus::battery::stream` (both on `dbus::watch`), `dbus::mpris::stream`
  (on `dbus::follow`). Don't add a timer for any of these. Volume parsing needs untranslated output: spawn through
  `audio::command`.
- Targets: 28 px in the bar, 36 px elsewhere.
- Password UX is shared by koon-lock, koon-greeter and koon-polkit-agent:
  `M3Input` with a secret, `AuthStatus` (fixed height: error, Caps Lock, info) and
  `Shake`. Lock and greeter also share everything around it: `SessionScreen`,
  `LoginCard`, `SessionPills`, `GlassButton` (`ui/session.slint`) and
  `session_screen::Screen`. Caps Lock is read
  with `keyboard::caps_lock` at start and on the key, never on a timer.
- koon-settings: a page is a `Form` (`form.rs`) of rows that `rows.slint` draws.
  Content that loads late must reserve its space, so nothing moves under the
  pointer.
- koon-lock: only `Screens::unlock` ends the lock, and only after a successful PAM
  check (`Lock::take_accepted`). Never unlock on errors, nor on the result of
  a check that was given up (`Lock::attempt`). `pam::check` runs PAM in a
  process of its own (`koon-lock --check SERVICE USER`, `pam::serve`) and kills
  it when the check is given up: a module can block for long, and a check that
  carries on counts as a failed login with `pam_faillock`. Escape gives a check up only after `SLOW`,
  else it would skip PAM's delay after wrong passwords.
- Whoever fails to lock says so with `session::alert_not_locked`; koon-lock
  does it for itself.
- D-Bus: zbus **5** (kept at one major version with the rest of the tree);
  use `dbus::system_bus` / `dbus::session_bus` and the uncached
  `dbus::proxy` / `property` / `set_property` helpers rather than new
  connections. A `MessageStream` that isn't polled while its consumer awaits a
  reply blocks the whole connection: go through `dbus::follow` or
  `dbus::drain`. Calls time out after 10 s; ones that may wait for polkit or a
  device use `dbus::patient_system_bus` (5 min).
- Volume uses `wpctl`/`pactl` because PipeWire has no standard D-Bus volume API.
- Power profiles: `dbus::power_profiles` merges power-profiles-daemon and
  TuneD. With TuneD running all three profiles are always offered (old
  laptops have no `platform_profile`); never D-Bus-activate PPD next to it.
- UI strings are English and Turkish: `Text(en, tr)` in koon-settings, `locale::text(en, tr)` or a `strings`
  module made with `koon_core::texts!` elsewhere. `language.ui` picks one.
  Tests call `locale::set_language("en")`.
- Rust edition 2024, MSRV 1.97 (the workspace's).
- **Docs are bilingual:** `README.md` (English) and `README.tr.md` (Turkish)
  must describe the same features; update both together, and keep the
  `[English](README.md) | [Türkçe](README.tr.md)` switcher at the top of each.

## Gotchas

- Every edit of `settings.ini` makes Hyprland re-apply its output config, which
  drops changes made only with `wlr-randr`. `display::apply` therefore also
  writes `mode` / `scale` to `[output:NAME]`. A separate swayidle instance
  in koon-dpms.service reads `[idle] dpms_timeout`.
- koon-apps (`../koon-apps`) is optional. `dbus::apps` keeps its own thin
  clients (no `koon-ipc` dependency); a service exists only while its app
  runs, `org.koon.Perf` has no setters, and koon-perf publishes a
  placeholder before its first query (GPU `Unknown`).
- `[appearance].accent = "auto"` takes the seed of `theme.toml` (`koon-wall` and Kōon
  Settings write it, inotify reports it); names and `#rrggbb` replace the seed.
  The greeter takes it from its wallpaper.
- Hyprland runs no XDG autostart; `assets/hyprland/autostart` starts what
  koon-apps would register there.
- Edit `settings.ini` via `koon_core::hyprland`. It locks writers and calls `hyprctl reload` after changes.
  Run `Hyprland --verify-config` on both Lua configs with KOON_HYPRLAND_CONFIG_DIR set.
- Light mode (`perf::stream`) is part of `look::stream`. The panel and koon-settings call
  `perf::sync_compositor` (`hyprland::set_effects`), which saves the user's
  blur/animate values in the state dir and restores them;
  `[appearance].blur = false` switches only the blur off. It also paints the
  window borders in the palette (`hyprland::set_title_bars`), unless one of their three
  colours is neither shipped nor written by Kōon: after a change of the shipped ones,
  add the old ones to `SHIPPED_TITLE_BARS`.
- A surface has one motion: its own `Slide` (then its namespace is under `no_anim` in
  `hyprland.conf`) or Hyprland's. Those that Hyprland moves are hidden in the same update,
  so focus is released at once; what reads the screen waits for `tools::CLEARED`. A `Slide`
  that is `far` needs `Popover::close_far`.
- Slint knows neither layer-shell nor session-lock; that is what `koon-wayland` is
  for. It has no input methods (compose and dead keys work) and no drag and drop.
  Its renderer cannot scale, rotate or clip to rounded corners, and a shadow
  shows through a translucent card.
- Slint keeps a component that is shown: dropping a `LayerWindow` or
  `LockSurface` hides it. A compositor allows one lock surface for each screen,
  also for one that was off and came back.
- `ipc` sockets are `$XDG_RUNTIME_DIR/koon-<name>-<WAYLAND_DISPLAY>.sock`, so
  nested test sessions don't collide with the real one.
- The panel/dock/notify are started by `start-koon-desktop --components`
  from the hyprland.start callback. Keep user apps after portal and tray startup.
- The panel owns `org.kde.StatusNotifierWatcher` (`dbus::tray::stream`). If
  another process holds the name it runs as a host of that watcher and
  takes over when it leaves. Smoke-test SNI changes on a private bus:
  `dbus-run-session -- <binary>` with a fake item registering itself.
- Keep `hyprland-greeter.conf` free of key bindings, XWayland and external scripts other than the supervised greeter.
- `start-koon-desktop` exports `KOON_HYPRLAND_CONFIG_DIR` (the config in
  use), `KOON_HYPRLAND_PID` (it execs into Hyprland; Log Out and the greeter
  SIGTERM it) and `KOON_SESSION_SCRIPT`; `koon_core::setup` writes
  `LANG`/`XKB_DEFAULT_LAYOUT` to the `environment` file there and the layout
  to `[input]`, so a source-checkout session edits its throwaway copy.
- Workspaces, window places and special workspaces come from Hyprland's sockets
  (`hyprland::ipc`). Hyprland draws borders and shadows. The session runs `koon-welcome --autostart`.
- BlueZ discovery is per D-Bus client and the panel's system-bus
  connection lives forever, so every `bluetooth::start_discovery` needs a
  matching `stop_discovery` (the Bluetooth dialog stops it after `SCAN_WINDOW`,
  on Back and on close). Pairing has no agent yet: Just Works devices only.
- `koon-notify` always owns `org.koon.Notify` (`/org/koon/Notify`, iface
  `org.koon.Notify`: Get/Set/ToggleDoNotDisturb, `DoNotDisturbChanged`,
  `Count` and `Revision` with PropertiesChanged, ClearAll; the
  history for the panel's sidebar: List, Picture, Dismiss, Act) and requests
  `org.freedesktop.Notifications` with ReplaceExisting **queued**: next to
  another daemon (plasmashell in a nested KDE test) it keeps running and
  takes over when that one leaves. It exits (status 0, not restarted) only
  if a second koon-notify already owns `org.koon.Notify`. The legacy
  `org.koon.NotificationCenter` iface stays at the freedesktop path. Clients
  (`dbus::notify_center`) never talk to the freedesktop name, so they can't
  D-Bus-activate another daemon; the panel follows it with
  `notify_center::stream` (NameOwnerChanged + signals), not polling. DND
  persists in `state::dnd_path()`; `[notify].do_not_disturb` is only the
  first-start default.
- The session script supervises `koon-polkit-agent` and swayidle. Exit 0 ends
  the supervision, anything else is restarted with a growing pause and never
  given up. The agent exits non-zero when it can't serve.
  polkitd allows one agent per session: a second one logs a warning and exits
  0. It never checks a password itself: that is `polkit-agent-helper-1`
  (systemd socket, else setuid). Events carry the conversation number, so a
  late `SUCCESS` of an old one can't authorise anything. Test the UI with
  `--demo`, the D-Bus side with a mock authority on a private bus
  (`DBUS_SYSTEM_BUS_ADDRESS`).
- Album art (`art`, `pictures::Cover`): a cover is scaled once, to the pixels
  of the output, and never enlarged.
- Avatars go through `pictures::avatar` (decoded by content): AccountsService icons
  have no extension.
- `autostart` and the PipeWire quantum file: `koon_core::autostart` rewrites
  only its marked section at the end of the script; `audio::set_quantum`
  owns `pipewire.conf.d/99-koon-quantum.conf` and removes it on Automatic.
- Keep blur to one pass and respect the performance profile.
- The session script runs under the user's locale: use `[[:alpha:]]`, not
  `[A-Z]` (in `tr_TR` that range misses `I`, and `set -e` ends the session).
- Media keys call `koon-panel --ctl …` (IPC socket `panel`); without a
  running panel the command is executed directly (no OSD).
- When the output of a layer surface goes away, the compositor closes it
  (`LayerWindow::on_closed`). The panel and dock then end with `outputs::surface_lost()` (waits for an
  output, exits non-zero), so the supervisor starts them again. Try it in a
  nested Hyprland session by disconnecting an output.
- `koon-lock` runs the lock screen as a child (`koon-lock --locker`,
  `supervise.rs`) that reports requested/refused/locked/unlocked on its
  stdout (`screens.rs`) and is replaced if it dies once it
  has requested the lock: Hyprland may have locked before it heard. Test
  crashes with SIGABRT/SIGKILL: Rust's handler swallows a first `kill -SEGV`.
- `crates/koon-core/tests/session_scripts.rs` runs the shipped session files
  with stand-in programs; extend it when you change one.
- greetd keeps a failed login session until `CancelSession`, whatever the
  `greetd_ipc` docs say.
- `koon-lock` is single-instance via the IPC socket `lock`; it stays in the
  foreground until unlocked, so swayidle backgrounds it (`'koon-lock &'`).
  Test it in a nested Hyprland: it really locks your session.
- The PAM file is installed to `--sysconfdir` (default `/etc`), independent
  of `--prefix`, so the staged tree has `usr/` **and** `etc/`.
- From a source checkout the session script uses `../target/{release,debug}`
  binaries and a throwaway config in `$XDG_RUNTIME_DIR/koon-dev/hyprland`.

## Releasing

The Kōon OS image is the release: `../build.sh` builds the eight binaries and
stages them with `scripts/install.sh --prefix /usr`, and
`files/scripts/koon-shell.sh` (in the repository's root) installs and checks
them in the Shell Edition. For a new version, set `version` in all ten
`Cargo.toml` files and run `cargo check` for `../Cargo.lock`. If you add a
binary, update `binaries=(…)` in `install.sh`, `../build.sh`, `executables` in
`koon-shell.sh`, and the logging filter in `koon_core::init_logging`.

The workflows in `.github/workflows` belong to the former repository, whose
releases carry `koon-shell-linux-x86_64.tar.gz` for other images. They do not
run here.
