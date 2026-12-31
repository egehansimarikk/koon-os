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

fn screens(monitors: &[Monitor], clients: &[Client]) -> Vec<Screen> {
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
}
