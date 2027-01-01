//! What was copied, from the history that `koon-clip` keeps in
//! `~/.local/share/koon-clip`.

use std::io;
use std::path::PathBuf;

use serde::Deserialize;

use crate::launch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub id: u64,
    pub content: Content,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Content {
    Text {
        text: String,
    },
    /// A PNG file in `images`.
    Image {
        file: String,
        width: u32,
        height: u32,
    },
}

#[derive(Deserialize)]
struct Entry {
    id: u64,
    content: Content,
    #[serde(default)]
    pinned: bool,
}

#[derive(Default, Deserialize)]
struct History {
    #[serde(default)]
    entries: Vec<Entry>,
}

fn folder() -> PathBuf {
    crate::desktop::data_home().join("koon-clip")
}

pub fn picture(file: &str) -> PathBuf {
    folder().join("images").join(file)
}

/// All of it, the last one first. Blocks.
pub fn load() -> Vec<Clip> {
    parse(&std::fs::read_to_string(folder().join("history.json")).unwrap_or_default())
}

fn parse(text: &str) -> Vec<Clip> {
    let history: History = serde_json::from_str(text).unwrap_or_default();
    let clips = history.entries.into_iter().map(|entry| Clip {
        id: entry.id,
        content: entry.content,
        pinned: entry.pinned,
    });
    clips.collect()
}

impl Clip {
    /// On one line.
    pub fn line(&self, most: usize) -> String {
        match &self.content {
            Content::Text { text } => {
                // Nothing is made of what nobody sees.
                let words = text.split_whitespace().take(most);
                crate::ui::truncate(&words.collect::<Vec<_>>().join(" "), most)
            }
            Content::Image { width, height, .. } => format!("{width} × {height}"),
        }
    }

    /// Puts it on the clipboard again.
    pub fn copy(&self) -> io::Result<()> {
        match &self.content {
            Content::Text { text } => launch::copy_to_clipboard(text),
            Content::Image { file, .. } => {
                let path = launch::shell_quote(&picture(file).to_string_lossy());
                launch::spawn_shell(&format!("wl-copy --type image/png < {path}"), None)
            }
        }
    }
}

/// Takes one out of the history, under the lock that `koon-clip` uses. Blocks.
pub fn forget(id: u64) -> io::Result<()> {
    let folder = folder();
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("history.lock"))?;
    lock.lock()?;
    let path = folder.join("history.json");
    // Whatever else the file has is kept.
    let mut history: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    let Some(entries) = history["entries"].as_array_mut() else {
        return Ok(());
    };
    let Some(at) = entries.iter().position(|e| e["id"] == id) else {
        return Ok(());
    };
    let gone = entries.remove(at);
    let new = path.with_extension("json.new");
    std::fs::write(&new, serde_json::to_vec_pretty(&history)?)?;
    std::fs::rename(&new, &path)?;
    if let Some(file) = gone["content"]["file"].as_str() {
        let _ = std::fs::remove_file(picture(file));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_history_of_koon_clip() {
        let clips = parse(
            r#"{"next_id": 9, "entries": [
                {"id": 8, "hash": 1, "content": {"type": "text", "text": "two\n  lines"},
                 "pinned": true, "created": 1, "last_used": 1},
                {"id": 3, "hash": 2, "content": {"type": "image", "file": "a.png",
                 "width": 40, "height": 30, "bytes": 99}, "created": 1, "last_used": 1}]}"#,
        );
        let lines: Vec<_> = clips.iter().map(|c| (c.id, c.line(40), c.pinned)).collect();
        assert_eq!(
            lines,
            [(8, "two lines".into(), true), (3, "40 × 30".into(), false)]
        );
        assert!(parse("").is_empty() && parse("[1]").is_empty());
    }
}
