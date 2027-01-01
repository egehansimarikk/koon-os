//! The layout of the keyboard, and whether Super is held.

use futures::{SinkExt, Stream, StreamExt};

use super::ipc::{self, Keyboard};

/// What `hyprland.conf` sends while Super goes down (`1`) and up (`0`).
const SUPER: &str = "koon-super";

/// The code of the layout in use, if there is more than one to choose from.
fn layout(keyboards: &[Keyboard]) -> Option<String> {
    let main = keyboards.iter().find(|k| k.main).or(keyboards.first())?;
    let codes: Vec<_> = main.layout.split(',').map(str::trim).collect();
    let code = codes.get(main.active_layout_index)?;
    (codes.len() > 1 && !code.is_empty()).then(|| (*code).to_owned())
}

/// The layout, now and after each change; `None` while there is only one.
pub fn layouts() -> impl Stream<Item = Option<String>> {
    crate::stream::channel(1, async |mut output| {
        let mut events = std::pin::pin!(ipc::events());
        let mut last = None;
        loop {
            match ipc::keyboards().await {
                Ok(keyboards) => {
                    let now = layout(&keyboards);
                    if last.as_ref() != Some(&now) {
                        if output.send(now.clone()).await.is_err() {
                            return;
                        }
                        last = Some(now);
                    }
                }
                Err(err) => log::warn!("cannot ask Hyprland for its keyboards: {err}"),
            }
            loop {
                match events.next().await {
                    Some((name, _)) if name == "activelayout" || name == "configreloaded" => break,
                    Some(_) => {}
                    None => return,
                }
            }
        }
    })
}

fn held(name: &str, data: &str) -> Option<bool> {
    let state = data.strip_prefix(SUPER).filter(|_| name == "custom")?;
    match state.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Whether Super is held, each time that changes.
pub fn super_key() -> impl Stream<Item = bool> {
    ipc::events().filter_map(async |(name, data)| held(&name, &data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_layout_says_nothing() {
        let keyboard = |main, layout: &str, active_layout_index| Keyboard {
            main,
            layout: layout.into(),
            active_layout_index,
        };
        assert_eq!(layout(&[]), None);
        assert_eq!(layout(&[keyboard(true, "tr", 0)]), None);
        let two = [keyboard(false, "de", 0), keyboard(true, "us, tr", 1)];
        assert_eq!(layout(&two).as_deref(), Some("tr"));
        assert_eq!(layout(&[keyboard(true, "us,tr", 7)]), None);
    }

    #[test]
    fn only_the_shells_own_event_is_super() {
        assert_eq!(held("custom", "koon-super 1"), Some(true));
        assert_eq!(held("custom", "koon-super 0"), Some(false));
        assert_eq!(held("custom", "other 1"), None);
        assert_eq!(held("openwindow", "koon-super 1"), None);
    }
}
