//! What a click on the frozen screens can mean: a window, a panel, or a
//! picture inside a window.

use std::collections::VecDeque;

use serde_json::Value;

use crate::options::Options;
use crate::selection::{Area, Point};

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub screen: usize,
    pub area: Area,
    pub name: String,
    pub picture: bool,
}

/// A screen, as Hyprland and the compositor's protocols both know it.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub name: String,
    pub position: Point,
    pub size: Point,
}

fn numbers(value: Option<&Value>) -> Option<Point> {
    let value = value?;
    Some((value.get(0)?.as_f64()? as f32, value.get(1)?.as_f64()? as f32))
}

fn on_screen(screens: &[Screen], index: usize, at: Point, size: Point) -> Option<Area> {
    let screen = &screens[index];
    let (x, y) = (at.0 - screen.position.0, at.1 - screen.position.1);
    Area { x, y, w: size.0, h: size.1 }.on_screen(screen.size)
}

/// The windows that can be seen, in the order in which they lie on each
/// other, from `hyprctl -j clients` and `monitors`.
pub fn windows(clients: &str, monitors: &str, screens: &[Screen]) -> Vec<Target> {
    let list = |json: &str| match serde_json::from_str(json) {
        Ok(Value::Array(list)) => list,
        _ => Vec::new(),
    };
    let workspace = |monitor: &Value, key: &str| monitor.get(key)?.get("id")?.as_i64();
    let mut shown = Vec::new();
    for monitor in list(monitors) {
        let name = monitor.get("name").and_then(Value::as_str).unwrap_or_default();
        let Some(screen) = screens.iter().position(|s| s.name == name) else { continue };
        // Without one the special workspace has the number 0.
        let special = workspace(&monitor, "specialWorkspace").filter(|id| *id != 0);
        shown.extend(special.or_else(|| workspace(&monitor, "activeWorkspace")).map(|id| (id, screen)));
    }
    let mut found: Vec<(bool, i64, Target)> = Vec::new();
    for client in list(clients) {
        let on = client.get("workspace").and_then(|w| w.get("id")).and_then(Value::as_i64);
        let Some(&(_, screen)) = shown.iter().find(|(id, _)| Some(*id) == on) else { continue };
        let is = |key: &str| client.get(key).and_then(Value::as_bool);
        if is("hidden") == Some(true) || is("mapped") == Some(false) {
            continue;
        }
        let place = numbers(client.get("at")).zip(numbers(client.get("size")));
        let Some(area) = place.and_then(|(at, size)| on_screen(screens, screen, at, size)) else { continue };
        let name = client.get("class").and_then(Value::as_str).unwrap_or_default().to_owned();
        let history = client.get("focusHistoryID").and_then(Value::as_i64).unwrap_or(i64::MAX);
        let target = Target { screen, area, name, picture: false };
        found.push((is("floating") != Some(true), history, target));
    }
    found.sort_by_key(|(tiled, history, _)| (*tiled, *history));
    found.into_iter().map(|(_, _, target)| target).collect()
}

/// Panels and menus, from `hyprctl -j layers`. Not the bar and the dock.
pub fn layers(json: &str, screens: &[Screen]) -> Vec<Target> {
    let json: Value = serde_json::from_str(json).unwrap_or_default();
    let mut found = Vec::new();
    for (index, screen) in screens.iter().enumerate() {
        let levels = json.get(&screen.name).and_then(|s| s.get("levels"));
        for level in ["3", "2"] {
            let layers = levels.and_then(|l| l.get(level)).and_then(Value::as_array);
            for layer in layers.into_iter().flatten() {
                let name = layer.get("namespace").and_then(Value::as_str).unwrap_or_default();
                let side = |key: &str| layer.get(key).and_then(Value::as_f64).map(|side| side as f32);
                let place = side("x").zip(side("y")).zip(side("w").zip(side("h")));
                let area = place.and_then(|(at, size)| on_screen(screens, index, at, size));
                let Some(area) = area else { continue };
                let whole = area.w >= screen.size.0 && area.h >= screen.size.1;
                let resident = ["koon-panel", "koon-dock", "koon-corners", "koon-panel-catcher"];
                if whole || resident.contains(&name) {
                    continue;
                }
                found.push(Target { screen: index, area, name: name.to_owned(), picture: false });
            }
        }
    }
    found
}

/// A part of the screen that is looked at as a whole, in logical pixels.
const TILE: f32 = 8.0;
/// A smaller picture is an icon.
const SMALLEST: f32 = 64.0;

/// Photographs and drawings on a screen of `size`: rectangles full of colours
/// that change everywhere, with something plain around them.
pub fn pictures(rgb: &[u8], (width, height): (u32, u32), size: Point) -> Vec<Area> {
    let (width, height) = (width as usize, height as usize);
    let scale = width as f32 / size.0.max(1.0);
    let tile = (TILE * scale).round().max(4.0) as usize;
    let (columns, rows) = (width / tile, height / tile);
    if columns < 3 || rows < 3 || rgb.len() < width * height * 3 {
        return Vec::new();
    }
    // Text has two colours and what lies between them; a picture has many.
    let busy = |column: usize, row: usize| {
        let mut colours = [0_u16; 24];
        let mut known = 0;
        let step = (tile / 6).max(1);
        for y in (0..tile).step_by(step) {
            for x in (0..tile).step_by(step) {
                let at = ((row * tile + y) * width + column * tile + x) * 3;
                let part = |i: usize| u16::from(rgb[at + i] >> 3);
                let colour = part(0) << 10 | part(1) << 5 | part(2);
                if known < colours.len() && !colours[..known].contains(&colour) {
                    colours[known] = colour;
                    known += 1;
                }
            }
        }
        known >= 5
    };
    let mut open: Vec<bool> = (0..columns * rows).map(|i| busy(i % columns, i / columns)).collect();
    let mut found = Vec::new();
    for start in 0..open.len() {
        if !std::mem::take(&mut open[start]) {
            continue;
        }
        let (mut left, mut right) = (start % columns, start % columns);
        let (mut top, mut bottom) = (start / columns, start / columns);
        let mut count = 0;
        let mut next = VecDeque::from([start]);
        while let Some(at) = next.pop_front() {
            count += 1;
            let (column, row) = (at % columns, at / columns);
            (left, right) = (left.min(column), right.max(column));
            (top, bottom) = (top.min(row), bottom.max(row));
            let beside = [
                (column > 0).then(|| at - 1),
                (column + 1 < columns).then(|| at + 1),
                (row > 0).then(|| at - columns),
                (row + 1 < rows).then(|| at + columns),
            ];
            for at in beside.into_iter().flatten() {
                if std::mem::take(&mut open[at]) {
                    next.push_back(at);
                }
            }
        }
        let (across, down) = (right - left + 1, bottom - top + 1);
        let side = |tiles: usize| (tiles * tile) as f32 / scale;
        let area = Area { x: side(left), y: side(top), w: side(across), h: side(down) };
        let full = count as f32 / (across * down) as f32 > 0.75;
        let fits = area.w >= SMALLEST && area.h >= SMALLEST;
        // The wallpaper is one, too.
        let part = area.w <= size.0 / 2.0 && area.h <= size.1 / 2.0;
        if full && fits && part {
            found.push(area);
        }
    }
    // The smaller one lies on the larger one.
    found.sort_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
    found
}

/// Everything but the pictures, which take longer to find.
pub fn find(options: &Options, screens: &[Screen], json: [&str; 3]) -> Vec<Target> {
    let [clients, monitors, on_top] = json;
    let mut targets = if options.layers { layers(on_top, screens) } else { Vec::new() };
    if options.windows {
        targets.extend(windows(clients, monitors, screens));
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        let screen = |name: &str, x| Screen { name: name.into(), position: (x, 0.0), size: (800.0, 600.0) };
        vec![screen("A", 0.0), screen("B", 800.0)]
    }

    const MONITORS: &str = r#"[{"name": "A", "activeWorkspace": {"id": 1}, "specialWorkspace": {"id": 0}},
        {"name": "B", "activeWorkspace": {"id": 2}, "specialWorkspace": {"id": -98}}]"#;

    #[test]
    fn visible_windows_from_top_to_bottom() {
        let client = |class: &str, space, x, floating, history| {
            format!(
                r#"{{"class": "{class}", "workspace": {{"id": {space}}}, "at": [{x}, 50], "size": [300, 200],
                "floating": {floating}, "focusHistoryID": {history}, "mapped": true, "hidden": false}}"#
            )
        };
        let clients = [
            client("tiled", 1, 10, false, 0),
            client("floating", 1, 40, true, 3),
            client("covered", 2, 810, false, 1),
            client("special", -98, 900, false, 2),
            client("elsewhere", 5, 10, false, 4),
            client("outside", 1, 2000, false, 5),
        ];
        let found = windows(&format!("[{}]", clients.join(",")), MONITORS, &screens());
        let names: Vec<_> = found.iter().map(|t| (t.name.as_str(), t.screen, t.area.x)).collect();
        assert_eq!(names, [("floating", 0, 40.0), ("tiled", 0, 10.0), ("special", 1, 100.0)]);
        assert!(windows("oops", "", &screens()).is_empty());
    }

    #[test]
    fn menus_but_not_the_bar() {
        let json = r#"{"B": {"levels": {"2": [
            {"x": 800, "y": 0, "w": 800, "h": 40, "namespace": "koon-panel"},
            {"x": 1000, "y": 50, "w": 200, "h": 300, "namespace": "koon-tray-menu"}],
            "3": [{"x": 800, "y": 0, "w": 800, "h": 600, "namespace": "koon-capture"}]}}}"#;
        let found = layers(json, &screens());
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].screen, found[0].area.x, found[0].name.as_str()), (1, 200.0, "koon-tray-menu"));
    }

    #[test]
    fn a_picture_is_found_and_plain_things_are_not() {
        let (width, height) = (640_usize, 480_usize);
        let mut rgb = vec![30_u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                let at = (y * width + x) * 3;
                if (160..320).contains(&x) && (80..200).contains(&y) {
                    rgb[at] = (x * 13 + y * 7) as u8;
                    rgb[at + 1] = (x * 3 + y * 11) as u8;
                } else if (400..560).contains(&x) && (80..200).contains(&y) && (x / 2 + y / 3) % 2 == 0 {
                    // Something like text.
                    rgb[at..at + 3].fill(230);
                }
            }
        }
        let found = pictures(&rgb, (640, 480), (640.0, 480.0));
        assert_eq!(found, [Area { x: 160.0, y: 80.0, w: 160.0, h: 120.0 }]);
        // On a screen with small pixels it is as small as an icon.
        assert!(pictures(&rgb, (640, 480), (240.0, 180.0)).is_empty());
        assert!(pictures(&[], (640, 480), (640.0, 480.0)).is_empty());
    }
}
