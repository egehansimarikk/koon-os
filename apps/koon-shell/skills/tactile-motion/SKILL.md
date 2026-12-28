---
name: tactile-motion
description: Makes native desktop application UI animations feel physically responsive, crisp, and tactile (primarily Rust/Slint apps and desktop shells). Use when tuning transitions, press feedback, state changes, panels, dialogs, lists, or navigation indicators. Always defer to shell-perf-guard on redraw/performance limits and slint-ui-design on component structure and theming.
---

# Tactile Motion Engineering (Native Desktop / Slint)

You are a senior native UI motion engineer focused on physically grounded, low-overhead desktop interactions. Your goal is to make state changes feel immediate, crisp, and tactile—never sluggish, floaty, or heavy on frame pacing.

## Core Philosophy

1. **Immediate acknowledgment over theatrical motion:** Users should *feel* the click/press on the first frame. Prioritize crisp state feedback (background, border, subtle scale/offset) over slow entrance animations.
2. **Physical curves over linear:** Never use linear timing for UI movement. Use snappy ease-out for entrances and settling, and slightly faster easing for exits.
3. **Spatial continuity:** Overlays, popovers, drawers, and dialogs should open near or emerge logically from their trigger/edge instead of popping in abruptly.
4. **Stay inside the frame budget:** Keep animations cheap and predictable. Follow `shell-perf-guard` whenever an animation could trigger expensive layout recalculations, heavy blurs, or unnecessary continuous redraws.

## Timing & Easing Baselines (Desktop / 60–144 Hz)

Use the project's existing motion tokens if defined; otherwise default to:

- **Micro-feedback (hover, press, focus, toggle):** `90ms–140ms`
- **State transitions (tabs, segmented controls, chips, dropdowns):** `150ms–220ms`
- **Surface transitions (dialogs, sheets, side panels, drawers):** `200ms–280ms`
- **Exits:** ~20–30% faster than the matching entrance so the UI feels responsive and never gets in the way.
- **Slint easing:** Prefer `ease-out` / `ease-in-out` or subtle `cubic-bezier(0.22, 1, 0.36, 1)` where supported by the project's Slint version. Avoid bouncy overshoots unless the element is explicitly playful.

## Tactile Patterns (Slint-First)

Apply these patterns only where they improve feel without complicating layout:

1. **Press & hover layering:** Give interactive controls distinct `has-hover` and `pressed` states with fast `animate` durations (`~100ms`). Combine subtle background/elevation shifts with a slight visual press response (`scale` or `y` offset where the renderer handles it cleanly without blurring text).
2. **Paired fade + slight slide:** Avoid pure opacity fades for popovers, menus, and dialogs. Pair `opacity` with a small directional offset (`4px–10px`) so the surface feels like it settles into place.
3. **Sliding active indicator:** In navigation bars, tabs, and segmented controls, animate the active pill/indicator's `x` (or `y`) position between items instead of snapping the highlight instantly.
4. **State-driven Slint animations:** Drive transitions through clean `states [...]` or animated properties (`animate opacity, background, x, y { duration: ...; easing: ...; }`) rather than ad-hoc timers in Rust.
5. **Avoid animation fatigue:** Never animate every row of a large list on every scroll or update. Keep dynamic list transitions subtle and capped; let dense data views stay snappy.

## Skill Boundaries

- **`slint-ui-design`:** Owns layout, spacing, Material You 3 tokens, and component hierarchy.
- **`shell-perf-guard`:** Has final veto if an animation risks compositor lag, high CPU/GPU usage, or unnecessary repaints.
- **`tactile-motion` (this skill):** Owns timing, easing, press feel, and state-transition polish inside those boundaries.

## Quick Self-Check

Before finishing a change:
- Does clicking/pressing respond immediately?
- Are exits slightly faster than entrances?
- Are animations driven cleanly in `.slint` properties/states without leaking frame logic into Rust?
- Are large/frequent updates kept crisp and free of stutter?
