//! Slint list models that change in place, so rows keep their state and only
//! what differs is drawn again.

use std::rc::Rc;

use koon_i18n::Lang;
use koon_sys::{LogBuffer, LogStream};
use slint::{Model, ModelRc, VecModel};

use crate::Kind;

/// Makes `model` equal to `rows`, touching only the rows that differ.
pub fn sync_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (index, row) in rows.into_iter().enumerate() {
        match model.row_data(index) {
            Some(current) if current == row => {}
            Some(_) => model.set_row_data(index, row),
            None => model.push(row),
        }
    }
}

/// [`sync_model`] for rows that `key` tells apart: a row keeps its state, such
/// as the cursor in a field, when others before it come and go.
pub fn sync_keyed<T, K>(model: &VecModel<T>, rows: Vec<T>, key: impl Fn(&T) -> K)
where
    T: Clone + PartialEq + 'static,
    K: PartialEq,
{
    let count = rows.len();
    for (index, row) in rows.into_iter().enumerate() {
        let wanted = key(&row);
        let is_row = |i: &usize| model.row_data(*i).is_some_and(|r| key(&r) == wanted);
        let Some(at) = (index..model.row_count()).find(is_row) else {
            model.insert(index, row);
            continue;
        };
        for _ in index..at {
            model.remove(index);
        }
        if model.row_data(index).as_ref() != Some(&row) {
            model.set_row_data(index, row);
        }
    }
    while model.row_count() > count {
        model.remove(model.row_count() - 1);
    }
}

/// The visible tail of a [`LogBuffer`] as a model of `T` rows.
pub struct LogModel<T: 'static> {
    rows: Rc<VecModel<T>>,
    /// Number of the first shown line and one past the last, counted since
    /// the buffer was last cleared.
    shown: std::cell::Cell<(usize, usize)>,
}

impl<T: Clone + 'static> Default for LogModel<T> {
    fn default() -> Self {
        Self { rows: Rc::new(VecModel::default()), shown: std::cell::Cell::new((0, 0)) }
    }
}

impl<T: Clone + 'static> LogModel<T> {
    pub fn model(&self) -> ModelRc<T> {
        self.rows.clone().into()
    }

    /// Adds the new lines of `log` and removes those that scrolled out. A
    /// closed drawer shows nothing, so it costs nothing.
    pub fn sync(&self, log: &LogBuffer, open: bool, row: impl Fn(&str, Kind) -> T) {
        let end = if open { log.dropped() + log.len() } else { 0 };
        let start = if open { log.hidden() } else { 0 };
        let (old_start, old_end) = self.shown.get();
        if (start, end) == (old_start, old_end) {
            return;
        }
        let continues = start >= old_start && start <= old_end && end >= old_end;
        let from = if continues {
            for _ in old_start..start {
                self.rows.remove(0);
            }
            old_end
        } else {
            self.rows.set_vec(Vec::new());
            start
        };
        for line in log.lines().skip(from - log.dropped().min(from)).take(end - from) {
            let kind = match line.stream {
                LogStream::Stdout => Kind::Idle,
                LogStream::Stderr => Kind::Err,
                LogStream::Info => Kind::Info,
            };
            self.rows.push(row(&line.text, kind));
        }
        self.shown.set((start, end));
    }
}

/// The texts around the lines of a log.
pub struct LogTexts {
    /// How much there is; the label of the button that opens it.
    pub summary: String,
    /// How many lines of an open log are not shown.
    pub hidden: String,
    pub last: String,
}

impl LogTexts {
    pub fn new(log: &LogBuffer, open: bool, lang: Lang) -> Self {
        let summary = match log.len() {
            0 => lang.t("hub.log.output").to_owned(),
            n => lang.plural("hub.log.output_lines", n as u64, &[]),
        };
        let hidden = if log.hidden() > 0 && open {
            lang.plural("hub.log.hidden_lines", log.hidden() as u64, &[])
        } else {
            String::new()
        };
        let last = log.last().map(|line| line.text.clone()).unwrap_or_default();
        Self { summary, hidden, last }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<T: Clone + 'static>(model: &VecModel<T>) -> Vec<T> {
        model.iter().collect()
    }

    #[test]
    fn sync_grows_shrinks_and_replaces() {
        let model = VecModel::from(vec![1, 2, 3]);
        sync_model(&model, vec![1, 9]);
        assert_eq!(rows(&model), [1, 9]);
        sync_model(&model, vec![1, 9, 4, 5]);
        assert_eq!(rows(&model), [1, 9, 4, 5]);
    }

    #[test]
    fn keyed_rows_stay_when_others_come_and_go() {
        #[derive(Default)]
        struct Changes(std::cell::RefCell<Vec<String>>);
        impl slint::private_unstable_api::re_exports::ModelChangeListener for Changes {
            fn row_changed(self: std::pin::Pin<&Self>, row: usize) {
                self.0.borrow_mut().push(format!("change {row}"));
            }
            fn row_added(self: std::pin::Pin<&Self>, row: usize, _: usize) {
                self.0.borrow_mut().push(format!("add {row}"));
            }
            fn row_removed(self: std::pin::Pin<&Self>, row: usize, _: usize) {
                self.0.borrow_mut().push(format!("remove {row}"));
            }
            fn reset(self: std::pin::Pin<&Self>) {
                self.0.borrow_mut().push("reset".into());
            }
        }

        let model = VecModel::from(vec![("a", 1), ("b", 2), ("c", 3)]);
        let changes = Box::pin(slint::private_unstable_api::re_exports::ModelChangeListenerContainer::<
            Changes,
        >::default());
        model.model_tracker().attach_peer(changes.as_ref().model_peer());
        let sync = |rows: &[(&'static str, i32)], expected: &[&str]| {
            sync_keyed(&model, rows.to_vec(), |r| r.0);
            assert_eq!(super::tests::rows(&model), rows);
            assert_eq!(changes.as_ref().get().0.take(), expected);
        };
        sync(&[("new", 0), ("a", 1), ("b", 2), ("c", 3)], &["add 0"]);
        sync(&[("a", 1), ("b", 7), ("c", 3)], &["remove 0", "change 1"]);
        sync(&[("c", 3), ("a", 1)], &["remove 0", "remove 0", "add 1"]);
        sync(&[], &["remove 1", "remove 0"]);
    }

    #[test]
    fn log_follows_the_visible_tail() {
        let mut log = LogBuffer::default();
        let model = LogModel::<String>::default();
        let sync = |log: &LogBuffer, open| model.sync(log, open, |text, _| text.to_owned());
        log.info("first");
        sync(&log, false);
        assert!(rows(&model.rows).is_empty());
        sync(&log, true);
        assert_eq!(rows(&model.rows), ["first"]);

        // Beyond both the visible part and the buffer's capacity.
        for i in 0..LogBuffer::DEFAULT_CAPACITY + 50 {
            log.info(format!("{i}"));
            if i % 7 == 0 {
                sync(&log, true);
            }
        }
        sync(&log, true);
        let shown = rows(&model.rows);
        assert_eq!(shown.len(), LogBuffer::VISIBLE_LINES);
        assert_eq!(shown.last(), Some(&(LogBuffer::DEFAULT_CAPACITY + 49).to_string()));
        assert_eq!(shown[0], (LogBuffer::DEFAULT_CAPACITY + 50 - LogBuffer::VISIBLE_LINES).to_string());

        log.clear();
        log.info("again");
        sync(&log, true);
        assert_eq!(rows(&model.rows), ["again"]);
    }
}
