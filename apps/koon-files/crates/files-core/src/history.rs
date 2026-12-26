use std::path::{Path, PathBuf};

/// Back and forward, as in a web browser.
#[derive(Debug, Clone)]
pub struct History {
    back: Vec<PathBuf>,
    current: PathBuf,
    forward: Vec<PathBuf>,
}

impl History {
    pub fn new(start: PathBuf) -> Self {
        Self { back: Vec::new(), current: start, forward: Vec::new() }
    }

    pub fn current(&self) -> &Path {
        &self.current
    }

    /// Goes to a new location, which ends the forward list. Visiting the
    /// current location again changes nothing.
    pub fn visit(&mut self, path: PathBuf) {
        if path != self.current {
            self.back.push(std::mem::replace(&mut self.current, path));
            self.forward.clear();
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn go_back(&mut self) -> Option<&Path> {
        let path = self.back.pop()?;
        self.forward.push(std::mem::replace(&mut self.current, path));
        Some(&self.current)
    }

    pub fn go_forward(&mut self) -> Option<&Path> {
        let path = self.forward.pop()?;
        self.back.push(std::mem::replace(&mut self.current, path));
        Some(&self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_forward_and_branching() {
        let mut h = History::new("/a".into());
        assert!(!h.can_go_back() && h.go_back().is_none());
        h.visit("/b".into());
        h.visit("/b".into());
        h.visit("/c".into());
        assert_eq!(h.go_back(), Some(Path::new("/b")));
        assert_eq!(h.go_back(), Some(Path::new("/a")));
        assert!(!h.can_go_back() && h.can_go_forward());
        assert_eq!(h.go_forward(), Some(Path::new("/b")));
        h.visit("/d".into());
        assert!(!h.can_go_forward());
        assert_eq!(h.go_back(), Some(Path::new("/b")));
    }
}
