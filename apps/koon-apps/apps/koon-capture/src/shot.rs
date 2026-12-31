//! Wayland screenshots via `grim` and `wl-copy`. The region is chosen in
//! [`crate::select`].

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use chrono::NaiveDateTime;
use koon_sys::{SysError, home_dir, run, runtime_dir, which};
use serde_json::Value;
use tokio::process::Command;

use crate::cli::{ShotKind, Target};

const TOOL_TIMEOUT: Duration = Duration::from_secs(10);
/// What `koon-capture --region` reports on stderr after its messages' prefix;
/// the window reads it.
pub const COPIED: &str = "koon-capture: copied to the clipboard";
pub const NOT_COPIED: &str = "koon-capture: not copied to the clipboard: ";

/// Optional tools, probed once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tools {
    pub grim: bool,
    pub wl_copy: bool,
    pub notify_send: bool,
}

impl Tools {
    pub fn detect() -> Self {
        Self {
            grim: which("grim").is_some(),
            wl_copy: which("wl-copy").is_some(),
            notify_send: which("notify-send").is_some(),
        }
    }

    /// The tool a capture mode is missing, if any.
    pub fn missing_for(self, kind: ShotKind, compositor: Compositor) -> Option<&'static str> {
        if !self.grim {
            return Some("grim");
        }
        match kind {
            ShotKind::Window => compositor.ipc_tool().filter(|t| which(t).is_none()),
            _ => None,
        }
    }
}

/// Compositors whose IPC can report the focused window's geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compositor {
    Hyprland,
    Sway,
    Niri,
    Unknown,
}

impl Compositor {
    /// Detects the running compositor from its IPC environment variables.
    pub fn detect_with(env: impl Fn(&str) -> Option<String>) -> Self {
        let set = |k: &str| env(k).is_some_and(|v| !v.is_empty());
        if set("HYPRLAND_INSTANCE_SIGNATURE") {
            Self::Hyprland
        } else if set("NIRI_SOCKET") {
            Self::Niri
        } else if set("SWAYSOCK") {
            Self::Sway
        } else {
            Self::Unknown
        }
    }

    pub fn detect() -> Self {
        Self::detect_with(|k| std::env::var(k).ok())
    }

    pub fn ipc_tool(self) -> Option<&'static str> {
        match self {
            Self::Hyprland => Some("hyprctl"),
            Self::Sway => Some("swaymsg"),
            Self::Niri => Some("niri"),
            Self::Unknown => None,
        }
    }

    pub fn supports_window(self) -> bool {
        self != Self::Unknown
    }
}

/// A rectangle in the compositor's global logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl fmt::Display for Geometry {
    /// The `X,Y WxH` format understood by `grim -g`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{} {}x{}", self.x, self.y, self.w, self.h)
    }
}

impl Geometry {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Option<Self> {
        (w >= 1.0 && h >= 1.0).then(|| Self {
            x: x.round() as i32,
            y: y.round() as i32,
            w: w.round() as u32,
            h: h.round() as u32,
        })
    }
}

fn pair(v: &Value) -> Option<(f64, f64)> {
    Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
}

/// Parses `hyprctl activewindow -j`.
pub fn parse_hyprland_active(json: &str) -> Option<Geometry> {
    let v: Value = serde_json::from_str(json).ok()?;
    let (x, y) = pair(v.get("at")?)?;
    let (w, h) = pair(v.get("size")?)?;
    Geometry::new(x, y, w, h)
}

/// Parses `swaymsg -t get_tree`, returning the focused view's rect.
pub fn parse_sway_focused(json: &str) -> Option<Geometry> {
    fn find(node: &Value) -> Option<Geometry> {
        let is_view = node.get("pid").is_some() || node.get("app_id").is_some_and(|a| !a.is_null());
        if node.get("focused").and_then(Value::as_bool) == Some(true) && is_view {
            let r = node.get("rect")?;
            return Geometry::new(
                r.get("x")?.as_f64()?,
                r.get("y")?.as_f64()?,
                r.get("width")?.as_f64()?,
                r.get("height")?.as_f64()?,
            );
        }
        ["nodes", "floating_nodes"].iter().filter_map(|k| node.get(*k)?.as_array()).flatten().find_map(find)
    }
    find(&serde_json::from_str(json).ok()?)
}

/// Parses `niri msg -j focused-window` + `niri msg -j focused-output`.
///
/// Requires niri ≥ 25.08, which reports window layout positions.
pub fn parse_niri_focused(window_json: &str, output_json: &str) -> Option<Geometry> {
    let win: Value = serde_json::from_str(window_json).ok()?;
    let out: Value = serde_json::from_str(output_json).ok()?;
    let layout = win.get("layout")?;
    let (tx, ty) = pair(layout.get("tile_pos_in_workspace_view")?)?;
    let (ox, oy) = layout.get("window_offset_in_tile").and_then(pair).unwrap_or((0.0, 0.0));
    let (w, h) = pair(layout.get("window_size")?)?;
    let logical = out.get("logical")?;
    let (lx, ly) = (logical.get("x")?.as_f64()?, logical.get("y")?.as_f64()?);
    Geometry::new(lx + tx + ox, ly + ty + oy, w, h)
}

/// The folder of Kōon Settings, else `~/Pictures/Screenshots`.
pub fn screenshot_dir() -> PathBuf {
    let chosen = crate::options::Options::load().screenshots;
    chosen.unwrap_or_else(|| home_dir().join("Pictures/Screenshots"))
}

/// Builds a timestamped path in `dir`, adding `-1`, `-2`, … if taken.
pub fn timestamped_path(
    dir: &Path,
    prefix: &str,
    ext: &str,
    now: NaiveDateTime,
    exists: impl Fn(&Path) -> bool,
) -> PathBuf {
    let stem = format!("{prefix}_{}", now.format("%Y-%m-%d_%H-%M-%S"));
    let mut path = dir.join(format!("{stem}.{ext}"));
    let mut n = 1;
    while exists(&path) {
        path = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    path
}

/// `Screenshot_2026-12-03_14-05-09.png`.
pub fn screenshot_path(dir: &Path, now: NaiveDateTime, exists: impl Fn(&Path) -> bool) -> PathBuf {
    timestamped_path(dir, "Screenshot", "png", now, exists)
}

/// Arguments for `grim`.
pub fn grim_args(geometry: Option<Geometry>, path: &Path) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(g) = geometry {
        args.extend(["-g".to_owned(), g.to_string()]);
    }
    args.push(path.to_string_lossy().into_owned());
    args
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShotError {
    #[error("selection cancelled")]
    Cancelled,
    #[error("`{0}` is not installed")]
    MissingTool(&'static str),
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Failed(String),
}

impl From<SysError> for ShotError {
    fn from(e: SysError) -> Self {
        Self::Failed(e.to_string())
    }
}

async fn json_of(program: &str, args: &[&str]) -> Result<String, ShotError> {
    let out = run(program, args, TOOL_TIMEOUT).await?;
    if out.success() {
        Ok(out.stdout)
    } else {
        Err(ShotError::Failed(format!("`{program}` failed: {}", out.detail())))
    }
}

async fn focused_window(compositor: Compositor) -> Result<Geometry, ShotError> {
    let none = || ShotError::Failed("no focused window".into());
    match compositor {
        Compositor::Hyprland => {
            parse_hyprland_active(&json_of("hyprctl", &["activewindow", "-j"]).await?).ok_or_else(none)
        }
        Compositor::Sway => {
            parse_sway_focused(&json_of("swaymsg", &["-t", "get_tree", "-r"]).await?).ok_or_else(none)
        }
        Compositor::Niri => {
            let (win, out) = tokio::join!(
                json_of("niri", &["msg", "-j", "focused-window"]),
                json_of("niri", &["msg", "-j", "focused-output"])
            );
            let (win, out) = (win?, out?);
            if win.trim() == "null" {
                return Err(none());
            }
            parse_niri_focused(&win, &out).ok_or_else(|| {
                ShotError::Unsupported(
                    "this niri version does not report window positions (needs ≥ 25.08)".into(),
                )
            })
        }
        Compositor::Unknown => {
            Err(ShotError::Unsupported("Active-window capture needs Hyprland, Sway or niri".into()))
        }
    }
}

/// Copies a PNG to the Wayland clipboard.
pub async fn copy_to_clipboard(path: &Path) -> Result<(), ShotError> {
    let file =
        std::fs::File::open(path).map_err(|e| ShotError::Failed(format!("{}: {e}", path.display())))?;
    let status = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::from(file))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match tokio::time::timeout(TOOL_TIMEOUT, status).await {
        Ok(Ok(s)) if s.success() => Ok(()),
        Ok(Ok(s)) => Err(ShotError::Failed(format!("wl-copy exited with {}", s.code().unwrap_or(-1)))),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Err(ShotError::MissingTool("wl-copy")),
        Ok(Err(e)) => Err(ShotError::Failed(format!("wl-copy: {e}"))),
        Err(_) => Err(ShotError::Failed("wl-copy timed out".into())),
    }
}

pub async fn copy_text(text: &str) -> Result<(), ShotError> {
    // Not through a pipe: wl-copy stays behind and would keep it open.
    let mut command = Command::new("wl-copy");
    command.args(["--", text]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let status = command.status().await.map_err(|e| ShotError::Failed(format!("wl-copy: {e}")))?;
    if status.success() { Ok(()) } else { Err(ShotError::Failed("wl-copy failed".into())) }
}

/// The program to draw on a screenshot with.
pub fn editor(satty: bool) -> Option<&'static str> {
    let order = if satty { ["satty", "swappy"] } else { ["swappy", "satty"] };
    order.into_iter().find(|program| which(program).is_some())
}

/// Lets the user draw on the picture in `from`, and save it to `to`.
pub async fn edit(from: &Path, to: &Path) -> Result<(), ShotError> {
    let satty = crate::options::Options::load().satty;
    let program = editor(satty).ok_or(ShotError::MissingTool("swappy"))?;
    let [read, write] = if program == "satty" { ["--filename", "--output-filename"] } else { ["-f", "-o"] };
    let mut command = Command::new(program);
    command.arg(read).arg(from).arg(write).arg(to).stdin(Stdio::null()).stdout(Stdio::null());
    let status = command.status().await.map_err(|e| ShotError::Failed(format!("{program}: {e}")))?;
    if status.success() { Ok(()) } else { Err(ShotError::Failed(format!("{program} failed"))) }
}

/// Outcome of a successful capture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shot {
    /// `None` if it went to the clipboard only.
    pub path: Option<PathBuf>,
    /// `Some(err)` if saving worked but copying to the clipboard did not.
    pub clipboard_error: Option<String>,
    pub copied: bool,
}

/// The file a screenshot is written to; one for the clipboard only is
/// removed again by [`deliver`].
pub async fn new_file(target: Target) -> Result<PathBuf, ShotError> {
    let failed = |e: std::io::Error, path: &Path| ShotError::Failed(format!("{}: {e}", path.display()));
    if !target.saves() {
        return Ok(runtime_dir().join(format!("koon-capture-{}.png", std::process::id())));
    }
    let dir = screenshot_dir();
    tokio::fs::create_dir_all(&dir).await.map_err(|e| failed(e, &dir))?;
    Ok(screenshot_path(&dir, chrono::Local::now().naive_local(), |p| p.exists()))
}

/// Brings the picture in `path`, a [`new_file`], to where `target` says.
pub async fn deliver(path: PathBuf, target: Target, tools: Tools) -> Result<Shot, ShotError> {
    let copied = match target {
        Target::File => return Ok(Shot { path: Some(path), ..Shot::default() }),
        _ if !tools.wl_copy => Err(ShotError::MissingTool("wl-copy")),
        _ => copy_to_clipboard(&path).await,
    };
    if target.saves() {
        let clipboard_error = copied.err().map(|e| e.to_string());
        return Ok(Shot { path: Some(path), copied: clipboard_error.is_none(), clipboard_error });
    }
    // wl-copy has read it by now.
    let _ = tokio::fs::remove_file(&path).await;
    copied.map(|()| Shot { copied: true, ..Shot::default() })
}

/// Takes a screenshot of all screens or of the focused window.
pub async fn take(
    kind: ShotKind,
    target: Target,
    tools: Tools,
    compositor: Compositor,
) -> Result<Shot, ShotError> {
    if let Some(tool) = tools.missing_for(kind, compositor) {
        return Err(ShotError::MissingTool(tool));
    }
    let geometry = match kind {
        ShotKind::Fullscreen => None,
        ShotKind::Region => return region_in_own_process().await,
        ShotKind::Window => Some(focused_window(compositor).await?),
    };
    let path = new_file(target).await?;
    let args = grim_args(geometry, &path);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = run("grim", &args, TOOL_TIMEOUT).await?;
    if !out.success() {
        return Err(ShotError::Failed(format!("grim failed: {}", out.detail())));
    }
    deliver(path, target, tools).await
}

/// `koon-capture --region` for a process that already has windows: the
/// selection is drawn on layer surfaces, which need Slint for themselves.
async fn region_in_own_process() -> Result<Shot, ShotError> {
    let failed = |e: std::io::Error| ShotError::Failed(format!("koon-capture --region: {e}"));
    let program = std::env::current_exe().map_err(failed)?;
    let mut command = Command::new(program);
    command.arg("--region").stdin(Stdio::null()).kill_on_drop(true);
    let out = command.output().await.map_err(failed)?;
    region_result(
        out.status.code(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

/// Reads what `koon-capture --region` printed.
fn region_result(code: Option<i32>, stdout: &str, stderr: &str) -> Result<Shot, ShotError> {
    match code {
        Some(0) => {
            let path = stdout.trim();
            Ok(Shot {
                path: (!path.is_empty()).then(|| path.into()),
                copied: stderr.lines().any(|l| l == COPIED),
                clipboard_error: stderr.lines().find_map(|l| l.strip_prefix(NOT_COPIED)).map(Into::into),
            })
        }
        Some(130) => Err(ShotError::Cancelled),
        _ => {
            let reason = stderr.lines().rev().find_map(|l| l.strip_prefix("koon-capture: "));
            Err(ShotError::Failed(reason.unwrap_or("the selection ended unexpectedly").into()))
        }
    }
}

/// Fire-and-forget desktop notification (ignored when unavailable).
pub async fn notify(tools: Tools, summary: &str, body: &str) {
    notify_with(tools, summary, body, None).await;
}

/// The same with a picture.
pub async fn notify_with(tools: Tools, summary: &str, body: &str, picture: Option<&Path>) {
    if tools.notify_send {
        let picture = picture.map(|p| format!("--hint=string:image-path:{}", p.display()));
        let mut args = vec!["--app-name=Kōon Capture", "--icon=camera-photo"];
        args.extend(picture.as_deref());
        args.extend(["--", summary, body]);
        let _ = run("notify-send", &args, TOOL_TIMEOUT).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn t() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 3).unwrap().and_hms_opt(14, 5, 9).unwrap()
    }

    #[test]
    fn screenshot_filenames() {
        let dir = Path::new("/home/u/Pictures/Screenshots");
        assert_eq!(
            screenshot_path(dir, t(), |_| false),
            Path::new("/home/u/Pictures/Screenshots/Screenshot_2026-12-03_14-05-09.png")
        );
        let taken = [
            dir.join("Screenshot_2026-12-03_14-05-09.png"),
            dir.join("Screenshot_2026-12-03_14-05-09-1.png"),
        ];
        assert_eq!(
            screenshot_path(dir, t(), |p| taken.iter().any(|x| x == p)),
            dir.join("Screenshot_2026-12-03_14-05-09-2.png")
        );
    }

    #[test]
    fn grim_arguments() {
        let p = Path::new("/tmp/a.png");
        assert_eq!(grim_args(None, p), ["/tmp/a.png"]);
        let g = Geometry { x: -1920, y: 0, w: 800, h: 600 };
        assert_eq!(grim_args(Some(g), p), ["-g", "-1920,0 800x600", "/tmp/a.png"]);
    }

    #[test]
    fn hyprland_parsing() {
        let json = r#"{"address":"0x1","mapped":true,"at":[1930,60],"size":[1280,720],"workspace":{"id":1},"title":"x"}"#;
        assert_eq!(parse_hyprland_active(json), Some(Geometry { x: 1930, y: 60, w: 1280, h: 720 }));
        assert_eq!(parse_hyprland_active("{}"), None);
        assert_eq!(parse_hyprland_active("Invalid"), None);
    }

    #[test]
    fn sway_parsing() {
        let json = r#"{"id":1,"type":"root","focused":false,"rect":{"x":0,"y":0,"width":3840,"height":1080},"nodes":[
            {"id":2,"type":"output","focused":false,"rect":{"x":0,"y":0,"width":1920,"height":1080},"nodes":[
              {"id":3,"type":"workspace","focused":false,"rect":{"x":0,"y":0,"width":1920,"height":1080},"nodes":[
                {"id":4,"type":"con","focused":false,"pid":10,"app_id":"foot","rect":{"x":0,"y":0,"width":960,"height":1080},"nodes":[]}
              ],"floating_nodes":[
                {"id":5,"type":"floating_con","focused":true,"pid":11,"app_id":"mpv","rect":{"x":100,"y":200,"width":640,"height":360},"nodes":[]}
              ]}
            ]}
        ]}"#;
        assert_eq!(parse_sway_focused(json), Some(Geometry { x: 100, y: 200, w: 640, h: 360 }));
        // A focused workspace (no window) yields nothing.
        let empty = r#"{"type":"root","focused":false,"nodes":[{"type":"workspace","focused":true,"rect":{"x":0,"y":0,"width":10,"height":10},"nodes":[]}]}"#;
        assert_eq!(parse_sway_focused(empty), None);
    }

    #[test]
    fn niri_parsing() {
        let win = r#"{"id":12,"title":"t","app_id":"kitty","is_focused":true,"layout":{
            "pos_in_scrolling_layout":[1,1],"tile_size":[964.0,1056.0],"window_size":[960,1052],
            "tile_pos_in_workspace_view":[16.0,12.0],"window_offset_in_tile":[2.0,2.0]}}"#;
        let out = r#"{"name":"DP-1","logical":{"x":1920,"y":0,"width":2560,"height":1440,"scale":1.0,"transform":"Normal"}}"#;
        assert_eq!(parse_niri_focused(win, out), Some(Geometry { x: 1938, y: 14, w: 960, h: 1052 }));
        let old = r#"{"id":12,"title":"t","app_id":"kitty","is_focused":true}"#;
        assert_eq!(parse_niri_focused(old, out), None);
        let offscreen = win.replace("[16.0,12.0]", "null");
        assert_eq!(parse_niri_focused(&offscreen, out), None);
    }

    #[test]
    fn region_output_is_understood() {
        let read = |code, out: &str, err: &str| region_result(Some(code), out, err);
        let saved = Shot { path: Some("/p/a b.png".into()), copied: true, clipboard_error: None };
        assert_eq!(read(0, "/p/a b.png\n", &format!("a log line\n{COPIED}\n")), Ok(saved));
        assert_eq!(read(0, "", COPIED), Ok(Shot { copied: true, ..Shot::default() }));
        let error = read(0, "/p/a.png", &format!("{NOT_COPIED}`wl-copy` is not installed")).unwrap();
        assert_eq!(error.clipboard_error.as_deref(), Some("`wl-copy` is not installed"));
        assert_eq!(read(130, "", ""), Err(ShotError::Cancelled));
        assert_eq!(read(1, "", "koon-capture: no screen\n"), Err(ShotError::Failed("no screen".into())));
    }

    #[test]
    fn compositor_detection() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_owned())
        };
        assert_eq!(
            Compositor::detect_with(env(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc")])),
            Compositor::Hyprland
        );
        assert_eq!(Compositor::detect_with(env(&[("SWAYSOCK", "/run/sway.sock")])), Compositor::Sway);
        assert_eq!(
            Compositor::detect_with(env(&[("SWAYSOCK", "/x"), ("NIRI_SOCKET", "/y")])),
            Compositor::Niri
        );
        assert_eq!(Compositor::detect_with(env(&[("HYPRLAND_INSTANCE_SIGNATURE", "")])), Compositor::Unknown);
        assert!(!Compositor::Unknown.supports_window());
    }

    #[test]
    fn missing_tools() {
        let none = Tools::default();
        assert_eq!(none.missing_for(ShotKind::Fullscreen, Compositor::Unknown), Some("grim"));
        let grim = Tools { grim: true, ..none };
        assert_eq!(grim.missing_for(ShotKind::Region, Compositor::Unknown), None);
        assert_eq!(grim.missing_for(ShotKind::Fullscreen, Compositor::Unknown), None);
        assert_eq!(grim.missing_for(ShotKind::Window, Compositor::Unknown), None);
    }
}
