//! Night light (`wlsunset`): warmer colours in the evening or all day.
//!
//! The session starts `wlsunset` from the `nightlight` entry of
//! `settings.ini`'s `[autostart]`, so that command line is also where the
//! settings live: [`read`] parses it, [`apply`] rewrites it and restarts
//! `wlsunset` with it. Switched off, the command starts with `:` (the shell's
//! no-op), which keeps the chosen temperature.

use crate::hyprland;

/// Colour temperature range offered (K); lower is warmer.
pub const TEMPERATURE: (u16, u16) = (2500, 6000);
/// Neutral daylight, wlsunset's own default for the day.
const DAY: u16 = 6500;
/// wlsunset's default for the night.
const NIGHT: u16 = 4000;
/// The place sunset is computed for; overridden in the session's
/// `environment` file.
const LOCATION: &str = r#"-l "${KOON_LATITUDE:-37.7}" -L "${KOON_LONGITUDE:-29.1}""#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NightLight {
    pub enabled: bool,
    /// Temperature at night (K).
    pub temperature: u16,
    /// Warm colours all day instead of from sunset to sunrise.
    pub all_day: bool,
    /// From and to when, instead of sunset and sunrise: minutes of the day.
    pub hours: Option<(u16, u16)>,
}

impl NightLight {
    /// As the options of the desktop have it.
    pub fn of(options: &crate::impulse::Options, enabled: bool) -> Self {
        let hours = minutes(options.text("light.night.from"))
            .zip(minutes(options.text("light.night.to")))
            .filter(|(from, to)| from != to);
        let automatic = options.enabled("light.night.automatic");
        Self {
            enabled,
            temperature: options.number("light.night.colorTemperature") as u16,
            all_day: !automatic,
            hours: hours.filter(|_| automatic),
        }
    }
}

/// The minute of the day of `19:00`.
pub fn minutes(time: &str) -> Option<u16> {
    let (hour, minute) = time.trim().split_once(':')?;
    let (hour, minute) = (hour.parse::<u16>().ok()?, minute.parse::<u16>().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

impl Default for NightLight {
    fn default() -> Self {
        Self {
            enabled: false,
            temperature: NIGHT,
            all_day: false,
            hours: None,
        }
    }
}

pub fn installed() -> bool {
    crate::launch::find_in_path("wlsunset").is_some()
}

/// The shell command for `settings`.
pub fn command(settings: NightLight) -> String {
    let night = settings.temperature.clamp(TEMPERATURE.0, TEMPERATURE.1);
    // wlsunset needs a day temperature above the night one.
    let day = if settings.all_day { night + 1 } else { DAY };
    let clock = |minute: u16| format!("{:02}:{:02}", minute / 60, minute % 60);
    let when = match settings.hours {
        Some((from, to)) => format!("-s {} -S {}", clock(from), clock(to)),
        None => LOCATION.to_owned(),
    };
    let args = format!("wlsunset {when} -t {night} -T {day}");
    if settings.enabled {
        format!("command -v wlsunset >/dev/null 2>&1 && exec {args}")
    } else {
        format!(": {args}")
    }
}

/// Read a command written by [`command`] or the one Kōon ships.
pub fn parse(command: &str) -> NightLight {
    let words: Vec<&str> = command.split_whitespace().collect();
    let option = |flag: &str| {
        let at = words.iter().position(|w| *w == flag)?;
        words.get(at + 1).copied()
    };
    let number = |flag: &str| option(flag)?.parse::<u16>().ok();
    let temperature = number("-t").unwrap_or(NIGHT);
    NightLight {
        enabled: command.contains("wlsunset") && words.first() != Some(&":"),
        temperature: temperature.clamp(TEMPERATURE.0, TEMPERATURE.1),
        all_day: number("-T").is_some_and(|day| day <= temperature + 1),
        hours: option("-s")
            .and_then(minutes)
            .zip(option("-S").and_then(minutes)),
    }
}

/// The night light of the active `settings.ini`.
pub async fn read() -> NightLight {
    tokio::task::spawn_blocking(|| {
        let ini = std::fs::read_to_string(hyprland::ini_path()).ok()?;
        Some(parse(&hyprland::get(&ini, "autostart", "nightlight")?))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// Save `settings` for the next login and restart (or stop) `wlsunset`.
pub async fn apply(settings: NightLight) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let command = command(settings);
        hyprland::update(&[("autostart", "nightlight", &command)]).map_err(|e| e.to_string())?;
        // The pause lets the old process release the gamma table: a second
        // wlsunset gives up on an output that is still in use.
        let restart = format!("(pkill -x -u \"$(id -u)\" wlsunset; sleep 0.3; {command})");
        crate::launch::spawn_shell(&restart, None).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_round_trip() {
        for enabled in [true, false] {
            for all_day in [true, false] {
                for hours in [None, Some((19 * 60, 6 * 60 + 30))] {
                    let n = NightLight {
                        enabled,
                        temperature: 3400,
                        all_day,
                        hours,
                    };
                    assert_eq!(parse(&command(n)), n);
                }
            }
        }
    }

    #[test]
    fn ships_switched_off() {
        let ini = include_str!("../../../assets/hyprland/settings.ini");
        let shipped = hyprland::get(ini, "autostart", "nightlight").unwrap();
        assert!(!NightLight::default().enabled);
        assert_eq!(shipped, command(NightLight::default()));
        assert!(!parse("").enabled);
    }

    /// Accounts from before that have it switched on, without options.
    #[test]
    fn reads_the_entry_shipped_before() {
        let entry =
            "command -v wlsunset >/dev/null 2>&1 && exec wlsunset -l \"${KOON_LATITUDE:-37.7}\"";
        assert_eq!(
            parse(entry),
            NightLight {
                enabled: true,
                ..NightLight::default()
            }
        );
    }
}
