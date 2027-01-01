//! A style of the cookie clock that suits the wallpaper: the AI says what the
//! picture shows (`background.widgets.clock.cookie.aiStyling`). Blocking.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::ai::{self, Choice, Turn};
use crate::impulse::Options;

/// Sides, marks, hour, minute and second hand, date.
type Style = (u32, [&'static str; 5]);

const STYLES: [(&str, Style); 8] = [
    ("abstract", (9, ["none", "fill", "medium", "dot", "bubble"])),
    ("anime", (7, ["none", "fill", "bold", "dot", "bubble"])),
    (
        "city",
        (23, ["full", "hollow", "thin", "classic", "bubble"]),
    ),
    ("minimalist", (6, ["none", "fill", "bold", "dot", "hide"])),
    (
        "landscape",
        (14, ["full", "hollow", "medium", "classic", "bubble"]),
    ),
    ("plants", (9, ["dots", "fill", "bold", "dot", "border"])),
    (
        "person",
        (14, ["full", "classic", "classic", "classic", "rect"]),
    ),
    (
        "space",
        (23, ["full", "hollow", "thin", "classic", "bubble"]),
    ),
];

fn state(name: &str) -> PathBuf {
    crate::history::state_home().join("koon-shell").join(name)
}

/// The first of the words that the answer has.
fn style(answer: &str) -> Option<Style> {
    let answer = answer.to_lowercase();
    let mut words = answer.split(|c: char| !c.is_alphabetic());
    words
        .find_map(|word| STYLES.iter().find(|(name, _)| *name == word))
        .map(|(_, style)| *style)
}

/// Whether the clock got another style. A wallpaper is asked about once, so
/// what the user changes afterwards stays.
pub fn choose(o: &Options, wallpaper: &Path) -> Result<bool, String> {
    let known = state("clock-styled-for");
    let name = wallpaper.to_string_lossy();
    if std::fs::read_to_string(&known).is_ok_and(|last| last == name) {
        return Ok(false);
    }
    let models = ai::models(o);
    let chosen = Choice::load().model;
    let usable = |model: &&ai::Model| model.key.as_deref().is_none_or(|id| ai::key(id).is_some());
    let first = models.iter().find(|m| m.id == chosen).filter(usable);
    let model = first.or_else(|| models.iter().find(usable));
    let model = model.ok_or("no AI model that may be asked about the wallpaper")?;
    let picture = crate::pictures::read(wallpaper).ok_or("cannot read the wallpaper")?;
    let small = state("wallpaper-small.jpg");
    std::fs::create_dir_all(state("")).map_err(|err| err.to_string())?;
    let saved = picture.thumbnail(256, 256).to_rgb8().save(&small);
    saved.map_err(|err| err.to_string())?;
    let words = STYLES.map(|(name, _)| name).join(", ");
    let ask =
        format!("Which one describes this wallpaper best: {words}? Answer with that word only.");
    let turns = [Turn::user(&ask, Some(small.clone()))];
    let answer = ai::request(model, &turns, "You sort pictures.", 0., "none")
        .and_then(|body| ai::ask(model, &body, |_| true));
    let _ = std::fs::remove_file(small);
    let answer = answer?.text;
    let (sides, parts) = style(&answer).ok_or_else(|| {
        let answer = crate::ui::truncate(&answer, 80);
        format!("no style for the wallpaper: {answer}")
    })?;
    let keys = [
        "dialNumberStyle",
        "hourHandStyle",
        "minuteHandStyle",
        "secondHandStyle",
        "dateStyle",
    ];
    let save = |key: &str, value: Value| {
        let key = format!("background.widgets.clock.cookie.{key}");
        Options::save(&key, value).map_err(|err| format!("{key}: {err}"))
    };
    save("sides", sides.into())?;
    for (key, value) in keys.into_iter().zip(parts) {
        save(key, value.into())?;
    }
    std::fs::write(known, name.as_bytes()).map_err(|err| err.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_gives_a_style_the_options_know() {
        assert_eq!(style("City.\n").map(|s| s.0), Some(23));
        assert_eq!(style("It is a **landscape**").map(|s| s.0), Some(14));
        assert_eq!(style("no idea"), None);
        for (_, (_, [marks, hour, minute, second, date])) in STYLES {
            for (key, value) in [
                ("dialNumberStyle", marks),
                ("hourHandStyle", hour),
                ("minuteHandStyle", minute),
                ("secondHandStyle", second),
                ("dateStyle", date),
            ] {
                let key = format!("background.widgets.clock.cookie.{key}");
                assert!(crate::impulse::parse(&key, value).is_ok(), "{key} {value}");
            }
        }
    }
}
