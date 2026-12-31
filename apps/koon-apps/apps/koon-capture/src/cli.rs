//! Command-line flags. Parsing is pure so it can be unit-tested.

use std::fmt;
use std::path::PathBuf;

/// Replay buffer lengths offered in the UI and accepted on the CLI.
pub const REPLAY_LENGTHS: [u32; 3] = [15, 30, 60];
pub const DEFAULT_REPLAY_SECONDS: u32 = 30;

pub const USAGE: &str = "\
Usage: koon-capture [ACTION] [OPTIONS]

Without an action the graphical app opens.

Screenshots (saved to ~/Pictures/Screenshots and copied to the clipboard):
  --fullscreen            Capture all outputs
  --region                Select a region of the frozen screen: Enter saves and
                          copies it, Ctrl+C only copies, Ctrl+S only saves,
                          Space takes the whole screen, Escape cancels
  --window                Capture the focused window (Hyprland, Sway, niri)
  --no-clipboard          Do not copy the screenshot to the clipboard
  --copy                  Copy it to the clipboard without saving a file
  --output FILE           With --region: only write it to FILE, at once
  --circle                With --output: draw around what is wanted
  --pick-color            Print and copy the colour of a pixel

Recordings (saved to ~/Videos):
  --record region|screen  Record until it is called again
  --sound                 With the sound of the computer

Instant replay (clips saved to ~/Videos/Clips):
  --save-replay           Save the last N seconds of the replay buffer
  --replay-start [SECS]   Start the replay buffer (15, 30 or 60; default 30)
  --replay-stop           Stop the replay buffer
  --daemon [SECS]         Run the headless replay service (org.koon.Capture);
                          starts recording immediately when SECS is given

  -h, --help              Show this help
  -V, --version           Show the version

Exit status: 0 success, 1 failure, 2 usage error, 130 cancelled.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShotKind {
    Fullscreen,
    Region,
    Window,
}

impl ShotKind {
    pub const ALL: [ShotKind; 3] = [Self::Fullscreen, Self::Region, Self::Window];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fullscreen => "Fullscreen",
            Self::Region => "Region",
            Self::Window => "Active Window",
        }
    }
}

/// Where a screenshot goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    FileAndClipboard,
    File,
    Clipboard,
}

impl Target {
    pub fn saves(self) -> bool {
        self != Self::Clipboard
    }
}

/// What the process should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Gui,
    Shot {
        kind: ShotKind,
        target: Target,
    },
    /// A region in a file, for another program.
    Cut {
        output: PathBuf,
        circle: bool,
    },
    Color,
    Record {
        screen: bool,
        sound: bool,
    },
    SaveReplay,
    ReplayStart(u32),
    ReplayStop,
    Daemon(Option<u32>),
    Help,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    Unknown(String),
    Conflict(String, String),
    BadSeconds(String),
    Unexpected(String),
    /// This option says what to do with a screenshot, but none is taken.
    WithoutShot(&'static str),
    /// This option needs the other one.
    Without(&'static str, &'static str),
    BadRecording(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(a) => write!(f, "unknown option `{a}`"),
            Self::Conflict(a, b) => write!(f, "`{a}` cannot be combined with `{b}`"),
            Self::BadSeconds(s) => write!(f, "invalid replay length `{s}` (expected 15, 30 or 60)"),
            Self::Unexpected(a) => write!(f, "unexpected argument `{a}`"),
            Self::Without(flag, other) => write!(f, "`{flag}` requires {other}"),
            Self::BadRecording(what) => write!(f, "cannot record `{what}` (expected region or screen)"),
            Self::WithoutShot(flag) => {
                write!(f, "`{flag}` requires --fullscreen, --region or --window")
            }
        }
    }
}

impl std::error::Error for CliError {}

fn parse_seconds(raw: &str) -> Result<u32, CliError> {
    raw.trim_end_matches('s')
        .parse::<u32>()
        .ok()
        .filter(|s| REPLAY_LENGTHS.contains(s))
        .ok_or_else(|| CliError::BadSeconds(raw.to_owned()))
}

/// Reads an optional `SECS` value given inline (`--flag=30`) or as the next
/// non-flag argument.
fn optional_secs(
    args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
    inline: Option<&str>,
) -> Result<Option<u32>, CliError> {
    if let Some(v) = inline {
        return parse_seconds(v).map(Some);
    }
    match args.next_if(|next| !next.starts_with('-')) {
        Some(v) => parse_seconds(&v).map(Some),
        None => Ok(None),
    }
}

/// Parses arguments (without the program name).
pub fn parse_args<I, S>(args: I) -> Result<Mode, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into).peekable();
    let mut action: Option<(String, Mode)> = None;
    let mut target: Option<(&'static str, Target)> = None;

    let (mut output, mut circle, mut sound) = (None, false, false);

    while let Some(arg) = args.next() {
        // Accept `--flag=value` for the flags that take a value.
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_owned(), Some(v.to_owned())),
            _ => (arg.clone(), None),
        };
        let mode = match flag.as_str() {
            "--fullscreen" => Mode::Shot { kind: ShotKind::Fullscreen, target: Target::default() },
            "--region" => Mode::Shot { kind: ShotKind::Region, target: Target::default() },
            "--window" | "--active-window" => {
                Mode::Shot { kind: ShotKind::Window, target: Target::default() }
            }
            "--circle" if inline.is_none() => {
                circle = true;
                continue;
            }
            "--sound" if inline.is_none() => {
                sound = true;
                continue;
            }
            "--output" => {
                let file = inline.or_else(|| args.next()).filter(|file| !file.is_empty());
                output = Some(PathBuf::from(file.ok_or(CliError::Without("--output", "a file"))?));
                continue;
            }
            "--pick-color" => Mode::Color,
            "--record" => {
                let what = inline.clone().or_else(|| args.next()).unwrap_or_default();
                let screen = match what.as_str() {
                    "screen" => true,
                    "region" => false,
                    _ => return Err(CliError::BadRecording(what)),
                };
                Mode::Record { screen, sound: false }
            }
            "--save-replay" => Mode::SaveReplay,
            "--replay-start" => Mode::ReplayStart(
                optional_secs(&mut args, inline.as_deref())?.unwrap_or(DEFAULT_REPLAY_SECONDS),
            ),
            "--replay-stop" => Mode::ReplayStop,
            "--daemon" => Mode::Daemon(optional_secs(&mut args, inline.as_deref())?),
            "-h" | "--help" => return Ok(Mode::Help),
            "-V" | "--version" => return Ok(Mode::Version),
            "--no-clipboard" | "--copy" if inline.is_none() => {
                let new = if flag == "--copy" {
                    ("--copy", Target::Clipboard)
                } else {
                    ("--no-clipboard", Target::File)
                };
                if let Some((old, _)) = target.filter(|old| *old != new) {
                    return Err(CliError::Conflict(old.into(), flag));
                }
                target = Some(new);
                continue;
            }
            "--no-clipboard" | "--copy" => return Err(CliError::Unexpected(arg)),
            other if other.starts_with('-') => return Err(CliError::Unknown(arg)),
            _ => return Err(CliError::Unexpected(arg)),
        };
        if inline.is_some() && !matches!(mode, Mode::ReplayStart(_) | Mode::Daemon(_) | Mode::Record { .. }) {
            return Err(CliError::Unexpected(arg));
        }
        if let Some((prev, _)) = &action {
            return Err(CliError::Conflict(prev.clone(), flag));
        }
        action = Some((flag, mode));
    }

    let action = action.map(|(_, mode)| mode);
    if sound && !matches!(action, Some(Mode::Record { .. })) {
        return Err(CliError::Without("--sound", "--record"));
    }
    if let Some(output) = output {
        return match (action, target) {
            (Some(Mode::Shot { kind: ShotKind::Region, .. }), None) => Ok(Mode::Cut { output, circle }),
            (_, Some((flag, _))) => Err(CliError::Conflict("--output".into(), flag.into())),
            _ => Err(CliError::Without("--output", "--region")),
        };
    }
    if circle {
        return Err(CliError::Without("--circle", "--output"));
    }
    match (action, target) {
        (Some(Mode::Record { screen, .. }), None) => Ok(Mode::Record { screen, sound }),
        (Some(Mode::Shot { kind, .. }), Some((_, target))) => Ok(Mode::Shot { kind, target }),
        (_, Some((flag, _))) => Err(CliError::WithoutShot(flag)),
        (mode, None) => Ok(mode.unwrap_or(Mode::Gui)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Mode, CliError> {
        parse_args(args.iter().copied())
    }

    #[test]
    fn no_args_opens_gui() {
        assert_eq!(p(&[]), Ok(Mode::Gui));
    }

    #[test]
    fn screenshot_flags() {
        assert_eq!(
            p(&["--region"]),
            Ok(Mode::Shot { kind: ShotKind::Region, target: Target::FileAndClipboard })
        );
        assert_eq!(
            p(&["--fullscreen"]),
            Ok(Mode::Shot { kind: ShotKind::Fullscreen, target: Target::FileAndClipboard })
        );
        assert_eq!(
            p(&["--window"]),
            Ok(Mode::Shot { kind: ShotKind::Window, target: Target::FileAndClipboard })
        );
        assert_eq!(
            p(&["--no-clipboard", "--region"]),
            Ok(Mode::Shot { kind: ShotKind::Region, target: Target::File })
        );
        assert_eq!(
            p(&["--active-window", "--no-clipboard"]),
            Ok(Mode::Shot { kind: ShotKind::Window, target: Target::File })
        );
    }

    #[test]
    fn a_screenshot_can_go_to_the_clipboard_only() {
        let copy = Mode::Shot { kind: ShotKind::Fullscreen, target: Target::Clipboard };
        assert_eq!(p(&["--fullscreen", "--copy"]), Ok(copy.clone()));
        assert_eq!(p(&["--copy", "--fullscreen", "--copy"]), Ok(copy));
        assert_eq!(p(&["--copy"]), Err(CliError::WithoutShot("--copy")));
        assert_eq!(p(&["--copy=1", "--region"]), Err(CliError::Unexpected("--copy=1".into())));
        assert_eq!(
            p(&["--region", "--copy", "--no-clipboard"]),
            Err(CliError::Conflict("--copy".into(), "--no-clipboard".into()))
        );
    }

    #[test]
    fn other_uses_of_a_region() {
        let cut = |circle| Ok(Mode::Cut { output: "/tmp/a.png".into(), circle });
        assert_eq!(p(&["--region", "--output", "/tmp/a.png"]), cut(false));
        assert_eq!(p(&["--circle", "--output=/tmp/a.png", "--region"]), cut(true));
        assert_eq!(p(&["--region", "--output"]), Err(CliError::Without("--output", "a file")));
        assert_eq!(p(&["--output", "a"]), Err(CliError::Without("--output", "--region")));
        assert!(p(&["--region", "--copy", "--output", "a"]).is_err());
        assert_eq!(p(&["--circle", "--region"]), Err(CliError::Without("--circle", "--output")));
        assert_eq!(p(&["--pick-color"]), Ok(Mode::Color));
    }

    #[test]
    fn recordings() {
        assert_eq!(p(&["--record", "region"]), Ok(Mode::Record { screen: false, sound: false }));
        assert_eq!(p(&["--sound", "--record=screen"]), Ok(Mode::Record { screen: true, sound: true }));
        assert_eq!(p(&["--record", "all"]), Err(CliError::BadRecording("all".into())));
        assert_eq!(p(&["--record"]), Err(CliError::BadRecording(String::new())));
        assert_eq!(p(&["--sound"]), Err(CliError::Without("--sound", "--record")));
    }

    #[test]
    fn replay_flags() {
        assert_eq!(p(&["--save-replay"]), Ok(Mode::SaveReplay));
        assert_eq!(p(&["--replay-stop"]), Ok(Mode::ReplayStop));
        assert_eq!(p(&["--replay-start"]), Ok(Mode::ReplayStart(30)));
        assert_eq!(p(&["--replay-start", "60"]), Ok(Mode::ReplayStart(60)));
        assert_eq!(p(&["--replay-start=15"]), Ok(Mode::ReplayStart(15)));
        assert_eq!(p(&["--replay-start", "15s"]), Ok(Mode::ReplayStart(15)));
        assert_eq!(p(&["--daemon"]), Ok(Mode::Daemon(None)));
        assert_eq!(p(&["--daemon", "30"]), Ok(Mode::Daemon(Some(30))));
    }

    #[test]
    fn help_and_version_win() {
        assert_eq!(p(&["--region", "--help"]), Ok(Mode::Help));
        assert_eq!(p(&["-V"]), Ok(Mode::Version));
    }

    #[test]
    fn errors() {
        assert_eq!(p(&["--bogus"]), Err(CliError::Unknown("--bogus".into())));
        assert_eq!(p(&["shot"]), Err(CliError::Unexpected("shot".into())));
        assert_eq!(
            p(&["--region", "--fullscreen"]),
            Err(CliError::Conflict("--region".into(), "--fullscreen".into()))
        );
        assert_eq!(p(&["--replay-start", "45"]), Err(CliError::BadSeconds("45".into())));
        assert_eq!(p(&["--replay-start=abc"]), Err(CliError::BadSeconds("abc".into())));
        assert_eq!(p(&["--region=1"]), Err(CliError::Unexpected("--region=1".into())));
        assert_eq!(p(&["--no-clipboard"]), Err(CliError::WithoutShot("--no-clipboard")));
        assert_eq!(p(&["--no-clipboard", "--save-replay"]), Err(CliError::WithoutShot("--no-clipboard")));
        assert!(CliError::BadSeconds("45".into()).to_string().contains("15, 30 or 60"));
    }
}
