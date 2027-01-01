//! The patterns of `dock.ignoredAppRegexes`: the part of regular expressions
//! that names of apps need. Letters count in either case.
//!
//! `^`, `$`, `.`, `\` before any character, `|` between whole patterns, and
//! `*`, `+` or `?` after a character. A pattern with groups, sets or counts is
//! not understood and matches nothing.

/// One character of a pattern; `None` is any.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    character: Option<char>,
    least: usize,
    many: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Branch {
    from_start: bool,
    to_end: bool,
    pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern(Vec<Branch>);

impl Pattern {
    /// `None` if it is not understood.
    pub fn new(text: &str) -> Option<Self> {
        let mut branches = Vec::new();
        let mut branch = Branch::empty();
        let mut rest = text.chars().peekable();
        while let Some(c) = rest.next() {
            let character = match c {
                '|' => {
                    branches.push(std::mem::replace(&mut branch, Branch::empty()));
                    continue;
                }
                '^' if branch.pieces.is_empty() => {
                    branch.from_start = true;
                    continue;
                }
                '$' if matches!(rest.peek(), None | Some('|')) => {
                    branch.to_end = true;
                    continue;
                }
                '\\' => Some(rest.next().filter(|c| !c.is_alphanumeric())?),
                '.' => None,
                '(' | ')' | '[' | ']' | '{' | '}' | '*' | '+' | '?' | '^' | '$' => return None,
                c => Some(lower(c)),
            };
            let (least, many) = match rest.peek() {
                Some('*') => (0, true),
                Some('+') => (1, true),
                Some('?') => (0, false),
                _ => (1, false),
            };
            if (least, many) != (1, false) {
                rest.next();
            }
            branch.pieces.push(Piece {
                character,
                least,
                many,
            });
        }
        branches.push(branch);
        Some(Self(branches))
    }

    /// Whether it is anywhere in `text`.
    pub fn matches(&self, text: &str) -> bool {
        let text: Vec<char> = text.chars().map(lower).collect();
        self.0.iter().any(|branch| {
            let last = if branch.from_start { 0 } else { text.len() };
            (0..=last).any(|at| branch.follows(&branch.pieces, &text[at..]))
        })
    }
}

impl Branch {
    fn empty() -> Self {
        Self {
            from_start: false,
            to_end: false,
            pieces: Vec::new(),
        }
    }

    fn follows(&self, pieces: &[Piece], text: &[char]) -> bool {
        let Some((piece, rest)) = pieces.split_first() else {
            return !self.to_end || text.is_empty();
        };
        let fits = |c: &&char| piece.character.is_none_or(|own| own == **c);
        let most = if piece.many { text.len() } else { 1 };
        let run = text.iter().take(most).take_while(fits).count();
        (piece.least..=run).any(|n| self.follows(rest, &text[n..]))
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, text: &str) -> bool {
        Pattern::new(pattern).unwrap().matches(text)
    }

    #[test]
    fn finds_names_of_apps() {
        assert!(matches("steam", "com.valvesoftware.Steam"));
        assert!(matches("^steam_app_.*$", "steam_app_2280"));
        assert!(!matches("^steam$", "steam_app_2280"));
        assert!(matches(r"org\.gnome\..+", "org.gnome.Nautilus"));
        assert!(!matches(r"org\.gnome", "orgxgnome"));
        assert!(matches("foo|^kitty$", "kitty"));
        assert!(matches("colou?r", "color"));
        assert!(!matches("a+b", "b"));
        assert!(matches("", "anything"));
    }

    #[test]
    fn says_what_it_does_not_understand() {
        for pattern in ["(a|b)", "[ab]", "a{2}", "*a", r"\w+", "\\"] {
            assert_eq!(Pattern::new(pattern), None, "{pattern}");
        }
    }
}
