use std::any::Any;
use std::cell::{Ref, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use files_core::{Category, Entry, ViewOptions, arrange, format};
use slint::{Model, ModelNotify, ModelTracker};

use crate::selection::Selection;
use crate::ui::{EntryRow, FileIcon};

/// The entries of the current folder as Slint sees them. Rows are made when
/// they are asked for, so only those on screen cost anything.
#[derive(Default)]
pub struct EntryModel {
    inner: RefCell<Inner>,
    notify: ModelNotify,
}

#[derive(Default)]
struct Inner {
    entries: Vec<Entry>,
    /// Indices into `entries`, in display order.
    shown: Vec<usize>,
    selection: Selection,
    renaming: Option<usize>,
    /// Paths on the clipboard that are to be moved.
    cut: HashSet<PathBuf>,
}

impl EntryModel {
    /// Replaces the entries and selects nothing.
    pub fn set_entries(&self, entries: Vec<Entry>, options: &ViewOptions) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.shown = arrange(&entries, options);
            inner.entries = entries;
            inner.selection = Selection::default();
            inner.renaming = None;
        }
        self.notify.reset();
    }

    /// Sorts and filters again. The selection stays on the same items.
    pub fn arrange(&self, options: &ViewOptions) {
        let selected = self.selected_paths();
        {
            let mut inner = self.inner.borrow_mut();
            inner.shown = arrange(&inner.entries, options);
            inner.renaming = None;
        }
        self.inner.borrow_mut().selection = self.rows_of(&selected);
        self.notify.reset();
    }

    /// A selection of the items with these paths, as far as they are shown.
    pub fn rows_of(&self, paths: &[PathBuf]) -> Selection {
        let paths: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
        if paths.is_empty() {
            return Selection::default();
        }
        let inner = self.inner.borrow();
        let rows = inner.shown.iter().enumerate();
        Selection::of(
            rows.filter(|&(_, &i)| paths.contains(inner.entries[i].path.as_path())).map(|(r, _)| r),
        )
    }

    /// Everything in the folder, shown or not.
    pub fn entries(&self) -> Ref<'_, Vec<Entry>> {
        Ref::map(self.inner.borrow(), |inner| &inner.entries)
    }

    pub fn entry(&self, row: usize) -> Option<Entry> {
        let inner = self.inner.borrow();
        inner.shown.get(row).map(|&i| inner.entries[i].clone())
    }

    pub fn selection(&self) -> Selection {
        self.inner.borrow().selection.clone()
    }

    pub fn selected(&self) -> Vec<Entry> {
        let inner = self.inner.borrow();
        let rows = inner.selection.rows().iter();
        rows.filter_map(|&row| Some(inner.entries[*inner.shown.get(row)?].clone())).collect()
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected().into_iter().map(|e| e.path).collect()
    }

    pub fn select(&self, selection: Selection) {
        let old = std::mem::replace(&mut self.inner.borrow_mut().selection, selection.clone());
        let mut changed: HashSet<usize> =
            old.rows().symmetric_difference(selection.rows()).copied().collect();
        if old.cursor() != selection.cursor() {
            changed.extend(old.cursor().into_iter().chain(selection.cursor()));
        }
        self.rows_changed(changed);
    }

    pub fn set_renaming(&self, row: Option<usize>) {
        let old = std::mem::replace(&mut self.inner.borrow_mut().renaming, row);
        self.rows_changed(old.into_iter().chain(row));
    }

    pub fn renaming(&self) -> Option<usize> {
        self.inner.borrow().renaming
    }

    /// Dims the items that are about to be moved.
    pub fn set_cut(&self, paths: &[PathBuf]) {
        let new: HashSet<PathBuf> = paths.iter().cloned().collect();
        let old = std::mem::replace(&mut self.inner.borrow_mut().cut, new.clone());
        let changed: Vec<usize> = {
            let inner = self.inner.borrow();
            let rows = inner.shown.iter().enumerate();
            rows.filter(|&(_, &i)| {
                let path = &inner.entries[i].path;
                old.contains(path) != new.contains(path)
            })
            .map(|(row, _)| row)
            .collect()
        };
        self.rows_changed(changed);
    }

    /// Must not be called while `inner` is borrowed: Slint may read rows.
    fn rows_changed(&self, rows: impl IntoIterator<Item = usize>) {
        let len = self.row_count();
        for row in rows {
            if row < len {
                self.notify.row_changed(row);
            }
        }
    }
}

impl Model for EntryModel {
    type Data = EntryRow;

    fn row_count(&self) -> usize {
        self.inner.borrow().shown.len()
    }

    fn row_data(&self, row: usize) -> Option<EntryRow> {
        let inner = self.inner.borrow();
        let entry = &inner.entries[*inner.shown.get(row)?];
        Some(EntryRow {
            name: entry.name.as_str().into(),
            modified: entry.modified.map(format::modified).unwrap_or_default().into(),
            size: if entry.is_dir { String::new() } else { format::size(entry.size) }.into(),
            kind: entry.type_label().into(),
            icon: icon(entry.category),
            link: entry.is_symlink,
            selected: inner.selection.contains(row),
            current: inner.selection.cursor() == Some(row),
            dimmed: entry.hidden || inner.cut.contains(&entry.path),
            renaming: inner.renaming == Some(row),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn icon(category: Category) -> FileIcon {
    match category {
        Category::Folder => FileIcon::Folder,
        Category::Image => FileIcon::Image,
        Category::Video => FileIcon::Video,
        Category::Audio => FileIcon::Audio,
        Category::Document => FileIcon::Document,
        Category::Text => FileIcon::Text,
        Category::Code => FileIcon::Code,
        Category::Archive => FileIcon::Archive,
        Category::Font => FileIcon::Font,
        Category::Application => FileIcon::Application,
        Category::BrokenLink => FileIcon::Broken,
        Category::Other => FileIcon::Other,
    }
}
