//! Hyprland's request socket: what `hyprctl` asks, without starting it.
//!
//! The compositor answers one request per connection. With a Lua
//! configuration, [`dispatch`] takes an expression that makes a dispatcher,
//! such as `hl.dsp.focus({workspace = 3})`; the functions here build the ones
//! the shell needs from checked values, so nothing a window says about itself
//! gets into them.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// A busy compositor must not hold up the shell for longer.
const LIMIT: Duration = Duration::from_secs(2);

fn socket() -> io::Result<PathBuf> {
    let var = |name| std::env::var_os(name).ok_or(io::ErrorKind::NotFound);
    let instance = var("HYPRLAND_INSTANCE_SIGNATURE")?;
    Ok(PathBuf::from(var("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(instance)
        .join(".socket.sock"))
}

/// Hyprland's events by name and data (`workspacev2`, `2,2`), from now on. It
/// ends with the compositor.
pub fn events() -> impl futures::Stream<Item = (String, String)> {
    crate::stream::channel(32, async |mut output| {
        use futures::SinkExt;
        use tokio::io::AsyncBufReadExt;
        let Ok(path) = socket() else { return };
        let Ok(stream) = UnixStream::connect(path.with_file_name(".socket2.sock")).await else {
            return;
        };
        let mut lines = tokio::io::BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((name, data)) = line.split_once(">>")
                && output.send((name.into(), data.into())).await.is_err()
            {
                return;
            }
        }
    })
}

/// Sends one request and returns the answer.
pub async fn request(text: &str) -> io::Result<String> {
    let path = socket()?;
    let ask = async {
        let mut stream = UnixStream::connect(path).await?;
        stream.write_all(text.as_bytes()).await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        Ok(answer)
    };
    let late = |_| Err(io::ErrorKind::TimedOut.into());
    tokio::time::timeout(LIMIT, ask).await.unwrap_or_else(late)
}

async fn query<T: serde::de::DeserializeOwned>(name: &str) -> io::Result<T> {
    let answer = request(&format!("j/{name}")).await?;
    serde_json::from_str(&answer).map_err(io::Error::other)
}

/// Runs a dispatcher, given as a Lua expression.
pub async fn dispatch(expression: &str) -> Result<(), String> {
    let answer = request(&format!("/dispatch {expression}")).await;
    match answer.map_err(|e| e.to_string())?.trim() {
        "ok" => Ok(()),
        err => Err(format!("{expression}: {err}")),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WorkspaceRef {
    pub id: i64,
    pub name: String,
}

/// A window, in the logical pixels of all screens together.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Client {
    pub address: String,
    pub mapped: bool,
    pub hidden: bool,
    pub at: [f64; 2],
    pub size: [f64; 2],
    pub workspace: WorkspaceRef,
    pub floating: bool,
    pub pinned: bool,
    /// 0 for a normal window, 1 for a maximized one, 2 for one without a bar.
    pub fullscreen: i64,
    pub monitor: i64,
    pub class: String,
    pub title: String,
    pub xwayland: bool,
    #[serde(rename = "focusHistoryID")]
    pub focus_history: i64,
    /// Its name for programs that take pictures of it.
    #[serde(rename = "stableId")]
    pub stable_id: String,
}

/// A screen. `width` and `height` are its pixels before `transform`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub transform: i64,
    pub focused: bool,
    /// What bars and docks keep: left, top, right, bottom.
    pub reserved: [f64; 4],
    pub active_workspace: WorkspaceRef,
    /// The one that lies over it. Without a name, there is none.
    pub special_workspace: WorkspaceRef,
}

impl Monitor {
    /// Its size in logical pixels, as it stands.
    pub fn size(&self) -> (f64, f64) {
        let scale = if self.scale > 0. { self.scale } else { 1. };
        let (w, h) = (self.width / scale, self.height / scale);
        // The odd transforms are those by 90° and 270°.
        if self.transform % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }
}

pub async fn clients() -> io::Result<Vec<Client>> {
    query("clients").await
}

pub async fn monitors() -> io::Result<Vec<Monitor>> {
    query("monitors").await
}

/// A shortcut as Hyprland has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Bind {
    pub mouse: bool,
    pub modmask: u32,
    pub key: String,
    pub keycode: i64,
    pub description: String,
}

pub async fn binds() -> io::Result<Vec<Bind>> {
    query("binds").await
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Keyboard {
    /// The one whose layout counts.
    pub main: bool,
    /// Codes with commas between them, such as `us,tr`.
    pub layout: String,
    pub active_layout_index: usize,
}

pub async fn keyboards() -> io::Result<Vec<Keyboard>> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Devices {
        keyboards: Vec<Keyboard>,
    }
    let devices: Devices = query("devices").await?;
    Ok(devices.keyboards)
}

/// Where the pointer is.
pub async fn cursor() -> io::Result<(i32, i32)> {
    #[derive(Deserialize)]
    struct Position {
        x: f64,
        y: f64,
    }
    let at: Position = query("cursorpos").await?;
    Ok((at.x.round() as i32, at.y.round() as i32))
}

/// `address:0x…` for a dispatcher, unless it is something else than that.
fn window(address: &str) -> Result<String, String> {
    let digits = address.strip_prefix("0x").unwrap_or_default();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not a window: {address:?}"));
    }
    Ok(format!("\"address:{address}\""))
}

pub async fn focus_window(address: &str) -> Result<(), String> {
    let window = window(address)?;
    dispatch(&format!("hl.dsp.focus({{window = {window}}})")).await
}

pub async fn close_window(address: &str) -> Result<(), String> {
    let window = window(address)?;
    dispatch(&format!("hl.dsp.window.close({{window = {window}}})")).await
}

/// Shows a window that floats on all workspaces, or no more.
pub async fn pin_window(address: &str) -> Result<(), String> {
    let window = window(address)?;
    dispatch(&format!("hl.dsp.window.pin({{window = {window}}})")).await
}

/// The next (`1`) or previous (`-1`) workspace, also one that is empty.
pub async fn step_workspace(by: i32) -> Result<(), String> {
    dispatch(&format!("hl.dsp.focus({{workspace = \"r{by:+}\"}})")).await
}

/// Moves a window that floats, in logical pixels.
pub async fn shift_window(address: &str, x: i32, y: i32) -> Result<(), String> {
    let window = window(address)?;
    dispatch(&format!(
        "hl.dsp.window.move({{x = {x}, y = {y}, relative = true, window = {window}}})"
    ))
    .await
}

/// Shows or puts away the workspace that lies over the others.
pub async fn toggle_special() -> Result<(), String> {
    dispatch("hl.dsp.workspace.toggle_special(\"special\")").await
}

pub async fn focus_workspace(id: i64) -> Result<(), String> {
    dispatch(&format!("hl.dsp.focus({{workspace = {id}}})")).await
}

/// Moves a window to a workspace without going there.
pub async fn move_window(address: &str, workspace: i64) -> Result<(), String> {
    let window = window(address)?;
    dispatch(&format!(
        "hl.dsp.window.move({{workspace = {workspace}, follow = false, window = {window}}})"
    ))
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_get_into_a_dispatcher() {
        assert_eq!(window("0x5581abCD").unwrap(), "\"address:0x5581abCD\"");
        for bad in ["", "0x", "5581", "0x12\"}) os.exit() --", "title:x"] {
            assert!(window(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn screens_that_stand_upright_are_higher_than_wide() {
        let mut monitor = Monitor {
            width: 3840.,
            height: 2160.,
            scale: 2.,
            ..Monitor::default()
        };
        assert_eq!(monitor.size(), (1920., 1080.));
        monitor.transform = 1;
        assert_eq!(monitor.size(), (1080., 1920.));
        monitor.scale = 0.;
        assert_eq!(monitor.size(), (2160., 3840.));
    }

    #[test]
    fn reads_what_hyprland_says() {
        let clients: Vec<Client> = serde_json::from_str(
            r#"[{"address":"0x55","mapped":true,"hidden":false,"at":[5,45],"size":[950,1030],
                "workspace":{"id":2,"name":"2"},"floating":false,"pinned":false,"monitor":0,
                "class":"kitty","title":"~","xwayland":false,"focusHistoryID":3,"new":1}]"#,
        )
        .unwrap();
        assert_eq!(clients[0].workspace.id, 2);
        assert_eq!((clients[0].at, clients[0].focus_history), ([5., 45.], 3));
        let monitors: Vec<Monitor> = serde_json::from_str(
            r#"[{"id":0,"name":"DP-1","width":1920,"height":1080,"x":0,"y":0,"scale":1.0,
                "transform":0,"focused":true,"reserved":[0,40,0,0],
                "activeWorkspace":{"id":1,"name":"1"}}]"#,
        )
        .unwrap();
        assert_eq!(monitors[0].reserved[1], 40.);
        assert_eq!(monitors[0].active_workspace.id, 1);
    }
}
