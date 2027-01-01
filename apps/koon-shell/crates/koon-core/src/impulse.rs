//! Shell-specific options. Keys track dots-hyprland cbd6bd0. Only overrides
//! are written, preserving unknown keys and future defaults on image upgrades.
pub use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, LazyLock};

/// Explicit activation inventory. A new key defaults to storage only until a
/// consumer and its activation point have been reviewed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Activation {
    Stored,
    Startup,
    OnUse,
    Partial,
    Reload,
}
pub static ACTIVATION: LazyLock<BTreeMap<String, Activation>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../assets/config/impulse-activation.json"
    ))
    .expect("invalid activation inventory")
});
pub fn activation(key: &str) -> Activation {
    if key.starts_with("effects.") {
        return Activation::Reload;
    }
    ACTIVATION.get(key).copied().unwrap_or(Activation::Stored)
}

pub type Values = BTreeMap<String, Value>;
pub static DEFAULTS: LazyLock<Arc<Values>> = LazyLock::new(|| {
    Arc::new(
        serde_json::from_str(include_str!("../../../assets/config/impulse.json"))
            .expect("invalid built-in shell defaults"),
    )
});

#[derive(Debug, Clone, PartialEq)]
pub struct Options(Arc<Values>);
impl Default for Options {
    fn default() -> Self {
        Self(DEFAULTS.clone())
    }
}

fn validate(key: &str, value: &Value) -> io::Result<()> {
    let valid = DEFAULTS.get(key).is_some_and(|sample| match sample {
        Value::Array(list) => value.as_array().is_some_and(|v| {
            v.iter().all(|e| {
                if key != "ai.extraModels" && list.first().is_none_or(Value::is_string) {
                    e.is_string()
                } else {
                    e.is_object()
                }
            })
        }),
        Value::Number(n) if n.is_i64() => value.as_u64().is_some_and(|n| n <= i32::MAX as u64),
        Value::Number(_) => value.as_f64().is_some_and(|f| f.is_finite() && f >= 0.),
        Value::Bool(_) => value.is_boolean(),
        Value::String(_) => value.is_string(),
        _ => false,
    });
    let valid = valid
        && match key {
            "battery.suspend" | "battery.low" | "battery.critical" => {
                value.as_u64().is_some_and(|v| v <= 100)
            }
            "battery.full" => value.as_u64().is_some_and(|v| (1..=101).contains(&v)),
            "sidebar.quickToggles.android.toggles" => value
                .as_array()
                .is_some_and(|a| a.iter().all(|item| item["type"].is_string())),
            "language.ui" => matches!(value.as_str(), Some("auto" | "tr" | "en")),
            "panelFamily" => matches!(value.as_str(), Some("ii" | "waffle")),
            "appearance.palette.type" => matches!(
                value.as_str(),
                Some(
                    "auto"
                        | "scheme-content"
                        | "scheme-expressive"
                        | "scheme-fidelity"
                        | "scheme-fruit-salad"
                        | "scheme-monochrome"
                        | "scheme-neutral"
                        | "scheme-rainbow"
                        | "scheme-tonal-spot"
                )
            ),
            "appearance.palette.accentColor" => value
                .as_str()
                .is_some_and(|s| s.is_empty() || s.parse::<koon_theme::Seed>().is_ok()),
            "appearance.transparency.backgroundTransparency"
            | "appearance.transparency.contentTransparency"
            | "appearance.wallpaperTheming.terminalGenerationProps.harmony" => {
                value.as_f64().is_some_and(|f| f <= 1.)
            }
            "bar.cornerStyle" | "policies.ai" | "policies.weeb" => {
                value.as_u64().is_some_and(|i| i <= 2)
            }
            "bar.workspaces.shown" | "overview.rows" | "overview.columns" => value
                .as_f64()
                .is_some_and(|i| i.fract() == 0. && (1.0..=32.0).contains(&i)),
            "resources.updateInterval" => value.as_u64().is_some_and(|i| i >= 1000),
            _ => true,
        };
    if valid {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Invalid setting: {key}"),
        ))
    }
}

pub fn parse(key: &str, text: &str) -> io::Result<Value> {
    let value = if DEFAULTS.get(key).is_some_and(Value::is_string) {
        Value::from(text)
    } else {
        serde_json::from_str(text).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?
    };
    validate(key, &value)?;
    Ok(value)
}

pub fn display(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

impl Options {
    pub fn path() -> std::path::PathBuf {
        crate::config::config_home().join("koon/impulse.json")
    }
    pub fn load() -> Self {
        let old = std::fs::read_to_string(crate::config::user_path()).unwrap_or_default();
        let mut result = Self::default().inherit(&old);
        match std::fs::read_to_string(Self::path()) {
            Ok(data) => match serde_json::from_str::<Values>(&data) {
                Ok(entries) => {
                    for (key, val) in entries {
                        if validate(&key, &val).is_ok() {
                            Arc::make_mut(&mut result.0).insert(key, val);
                        } else {
                            log::warn!("Ignoring invalid shell option {key}");
                        }
                    }
                }
                Err(e) => log::error!("impulse.json: {e}"),
            },
            Err(e) if e.kind() != io::ErrorKind::NotFound => log::error!("impulse.json: {e}"),
            _ => (),
        }
        result
    }
    /// With what the user's `shell.toml` says about what is an option now. Its
    /// old defaults are no choice: Kōon Settings wrote all of them to the file.
    fn inherit(self, toml: &str) -> Self {
        let old: toml::Table = toml.parse().unwrap_or_default();
        let get = |section: &str, key: &str| match section {
            "" => old.get(key),
            _ => old.get(section)?.get(key),
        };
        let text = |section, key| {
            let text = get(section, key)?.as_str()?.trim();
            let shipped = ["", "kitty", "%H:%M", "%a %e %b"].contains(&text);
            (!shipped).then(|| text.to_owned())
        };
        let mut found: Vec<(&str, Value)> = Vec::new();
        if let Some(terminal) = text("", "terminal") {
            found.push(("apps.terminal", terminal.into()));
        }
        if let Some(font) = text("appearance", "font") {
            found.push(("appearance.fonts.main", font.into()));
        }
        if let Some(clock) = text("panel", "clock_format") {
            let format = qt_format(&clock.replace(":%S", ""));
            found.extend(format.map(|format| ("time.format", format.into())));
            found.push(("time.secondPrecision", clock.contains(":%S").into()));
        }
        let date = text("panel", "date_format").and_then(|date| qt_format(&date));
        found.extend(date.map(|date| ("time.dateFormat", date.into())));
        if let Some(time) = get("osd", "timeout_ms").and_then(toml::Value::as_integer)
            && time != 1500
        {
            found.push(("osd.timeout", time.into()));
        }
        let glass = get("appearance", "glass_opacity").and_then(toml::Value::as_float);
        if let Some(glass) = glass.filter(|glass| (0. ..=1.).contains(glass) && *glass != 0.78) {
            let shown = ((1. - glass) * 100.).round() / 100.;
            found.push(("appearance.transparency.enable", true.into()));
            found.push(("appearance.transparency.automatic", false.into()));
            found.push((
                "appearance.transparency.backgroundTransparency",
                shown.into(),
            ));
        }
        found.retain(|(key, value)| validate(key, value).is_ok());
        let with = |all: Self, (key, value)| all.with(key, value);
        found.into_iter().fold(self, with)
    }

    pub fn save(key: &str, value: Value) -> io::Result<Self> {
        validate(key, &value)?;
        crate::atomic::edit(
            &Self::path(),
            |old| {
                let mut entries: Values = serde_json::from_str(old.unwrap_or("{}"))?;
                if DEFAULTS[key] == value {
                    entries.remove(key);
                } else {
                    entries.insert(key.into(), value);
                }
                Ok(serde_json::to_string_pretty(&entries)? + "\n")
            },
            || Ok(()),
        )?;
        Ok(Self::load())
    }
    /// The same with another value, which is not saved.
    pub fn with(&self, key: &str, value: Value) -> Self {
        let mut values = self.0.clone();
        Arc::make_mut(&mut values).insert(key.into(), value);
        Self(values)
    }
    pub fn value(&self, key: &str) -> &Value {
        self.0.get(key).unwrap_or(&Value::Null)
    }
    /// Every option with its value.
    pub fn all(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }
    pub fn text(&self, key: &str) -> &str {
        self.value(key).as_str().unwrap_or_default()
    }
    pub fn enabled(&self, key: &str) -> bool {
        self.value(key).as_bool().unwrap_or_default()
    }
    pub fn number(&self, key: &str) -> f64 {
        self.value(key).as_f64().unwrap_or_default()
    }
    pub fn strings(&self, key: &str) -> impl Iterator<Item = &str> {
        self.value(key)
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }
    pub fn changed(&self, key: &str) -> bool {
        self.0.get(key) != DEFAULTS.get(key)
    }
    /// The `strftime` format of the clock.
    pub fn clock_format(&self) -> String {
        let time = format_clock(self.text("time.format"));
        if self.enabled("time.secondPrecision") && !time.contains("%S") {
            return time.replace("%M", "%M:%S");
        }
        time
    }
    /// The one of the date beside it.
    pub fn date_format(&self) -> String {
        format_clock(self.text("time.dateFormat"))
    }
    /// The terminal: `<terminal> -e <command>`.
    pub fn terminal(&self) -> &str {
        self.text("apps.terminal")
    }
    pub fn waffle(&self) -> bool {
        self.text("panelFamily") == "waffle"
    }
}
/// What Qt and `strftime` call the same part of a date.
const PARTS: [(&str, &str); 19] = [
    ("yyyy", "%Y"),
    ("yy", "%y"),
    ("MMMM", "%B"),
    ("MMM", "%b"),
    ("MM", "%m"),
    ("M", "%-m"),
    ("dddd", "%A"),
    ("ddd", "%a"),
    ("dd", "%d"),
    ("d", "%-d"),
    ("HH", "%H"),
    ("H", "%-H"),
    ("hh", "%H"),
    ("h", "%-H"),
    ("mm", "%M"),
    ("ss", "%S"),
    ("AP", "%p"),
    ("ap", "%P"),
    ("%", "%%"),
];

/// A `strftime` format from one of Qt. What is not known stays as it is.
pub fn format_clock(mut value: &str) -> String {
    // With a half of the day, an hour is one of twelve.
    let half = value.to_lowercase().contains("ap");
    let mut result = String::new();
    while !value.is_empty() {
        if let Some((key, code)) = PARTS.into_iter().find(|(k, _)| value.starts_with(k)) {
            result.push_str(match key {
                "hh" if half => "%I",
                "h" if half => "%-I",
                _ => code,
            });
            value = &value[key.len()..];
        } else {
            let c = value.chars().next().unwrap();
            result.push(c);
            value = &value[c.len_utf8()..];
        }
    }
    result
}

/// The other way round, if all of it has a name.
fn qt_format(strftime: &str) -> Option<String> {
    let mut result = String::new();
    let mut rest = strftime;
    while let Some(i) = rest.find('%') {
        result.push_str(&rest[..i]);
        rest = &rest[i..];
        let more = [("%I", "hh"), ("%l", "h"), ("%-I", "h"), ("%e", "d")];
        let known = PARTS.into_iter().map(|(qt, code)| (code, qt)).chain(more);
        let (code, qt) = known.rev().find(|(code, _)| rest.starts_with(code))?;
        result.push_str(qt);
        rest = &rest[code.len()..];
    }
    result.push_str(rest);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_valid() {
        assert_eq!(DEFAULTS.len(), 283);
        assert!(DEFAULTS.keys().eq(ACTIVATION.keys()));
        assert_eq!(activation("unlisted"), Activation::Stored);
        assert_eq!(activation("bar.vertical"), Activation::Reload);
        assert_eq!(activation("dock.pinnedOnStartup"), Activation::Startup);
        for (k, v) in DEFAULTS.iter() {
            validate(k, v).unwrap_or_else(|e| panic!("{k}: {e}"));
            assert_eq!(&parse(k, &display(v)).unwrap(), v);
        }
        assert!(validate("panelFamily", &Value::from("invalid")).is_err());
        assert!(validate("overview.rows", &Value::from(0)).is_err());
    }

    #[test]
    fn a_format_goes_both_ways() {
        for (qt, strftime) in [
            ("hh:mm", "%H:%M"),
            ("h:mm ap", "%-I:%M %P"),
            ("hh:mm AP", "%I:%M %p"),
            ("ddd, dd/MM", "%a, %d/%m"),
            ("d MMMM yyyy", "%-d %B %Y"),
        ] {
            assert_eq!(format_clock(qt), strftime);
            if qt != "hh:mm AP" {
                assert_eq!(qt_format(strftime).as_deref(), Some(qt));
            }
        }
        assert_eq!(qt_format("%I:%M %p").as_deref(), Some("hh:mm AP"));
        assert_eq!(qt_format("%a %e %b").as_deref(), Some("ddd d MMM"));
        assert_eq!(qt_format("week %V"), None);
    }

    #[test]
    fn the_old_file_is_still_heard() {
        let o = Options::default().inherit(
            "terminal = \"foot\"\n[appearance]\nglass_opacity = 0.7\nfont = \"\"\n\
             [panel]\nclock_format = \"%I:%M:%S %p\"\n[osd]\ntimeout_ms = 2500\n",
        );
        assert_eq!(o.terminal(), "foot");
        assert_eq!(o.clock_format(), "%I:%M:%S %p");
        assert_eq!(o.number("osd.timeout"), 2500.);
        assert_eq!(
            o.number("appearance.transparency.backgroundTransparency"),
            0.3
        );
        assert!(!o.changed("appearance.fonts.main") && !o.changed("time.dateFormat"));
        let shipped =
            "terminal = \"kitty\"\n[appearance]\nglass_opacity = 0.78\n[osd]\ntimeout_ms = 1500";
        let shipped = Options::default().inherit(shipped);
        assert!(!shipped.changed("apps.terminal") && !shipped.changed("osd.timeout"));
        assert!(!shipped.enabled("appearance.transparency.enable"));
        assert!(Options::default().inherit("not [ toml").text("time.format") == "hh:mm");
    }
}
