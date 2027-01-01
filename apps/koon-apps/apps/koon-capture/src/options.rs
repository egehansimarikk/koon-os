//! What Kōon Settings keeps about screenshots and recordings, in the shell's
//! `impulse.json`.

use std::path::{Path, PathBuf};

use koon_sys::home_dir;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// A click selects the window under it.
    pub windows: bool,
    /// Or a panel or menu.
    pub layers: bool,
    /// Or a picture in a window.
    pub pictures: bool,
    pub labels: bool,
    pub opacity: f32,
    pub picture_opacity: f32,
    pub padding: f32,
    pub aim_lines: bool,
    pub circle_width: f32,
    pub circle_padding: f32,
    pub satty: bool,
    /// The shell looks like this family.
    pub waffle: bool,
    pub screenshots: Option<PathBuf>,
    pub recordings: Option<PathBuf>,
}

impl Options {
    pub fn load() -> Self {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        let config = config.filter(|dir| dir.is_absolute()).unwrap_or_else(|| home_dir().join(".config"));
        let json = std::fs::read_to_string(config.join("koon/impulse.json")).unwrap_or_default();
        Self::parse(&json, &home_dir())
    }

    fn parse(json: &str, home: &Path) -> Self {
        let json: Value = serde_json::from_str(json).unwrap_or_default();
        let get = |key: &str| json.get(format!("regionSelector.{key}"));
        let enabled = |key: &str, default| get(key).and_then(Value::as_bool).unwrap_or(default);
        let number = |key: &str, default: f64| get(key).and_then(Value::as_f64).unwrap_or(default) as f32;
        let folder = |key: &str| {
            let path = json.get(key)?.as_str().filter(|path| !path.is_empty())?;
            Some(match path.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => home.join(path),
            })
        };
        Self {
            windows: enabled("targetRegions.windows", true),
            layers: enabled("targetRegions.layers", false),
            pictures: enabled("targetRegions.content", true),
            labels: enabled("targetRegions.showLabel", false),
            opacity: number("targetRegions.opacity", 0.3).clamp(0.0, 1.0),
            picture_opacity: number("targetRegions.contentRegionOpacity", 0.8).clamp(0.0, 1.0),
            padding: number("targetRegions.selectionPadding", 5.0).clamp(0.0, 200.0),
            aim_lines: enabled("rect.showAimLines", true),
            circle_width: number("circle.strokeWidth", 6.0).clamp(1.0, 40.0),
            circle_padding: number("circle.padding", 10.0).clamp(0.0, 200.0),
            satty: enabled("annotation.useSatty", false),
            waffle: json.get("panelFamily").and_then(Value::as_str) == Some("waffle"),
            screenshots: folder("screenSnip.savePath"),
            recordings: folder("screenRecord.savePath"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_set_is_the_default() {
        let home = Path::new("/home/u");
        let plain = Options::parse("", home);
        assert!(plain.windows && !plain.layers && plain.recordings.is_none());
        let json = r#"{"regionSelector.targetRegions.windows": false, "regionSelector.circle.padding": 4,
            "screenRecord.savePath": "~/Rec", "screenSnip.savePath": "", "other": 1}"#;
        let set = Options::parse(json, home);
        assert_eq!((set.windows, set.circle_padding), (false, 4.0));
        assert_eq!(set.recordings.as_deref(), Some(Path::new("/home/u/Rec")));
        assert_eq!(Options { windows: true, circle_padding: 10.0, recordings: None, ..set }, plain);
    }
}
