use std::cmp::Ordering;

use crate::entry::{Entry, fold};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    #[default]
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

/// Which entries are shown, and in what order.
#[derive(Debug, Clone, Default)]
pub struct ViewOptions {
    pub sort_by: SortBy,
    pub order: SortOrder,
    pub show_hidden: bool,
    /// Part of the name, ignoring case. Empty shows everything.
    pub filter: String,
}

/// Indices into `entries` of the visible ones, in display order. Folders come
/// first whatever the order. Folders have no size, so sorting by size leaves
/// them sorted by name.
pub fn arrange(entries: &[Entry], options: &ViewOptions) -> Vec<usize> {
    let filter = fold(options.filter.trim());
    let mut shown: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| options.show_hidden || !e.hidden)
        .filter(|(_, e)| filter.is_empty() || e.key.contains(&filter))
        .map(|(i, _)| i)
        .collect();
    shown.sort_by(|&a, &b| compare(&entries[a], &entries[b], options));
    shown
}

fn compare(a: &Entry, b: &Entry, options: &ViewOptions) -> Ordering {
    let by_name = || natural(&a.key, &b.key).then_with(|| a.name.cmp(&b.name));
    let directed = |ordering: Ordering| match options.order {
        SortOrder::Ascending => ordering,
        SortOrder::Descending => ordering.reverse(),
    };
    b.is_dir.cmp(&a.is_dir).then_with(|| match options.sort_by {
        SortBy::Name => directed(by_name()),
        SortBy::Size if a.is_dir => by_name(),
        SortBy::Size => directed(a.size.cmp(&b.size)).then_with(by_name),
        SortBy::Modified => directed(a.modified.cmp(&b.modified)).then_with(by_name),
    })
}

/// Compares runs of digits by value: `file2` before `file10`.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len());
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (na, rest_a) = digits(a);
            let (nb, rest_b) = digits(b);
            // Without leading zeros the longer number is the larger one.
            match na.len().cmp(&nb.len()).then_with(|| na.cmp(nb)) {
                Ordering::Equal => (a, b) = (rest_a, rest_b),
                other => return other,
            }
        } else {
            match x.cmp(&y) {
                Ordering::Equal => (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]),
                other => return other,
            }
        }
    }
}

/// The leading number without its zeros, and the rest.
fn digits(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    (text[..end].trim_start_matches('0'), &text[end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_compare_by_value() {
        assert_eq!(natural("file2", "file10"), Ordering::Less);
        assert_eq!(natural("file010", "file9"), Ordering::Greater);
        assert_eq!(natural("a", "ab"), Ordering::Less);
        assert_eq!(natural("v1.2.10", "v1.2.9"), Ordering::Greater);
        assert_eq!(natural("7", "007"), Ordering::Equal);
    }
}
