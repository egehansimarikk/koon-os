//! What happens on each screen: its workspace, and whether a window fills it.

use std::time::Duration;

use futures::{SinkExt, Stream, StreamExt};

use super::ipc::{self, Client, Monitor};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    /// The connector, such as `eDP-1`.
    pub name: String,
    pub workspace: i64,
    /// The highest with a window on this screen.
    pub last_workspace: i64,
    /// A window fills all of it.
    pub fullscreen: bool,
    /// It has the focus.
    pub focused: bool,
    /// The special workspace that lies over it, without `special:`.
    pub special: Option<String>,
    /// The workspaces of the whole desktop that have windows, in order.
    pub spaces: Vec<Space>,
}

/// A workspace with windows on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Space {
    pub id: i64,
    /// Of the largest window.
    pub class: String,
    pub title: String,
}

/// Several events come together when a window opens or moves.
const SETTLE: Duration = Duration::from_millis(40);

fn matters(event: &str) -> bool {
    matches!(
        event,
        "workspacev2"
            | "focusedmonv2"
            | "fullscreen"
            | "openwindow"
            | "closewindow"
            | "movewindowv2"
            | "moveworkspacev2"
            | "activespecialv2"
            | "monitoraddedv2"
            | "monitorremovedv2"
    )
}

fn spaces(clients: &[Client]) -> Vec<Space> {
    let mut largest = std::collections::BTreeMap::new();
    for client in clients.iter().filter(|c| c.mapped && c.workspace.id > 0) {
        let area = client.size[0] * client.size[1];
        let best = largest.entry(client.workspace.id).or_insert((area, client));
        if area > best.0 {
            *best = (area, client);
        }
    }
    let space = |(id, (_, client)): (i64, (f64, &Client))| Space {
        id,
        class: client.class.clone(),
        title: client.title.clone(),
    };
    largest.into_iter().map(space).collect()
}

fn screens(monitors: &[Monitor], clients: &[Client]) -> Vec<Screen> {
    let spaces = spaces(clients);
    let screen = |monitor: &Monitor| {
        let here = || {
            clients
                .iter()
                .filter(|c| c.monitor == monitor.id && c.mapped)
        };
        let workspace = monitor.active_workspace.id;
        Screen {
            name: monitor.name.clone(),
            workspace,
            last_workspace: here().map(|c| c.workspace.id).fold(1, i64::max),
            fullscreen: here().any(|c| {
                // Bit 1 is a maximized window, which leaves the bar in place.
                c.fullscreen & 2 != 0 && (c.workspace.id == workspace || c.pinned)
            }),
            focused: monitor.focused,
            special: {
                let name = &monitor.special_workspace.name;
                let name = name.strip_prefix("special:").unwrap_or(name);
                (!name.is_empty()).then(|| name.to_owned())
            },
            spaces: spaces.clone(),
        }
    };
    monitors.iter().map(screen).collect()
}

/// The screens, now and after each change. It ends with the compositor.
pub fn stream() -> impl Stream<Item = Vec<Screen>> {
    crate::stream::channel(1, async |mut output| {
        let mut events = std::pin::pin!(ipc::events().filter(|(name, _)| {
            let matters = matters(name);
            async move { matters }
        }));
        let mut last = Vec::new();
        loop {
            match tokio::try_join!(ipc::monitors(), ipc::clients()) {
                Ok((monitors, clients)) => {
                    let now = screens(&monitors, &clients);
                    if now != last {
                        if output.send(now.clone()).await.is_err() {
                            return;
                        }
                        last = now;
                    }
                }
                Err(err) => log::warn!("cannot ask Hyprland for its screens: {err}"),
            }
            if events.next().await.is_none() {
                return;
            }
            let more = async { while events.next().await.is_some() {} };
            let _ = tokio::time::timeout(SETTLE, more).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hyprland::ipc::WorkspaceRef;

    #[test]
    fn only_the_workspace_on_the_screen_can_fill_it() {
        let space = |id| WorkspaceRef {
            id,
            name: id.to_string(),
        };
        let monitor = Monitor {
            name: "DP-1".into(),
            active_workspace: space(2),
            ..Monitor::default()
        };
        let mut game = Client {
            mapped: true,
            workspace: space(3),
            fullscreen: 2,
            ..Client::default()
        };
        let state = &screens(std::slice::from_ref(&monitor), &[game.clone()])[0];
        assert_eq!((state.workspace, state.last_workspace), (2, 3));
        assert!(!state.fullscreen);
        game.workspace = space(2);
        assert!(screens(std::slice::from_ref(&monitor), &[game.clone()])[0].fullscreen);
        game.fullscreen = 1;
        assert!(!screens(&[monitor], &[game])[0].fullscreen);
    }

    #[test]
    fn a_workspace_is_known_by_its_largest_window() {
        let window = |id, class: &str, size| Client {
            mapped: true,
            workspace: WorkspaceRef {
                id,
                name: String::new(),
            },
            class: class.into(),
            size,
            ..Client::default()
        };
        let clients = [
            window(4, "small", [100., 100.]),
            window(4, "large", [900., 500.]),
            window(2, "kitty", [10., 10.]),
            window(-99, "hidden", [900., 900.]),
        ];
        let monitor = Monitor {
            special_workspace: WorkspaceRef {
                id: -99,
                name: "special:notes".into(),
            },
            ..Monitor::default()
        };
        let state = &screens(&[monitor], &clients)[0];
        assert_eq!(state.special.as_deref(), Some("notes"));
        let known: Vec<_> = state.spaces.iter().map(|s| (s.id, &*s.class)).collect();
        assert_eq!(known, [(2, "kitty"), (4, "large")]);
        assert_eq!(screens(&[Monitor::default()], &[])[0].special, None);
    }
}
