//! Shell-specific options. Keys track dots-hyprland cbd6bd0. Only overrides
//! are written, preserving unknown keys and future defaults on image upgrades.
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, LazyLock};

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

impl Options {
    pub fn path() -> std::path::PathBuf {
        crate::config::config_home().join("koon/impulse.json")
    }
    pub fn load() -> Self {
        let mut result = Self::default();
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
    pub fn value(&self, key: &str) -> &Value {
        self.0.get(key).unwrap_or(&Value::Null)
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
    pub fn waffle(&self) -> bool {
        self.text("panelFamily") == "waffle"
    }
}
/// Translate Qt date patterns once when configuration changes. Unrecognised
/// characters stay literal, including percent signs.
pub fn format_clock(mut value: &str) -> String {
    let mut result = String::new();
    while !value.is_empty() {
        if let Some((key, code)) = [
            ("yyyy", "%Y"),
            ("yy", "%y"),
            ("MMMM", "%B"),
            ("MMM", "%b"),
            ("MM", "%m"),
            ("dddd", "%A"),
            ("ddd", "%a"),
            ("dd", "%d"),
            ("d", "%-d"),
            ("hh", "%H"),
            ("HH", "%H"),
            ("h", "%-H"),
            ("mm", "%M"),
            ("ss", "%S"),
            ("AP", "%p"),
            ("ap", "%P"),
            ("%", "%%"),
        ]
        .into_iter()
        .find(|(k, _)| value.starts_with(k))
        {
            result.push_str(code);
            value = &value[key.len()..];
        } else {
            let c = value.chars().next().unwrap();
            result.push(c);
            value = &value[c.len_utf8()..];
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_valid() {
        assert_eq!(DEFAULTS.len(), 280);
        for (k, v) in DEFAULTS.iter() {
            validate(k, v).unwrap();
        }
        assert!(validate("panelFamily", &Value::from("invalid")).is_err());
        assert!(validate("overview.rows", &Value::from(0)).is_err());
    }
}
