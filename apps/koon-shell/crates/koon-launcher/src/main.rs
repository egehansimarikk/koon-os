//! koon-launcher: opens the search, which is in the panel: the overview, or the
//! start menu of the Waffle family.
//!
//! A program of its own, because the `settings.ini` of every account runs it:
//! without arguments it opens or closes the search, and `--query TEXT` opens it
//! with something typed.

use std::process::ExitCode;

use koon_core::ipc;

/// What the panel is told, or nothing if there is nothing to do.
fn message(args: &[String]) -> Option<String> {
    // Older sessions keep one running.
    if args.iter().any(|arg| arg == "--daemon") {
        return None;
    }
    let query = args.iter().position(|arg| arg == "--query");
    let text = query.and_then(|at| args.get(at + 1));
    let text = text.map(|text| text.replace('\n', " "));
    let text = text.filter(|text| !text.trim().is_empty());
    Some(text.map_or_else(|| "start".to_owned(), |text| format!("search {text}")))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(message) = message(&args) else {
        return ExitCode::SUCCESS;
    };
    match ipc::send("panel", &message) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("koon-launcher: koon-panel is not running: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::message;

    #[test]
    fn the_panel_is_told_what_to_open() {
        let told = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            message(&args)
        };
        assert_eq!(told(&[]).as_deref(), Some("start"));
        assert_eq!(told(&["--query", ":"]).as_deref(), Some("search :"));
        assert_eq!(told(&["--query", "a\nb"]).as_deref(), Some("search a b"));
        assert_eq!(told(&["--query", ""]).as_deref(), Some("start"));
        assert_eq!(told(&["--daemon"]), None);
    }
}
