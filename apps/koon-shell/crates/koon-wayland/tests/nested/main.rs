//! Runs surfaces in a headless Wayfire of its own, clicks and types into them,
//! and checks what arrives. Needs Wayfire and OpenGL, so it only runs when
//! asked to:
//!
//! ```sh
//! KOON_NESTED_TEST=1 cargo test -p koon-wayland --test nested
//! ```

mod client;
mod compositor;
mod input;

use std::time::Duration;

use compositor::{Client, Compositor};

const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;

type Test = (&'static str, fn(&Compositor));

fn main() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .try_init();
    if let Ok(name) = std::env::var("KOON_NESTED_CLIENT") {
        return client::run(&name);
    }
    if std::env::var_os("KOON_NESTED_TEST").is_none() {
        println!("skipped: set KOON_NESTED_TEST=1 to run it (needs wayfire)");
        return;
    }
    let tests: [Test; 7] = [
        ("a panel gets its size and reserves its space", panel),
        ("a prompt gets the keyboard", prompt),
        (
            "clicks pass through where a surface takes none",
            input_region,
        ),
        ("a surface follows the size of its content", content),
        ("a hidden program sleeps and comes back", hidden),
        ("a new size comes with its picture", resizing),
        ("the session stays locked until it is unlocked", lock),
    ];
    let only = std::env::args().nth(1).filter(|a| !a.starts_with('-'));
    let chosen = |name: &str| {
        only.as_ref()
            .is_none_or(|only| name.contains(only.as_str()))
    };
    // Side by side, each in a compositor of its own.
    let running: Vec<_> = tests
        .into_iter()
        .filter(|(name, _)| chosen(name))
        .map(|(name, test)| (name, std::thread::spawn(move || test(&Compositor::start()))))
        .collect();
    let mut failed = false;
    for (name, test) in running {
        let ok = test.join().is_ok();
        println!("{name}: {}", if ok { "ok" } else { "FAILED" });
        failed |= !ok;
    }
    std::process::exit(i32::from(failed));
}

fn panel(compositor: &Compositor) {
    let mut client = compositor.client("panel");
    client.expect("size 1280x34");
    // The second surface is as high as what the panel leaves free.
    client.expect("rest 200x686");
    let mut input = compositor.input();
    input.click(40, 17, LEFT);
    client.expect("clicked left");
    input.click(40, 17, RIGHT);
    client.expect("clicked right");
    input.wheel(1);
    client.expect("scrolled -60");
    input.wheel(-2);
    client.expect("scrolled 120");
}

fn prompt(compositor: &Compositor) {
    let mut client = compositor.client("prompt");
    client.expect("size 1280x720");
    client.expect("active true");
    let mut input = compositor.input();
    input.text("koon1");
    client.expect("text koon1");
    input.key(input::BACKSPACE);
    client.expect("text koon");
    input.key_with(input::CTRL, input::A);
    input.key_with(input::CTRL, input::C);
    input.key(input::BACKSPACE);
    client.expect("text ");
    input.key_with(input::CTRL, input::V);
    client.expect("text koon");
    // Held keys repeat.
    input.hold(input::A, Duration::from_millis(700));
    client.expect_line(|line| line.strip_prefix("text koon").is_some_and(|t| t.len() > 3));
    input.key(input::ESC);
    client.expect("escape");
    client.ends();
}

fn input_region(compositor: &Compositor) {
    let mut below = compositor.client("panel");
    below.expect("size 1280x34");
    let mut above = compositor.client("region");
    above.expect("size 1280x100");
    let mut input = compositor.input();
    // Only the left half of the upper surface takes clicks.
    input.click(100, 10, LEFT);
    above.expect("clicked");
    input.click(1000, 10, LEFT);
    below.expect("clicked left");
}

fn content(compositor: &Compositor) {
    let mut client = compositor.client("content");
    client.expect("size 300x40");
    client.expect("size 300x120");
    client.expect("size 300x80");
}

fn hidden(compositor: &Compositor) {
    let mut client = compositor.client("hidden");
    client.expect("hidden");
    let before = client.cpu_ticks();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        client.cpu_ticks(),
        before,
        "a hidden program used the processor"
    );
    // Each time it is shown, an animation runs to its end.
    for _ in 0..3 {
        client.signal();
        client.expect("settled");
        client.signal();
        client.expect("hidden");
    }
    client.signal();
    client.expect("settled");
    std::thread::sleep(Duration::from_millis(200));
    let before = client.cpu_ticks();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        client.cpu_ticks() - before <= 1,
        "a still picture used the processor"
    );
}

/// `name(…)` of `object#id.name(…)` in a line of a trace, and the id.
fn message<'a>(line: &'a str, object: &str) -> Option<(&'a str, &'a str)> {
    let (_, rest) = line.split_once(&format!("{object}#"))?;
    let (id, message) = rest.split_once('.')?;
    id.bytes()
        .all(|b| b.is_ascii_digit())
        .then_some((id, message))
}

/// The compositor would stretch the old picture to the new size otherwise.
fn resizing(compositor: &Compositor) {
    let trace = compositor.trace("resizing");
    let (mut attached, mut resized, mut sizes) = (false, false, 0);
    for line in &trace {
        if message(line, "wp_viewport").is_some_and(|(_, m)| m.starts_with("set_destination")) {
            resized = true;
            sizes += 1;
        }
        match message(line, "wl_surface") {
            Some((_, m)) if m.starts_with("attach") => attached = true,
            Some((_, m)) if m.starts_with("commit") => {
                assert!(attached || !resized, "a size without a picture: {line}");
                (attached, resized) = (false, false);
            }
            _ => {}
        }
    }
    assert!(sizes > 10, "{sizes} sizes in {trace:#?}");
}

fn lock(compositor: &Compositor) {
    let mut client = compositor.client("lock");
    // Wayfire may confirm the lock before the first frame.
    client.expect_all(&["size 1280x720", "locked"]);
    let mut second = compositor.client("lock");
    second.expect("finished");
    second.ends();
    // Nothing else gets input or is shown.
    let mut panel = compositor.client("panel");
    let mut input = compositor.input();
    input.click(40, 17, LEFT);
    input.text("no");
    input.key(input::ENTER);
    client.expect("wrong no");
    panel.never("clicked left");
    input.text("yes");
    input.key(input::ENTER);
    client.expect("unlocked");
    client.ends();
    input.click(40, 17, LEFT);
    panel.expect("clicked left");

    // A locker that dies leaves the session locked.
    let mut client = compositor.client("lock");
    client.expect("locked");
    client.kill();
    input.click(40, 17, LEFT);
    panel.never("clicked left");
    // The next one takes over.
    let mut client: Client = compositor.client("lock");
    client.expect("locked");
    input.text("yes");
    input.key(input::ENTER);
    client.expect("unlocked");
}
