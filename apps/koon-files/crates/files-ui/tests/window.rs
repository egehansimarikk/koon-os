// Helpers outside of #[test] functions may panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use files_ui::{Config, Menu, Pane, ViewConfig};
use i_slint_backend_testing as testing;
use slint::platform::{Key, PointerEventButton};
use slint::{ComponentHandle, LogicalPosition, Model};

mod common;
use common::Window;

/// docs/ (with inner.txt), pics/, a.txt, b.png, .hidden
fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    // Without links in it, so that paths can be compared.
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("docs")).unwrap();
    fs::create_dir(root.join("pics")).unwrap();
    fs::write(root.join("docs/inner.txt"), "inner").unwrap();
    fs::write(root.join("a.txt"), "aaa").unwrap();
    fs::write(root.join("b.png"), vec![0; 2000]).unwrap();
    fs::write(root.join(".hidden"), "").unwrap();
    (dir, root)
}

#[test]
fn shows_a_folder_and_navigates() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    assert_eq!(w.names(), ["docs", "pics", "a.txt", "b.png"]);
    assert_eq!(w.state().get_status_items(), "4 items, 1 hidden");
    assert!(w.state().get_status_space().contains(" free of "));

    w.double_click("docs");
    assert_eq!((w.path(), w.names()), (root.join("docs"), vec!["inner.txt".into()]));
    w.press(Key::Backspace);
    assert_eq!(w.path(), root);
    // Where we came from is selected.
    assert_eq!(w.selected(), ["docs"]);
    w.press(Key::Return);
    assert_eq!(w.path(), root.join("docs"));
    w.chord(&[Key::Alt], Key::LeftArrow);
    assert_eq!(w.path(), root);
    w.chord(&[Key::Alt], Key::RightArrow);
    assert_eq!(w.path(), root.join("docs"));
    w.chord(&[Key::Alt], Key::UpArrow);
    assert_eq!(w.path(), root);
    w.click("Back");
    assert_eq!(w.path(), root.join("docs"));
    // The crumb of the parent folder.
    w.click(root.file_name().unwrap().to_str().unwrap());
    assert_eq!(w.path(), root);
}

#[test]
fn selects_with_mouse_and_keyboard() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.click("a.txt");
    assert_eq!(w.selected(), ["a.txt"]);
    assert_eq!(w.state().get_status_selection(), "1 selected, 3 B");
    w.press(Key::DownArrow);
    assert_eq!(w.selected(), ["b.png"]);
    w.chord(&[Key::Shift], Key::UpArrow);
    assert_eq!(w.selected(), ["a.txt", "b.png"]);
    assert_eq!(w.state().get_status_selection(), "2 selected, 2.0 kB");
    w.chord(&[Key::Control], 'a');
    assert_eq!(w.selected().len(), 4);
    w.press(Key::Escape);
    assert!(w.selected().is_empty());
    w.chord(&[Key::Control], 'a');
    // Empty space below the rows.
    w.click_at(LogicalPosition::new(600.0, 560.0), PointerEventButton::Left);
    assert!(w.selected().is_empty());
}

#[test]
fn copies_cuts_and_pastes() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.click("a.txt");
    w.chord(&[Key::Control], 'c');
    w.double_click("docs");
    w.chord(&[Key::Control], 'v');
    w.wait_for("the copy", || w.names().len() == 2);
    assert_eq!(w.names(), ["a.txt", "inner.txt"]);
    assert_eq!(w.selected(), ["a.txt"]);
    // Pasting where it is already asks first.
    w.chord(&[Key::Control], 'v');
    w.wait_for("the question", || w.state().get_conflict());
    assert_eq!(w.state().get_conflict_title(), "“a.txt” already exists");
    w.click("Keep Both");
    w.wait_for("the second copy", || w.names().len() == 3);
    assert_eq!(w.names(), ["a (1).txt", "a.txt", "inner.txt"]);

    // Cut is dimmed, and can be pasted once.
    w.click("inner.txt");
    w.chord(&[Key::Control], 'x');
    assert!(w.rows()[2].dimmed && !w.rows()[1].dimmed);
    w.press(Key::Backspace);
    w.chord(&[Key::Control], 'v');
    w.wait_for("the move", || w.names().contains(&"inner.txt".into()));
    assert!(!root.join("docs/inner.txt").exists());
    assert!(!w.state().get_can_paste());

    // Escape answers the question with “do nothing”.
    w.click("a.txt");
    w.chord(&[Key::Control], 'c');
    w.double_click("docs");
    w.chord(&[Key::Control], 'v');
    w.wait_for("the question", || w.state().get_conflict());
    w.press(Key::Escape);
    assert!(!w.state().get_conflict());
    assert_eq!(w.names().len(), 2);
}

#[test]
fn renames_in_place() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.click("a.txt");
    w.press(Key::F2);
    assert!(w.rows()[2].renaming);
    // The stem is selected, so typing keeps the extension.
    w.type_text("note");
    w.press(Key::Return);
    w.wait_for("the rename", || root.join("note.txt").exists());
    w.wait_for("the list", || w.names().contains(&"note.txt".into()));
    assert_eq!(w.selected(), ["note.txt"]);
    assert!(!w.rows().iter().any(|r| r.renaming));

    w.press(Key::F2);
    w.type_text("never");
    w.press(Key::Escape);
    assert!(!w.rows().iter().any(|r| r.renaming));
    assert!(root.join("note.txt").exists());
    // The keys go to the list again.
    w.press(Key::UpArrow);
    assert_eq!(w.selected(), ["b.png"]);

    // A name that can't be used keeps the field open.
    w.press(Key::F2);
    w.type_text("x/y");
    w.press(Key::Return);
    assert!(w.state().get_notice().contains('/'));
    assert!(w.rows().iter().any(|r| r.renaming));
    // Delete in the field is not Delete on the file.
    w.press(Key::End);
    w.press(Key::Delete);
    assert!(root.join("b.png").exists());
    w.press(Key::Escape);

    // An existing name is refused.
    w.press(Key::F2);
    w.type_text("note.txt");
    w.press(Key::Delete);
    w.press(Key::Delete);
    w.press(Key::Delete);
    w.press(Key::Delete);
    w.press(Key::Return);
    w.wait_for("the refusal", || w.state().get_notice().contains("already exists"));
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "aaa");
}

#[test]
fn creates_a_folder_and_names_it() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.chord(&[Key::Control, Key::Shift], 'N');
    w.wait_for("the folder", || w.rows().iter().any(|r| r.renaming));
    w.type_text("Projects");
    w.press(Key::Return);
    w.wait_for("the name", || w.names().contains(&"Projects".into()));
    assert!(root.join("Projects").is_dir() && !root.join("New Folder").exists());
}

#[test]
fn filters_sorts_and_toggles() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.chord(&[Key::Control], 'h');
    assert!(w.names().contains(&".hidden".into()));
    assert!(w.rows().iter().any(|r| r.name == ".hidden" && r.dimmed));
    w.click("Hide hidden files");
    assert_eq!(w.names().len(), 4);

    w.chord(&[Key::Control], 'f');
    w.type_text("PI");
    assert_eq!(w.names(), ["pics"]);
    assert_eq!(w.state().get_status_items(), "1 of 4 items, 1 hidden");
    // Backspace edits the text; it does not leave the folder.
    w.press(Key::Backspace);
    w.press(Key::Backspace);
    w.press(Key::Backspace);
    assert_eq!((w.path(), w.names().len()), (root.clone(), 4));
    w.type_text("zzz");
    assert_eq!(w.state().get_pane(), Pane::NoMatch);
    w.press(Key::Escape);
    assert_eq!((w.state().get_pane(), w.names().len()), (Pane::Items, 4));

    w.click("Sort");
    assert_eq!(w.state().get_menu(), Menu::Sort);
    w.click("Size");
    w.click("Sort");
    w.click("Descending");
    assert_eq!(w.names(), ["docs", "pics", "b.png", "a.txt"]);
    assert_eq!(w.state().get_menu(), Menu::None);
}

#[test]
fn edits_the_path() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.chord(&[Key::Control], 'l');
    w.type_text("docs/");
    w.press(Key::Return);
    assert_eq!(w.path(), root.join("docs"));
    assert!(!w.state().get_path_editing());
    // A file is shown in its folder.
    w.chord(&[Key::Control], 'l');
    w.type_text("../b.png");
    w.press(Key::Return);
    assert_eq!(w.selected(), ["b.png"]);
    // A wrong path keeps the field, and Escape leaves it.
    let before = w.path();
    w.chord(&[Key::Control], 'l');
    w.type_text("nope");
    w.press(Key::Return);
    assert!(w.state().get_notice().contains("nope") && w.state().get_path_editing());
    w.press(Key::Escape);
    assert_eq!((w.path(), w.state().get_path_editing()), (before, false));
}

#[test]
fn the_context_menu() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.right_click("a.txt");
    assert_eq!((w.state().get_menu(), w.selected()), (Menu::Context, vec!["a.txt".into()]));
    assert!(w.state().get_can_rename() && !w.state().get_can_paste());
    w.press(Key::Escape);
    assert_eq!((w.state().get_menu(), w.selected().len()), (Menu::None, 1));

    // On one of several selected items it is for all of them.
    w.chord(&[Key::Control], 'a');
    w.right_click("a.txt");
    assert_eq!(w.selected().len(), 4);
    assert!(!w.state().get_can_rename());
    w.click("Copy");
    assert!(w.state().get_can_paste() && w.state().get_menu() == Menu::None);

    // While it is open, keys don't reach the files.
    w.right_click("a.txt");
    w.press(Key::Delete);
    assert!(root.join("a.txt").exists() && w.state().get_menu() == Menu::None);

    // On the background there is nothing to cut, but a folder to create.
    w.click_at(LogicalPosition::new(600.0, 560.0), PointerEventButton::Right);
    assert!(w.selected().is_empty());
    assert!(!w.state().get_can_cut() && !w.state().get_can_open());
    w.click("New Folder");
    w.wait_for("the folder", || root.join("New Folder").exists());

    // A click beside the menu only closes it.
    w.press(Key::Escape);
    w.right_click("a.txt");
    w.click_at(LogicalPosition::new(1000.0, 600.0), PointerEventButton::Left);
    assert_eq!((w.state().get_menu(), w.selected()), (Menu::None, vec!["a.txt".into()]));
}

#[test]
fn the_grid() {
    let (_dir, root) = fixture();
    let config =
        Config { view: ViewConfig { grid: true, ..ViewConfig::default() }, ..Config::default() };
    let w = Window::with_config(&root, &config);
    w.press(Key::RightArrow);
    w.press(Key::RightArrow);
    assert_eq!(w.selected(), ["pics"]);
    w.click("b.png");
    assert_eq!(w.selected(), ["b.png"]);
    w.press(Key::F2);
    w.type_text("c");
    w.press(Key::Return);
    w.wait_for("the rename", || w.names().contains(&"c.png".into()));
    w.double_click("docs");
    assert_eq!(w.names(), ["inner.txt"]);
    w.chord(&[Key::Control], '1');
    assert!(!w.state().get_grid());
    w.click("Grid");
    assert!(w.state().get_grid());
}

#[test]
fn a_long_list_creates_only_visible_rows_and_follows_the_cursor() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..3000 {
        fs::write(dir.path().join(format!("f{i}")), "").unwrap();
    }
    for grid in [false, true] {
        let config =
            Config { view: ViewConfig { grid, ..ViewConfig::default() }, ..Config::default() };
        let dir = dir.path().to_owned();
        // The testing backend is set up once per thread.
        std::thread::spawn(move || {
            let w = Window::with_config(&dir, &config);
            assert_eq!(w.names().len(), 3000);
            assert!(w.find("f0").is_some() && w.find("f2999").is_none());
            w.press(Key::End);
            w.tick();
            assert_eq!(w.selected(), ["f2999"]);
            assert!(w.find("f2999").is_some(), "grid: {grid}");
            assert!(w.find("f0").is_none());
        })
        .join()
        .unwrap();
    }
}

#[test]
fn a_reload_keeps_the_scroll_position() {
    let dir = tempfile::tempdir().unwrap();
    let file = |i: usize| dir.path().join(format!("f{i}"));
    for i in 0..500 {
        fs::write(file(i), "").unwrap();
    }
    let w = Window::open(dir.path());
    w.press(Key::End);
    w.press(Key::Escape);
    assert!(w.selected().is_empty());
    w.press(Key::F5);
    w.tick();
    assert!(w.find("f499").is_some() && w.find("f0").is_none());
    // Hardly anything is left: the list must not stay scrolled past its end.
    for i in 3..500 {
        fs::remove_file(file(i)).unwrap();
    }
    w.press(Key::F5);
    w.tick();
    assert!(w.find("f0").is_some() && w.find("f2").is_some());
}

#[test]
fn a_job_that_ends_during_a_rename_shows_up_after_it() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.click("a.txt");
    w.press(Key::F2);
    let request =
        files_core::JobRequest::CreateFolder { parent: root.clone(), name: "made".into() };
    let (_job, events) = files_core::spawn_job(request).unwrap();
    for event in events {
        w.app.borrow_mut().update(files_ui::Message::Job { id: 99, event });
    }
    w.settle();
    assert!(w.rows().iter().any(|r| r.renaming) && !w.names().contains(&"made".into()));
    w.press(Key::Escape);
    assert!(w.names().contains(&"made".into()));
    assert_eq!(w.selected(), ["a.txt"]);
}

#[test]
fn folders_that_cannot_be_shown() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.double_click("pics");
    assert_eq!(w.state().get_pane(), Pane::Empty);
    assert!(w.state().get_can_create());

    let locked = root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&locked).is_err() {
        w.press(Key::Backspace);
        w.double_click("locked");
        assert_eq!(w.state().get_pane(), Pane::Denied);
        assert!(!w.state().get_can_create() && !w.state().get_can_paste());
        assert_eq!(w.state().get_status_items(), "");
        w.click("Go to Parent Folder");
        assert_eq!((w.path(), w.state().get_pane()), (root.clone(), Pane::Items));
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();

    // Deleted by somebody else while we are in it.
    w.double_click("locked");
    fs::remove_dir(&locked).unwrap();
    w.press(Key::F5);
    assert_eq!(w.state().get_pane(), Pane::Missing);
}

#[test]
fn a_job_has_a_card_that_cancels_it() {
    // On tmpfs there are no reflinks, so the copy takes a while. The source is
    // sparse and takes no memory.
    let shm = tempfile::tempdir_in("/dev/shm").unwrap();
    let to = shm.path().join("to");
    fs::create_dir(&to).unwrap();
    fs::File::create(shm.path().join("big.bin")).unwrap().set_len(8 << 30).unwrap();
    let w = Window::open(shm.path());
    w.click("big.bin");
    w.chord(&[Key::Control], 'c');
    w.double_click("to");
    let v = slint::SharedString::from('v');
    w.state().invoke_key(v, true, false, false, false);
    let files = || fs::read_dir(&to).unwrap().count();
    w.pump_until("the start", || files() == 1);
    // What the timer does after a quarter of a second.
    w.app.borrow_mut().update(files_ui::Message::ShowJob { id: 1 });
    let job = w.state().get_jobs().row_data(0).unwrap();
    assert_eq!(job.title, "Copying 1 item");
    // Closing the window takes two tries now.
    assert!(!w.app.borrow_mut().may_close() && w.app.borrow_mut().may_close());
    w.find("Cancel").unwrap().invoke_accessible_default_action();
    w.pump_until("the end", || w.state().get_jobs().row_count() == 0);
    assert_eq!(files(), 0);
    w.settle();
    assert!(w.names().is_empty() && w.state().get_pane() == Pane::Empty);
    assert!(w.app.borrow_mut().may_close());
}

#[test]
fn notices_disappear() {
    let (_dir, root) = fixture();
    std::os::unix::fs::symlink("nowhere", root.join("broken")).unwrap();
    let w = Window::open(&root);
    w.double_click("broken");
    assert!(w.state().get_notice().contains("no longer exists"));
    testing::mock_elapsed_time(Duration::from_secs(9));
    w.tick();
    assert_eq!(w.state().get_notice(), "");
    w.double_click("broken");
    w.click("Dismiss");
    assert_eq!(w.state().get_notice(), "");
    w.ui.hide().unwrap();
}

#[test]
fn colours_come_from_the_shared_palette_and_the_settings() {
    use files_ui::{Look, Theme};
    use koon_theme::{Accent, Mode, Palette, ThemeFile};
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    let theme = w.ui.global::<Theme>();
    // Without a call it is the look without a wallpaper.
    assert_eq!(theme.get_primary(), Palette::default().dark.primary);

    let green = ThemeFile { seed: "#22c55e".parse().ok(), ..ThemeFile::default() };
    let mut look = Config::default().theme;
    look.apply(&w.ui, &green);
    assert_eq!(theme.get_primary(), green.palette().dark.primary);
    assert_eq!(w.ui.global::<Look>().get_folder(), theme.get_primary());
    let light = ThemeFile { mode: Some(Mode::Light), ..green.clone() };
    look.apply(&w.ui, &light);
    assert_eq!(theme.get_surface(), green.palette().light.surface);

    look.accent = Accent::Rose;
    let folder = slint::Color::from_rgb_u8(1, 2, 3);
    look.folder = Some(folder);
    look.apply(&w.ui, &green);
    assert_eq!(theme.get_primary(), Accent::Rose.palette(&green).dark.primary);
    assert_eq!(w.ui.global::<Look>().get_folder(), folder);
}

/// Every shared button can be reached with Tab; the files have the keys again
/// after Escape.
#[test]
fn escape_returns_the_keyboard_to_the_files() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.click("a.txt");
    w.press(Key::Tab);
    // The keys of the files do nothing while a button has the keyboard.
    w.press(Key::Delete);
    assert!(root.join("a.txt").exists());
    w.press(Key::Escape);
    w.click("a.txt");
    w.press(Key::DownArrow);
    assert_eq!(w.selected(), ["b.png"]);
}

#[test]
fn the_filter_can_be_emptied_with_its_button() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    assert!(w.find("Clear filter").is_none());
    w.chord(&[Key::Control], 'f');
    w.type_text("pi");
    assert_eq!(w.names(), ["pics"]);
    w.tick();
    w.click("Clear filter");
    assert_eq!((w.state().get_filter().as_str(), w.names().len()), ("", 4));
}

#[test]
fn the_toolbar_fits_the_smallest_window() {
    let (_dir, root) = fixture();
    let w = Window::open(&root);
    w.ui.window().set_size(slint::LogicalSize::new(760.0, 460.0));
    w.tick();
    let last = w.find("Grid").unwrap();
    assert!(last.absolute_position().x + last.size().width <= 752.0);
}
