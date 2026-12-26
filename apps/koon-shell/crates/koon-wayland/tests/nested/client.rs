//! The programs under test. Each prints what happens to it.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::rc::Rc;

use koon_wayland::{
    Anchor, InputRegion, KeyboardInteractivity, Layer, LayerOptions, Length, LockUpdate, Rect,
    Shell,
};
use slint::{ComponentHandle, Timer, TimerMode};

slint::slint! {
    #[edition = "1.19"]
    export component Bar inherits Window {
        in property <string> label;
        out property <string> size: Math.round(root.width / 1px) + "x" + Math.round(root.height / 1px);
        callback clicked(string);
        callback scrolled(int);
        callback resized(string);
        background: #202020;
        changed size => { root.resized(root.size); }
        Text { text: root.label; color: white; }
        TouchArea {
            pointer-event(event) => {
                if (event.kind == PointerEventKind.down) {
                    root.clicked(event.button == PointerEventButton.left ? "left" : "right");
                }
            }
            scroll-event(event) => {
                root.scrolled(event.delta-y / 1px);
                accept
            }
        }
    }

    export component Prompt inherits Window {
        in property <bool> password;
        out property <string> size: Math.round(root.width / 1px) + "x" + Math.round(root.height / 1px);
        callback edited(string);
        callback accepted(string);
        callback escape();
        callback resized(string);
        public function clear() { input.text = ""; }
        background: #101010c0;
        forward-focus: input;
        changed size => { root.resized(root.size); }
        Rectangle {
            width: 300px;
            height: 40px;
            background: #303030;
            input := TextInput {
                color: white;
                input-type: root.password ? InputType.password : InputType.text;
                edited => { root.edited(self.text); }
                accepted => { root.accepted(self.text); }
                key-pressed(event) => {
                    if (event.text == Key.Escape) {
                        root.escape();
                        return accept;
                    }
                    reject
                }
            }
        }
    }

    export component Growing inherits Window {
        in property <length> rows: 40px;
        out property <string> size: Math.round(root.width / 1px) + "x" + Math.round(root.height / 1px);
        callback resized(string);
        changed size => { root.resized(root.size); }
        preferred-width: 300px;
        preferred-height: root.rows;
        background: green;
    }

    export component Moving inherits Window {
        in property <bool> open;
        out property <bool> settled: box.x == 150px;
        callback rest();
        changed settled => { if (root.settled) { root.rest(); } }
        preferred-width: 200px;
        preferred-height: 200px;
        box := Rectangle {
            x: root.open ? 150px : 0px;
            width: 50px;
            height: 50px;
            background: red;
            // Closing is instant, so that every opening moves the box.
            animate x { duration: root.open ? 200ms : 0ms; }
        }
    }
}

fn say(line: impl std::fmt::Display) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

fn quit() {
    slint::quit_event_loop().unwrap();
}

pub fn run(name: &str) {
    let shell = Shell::connect().unwrap();
    match name {
        "panel" => panel(&shell),
        "prompt" => prompt(&shell),
        "region" => region(&shell),
        "content" => content(&shell),
        "hidden" => hidden(&shell),
        "lock" => lock(&shell),
        "resizing" => resizing(&shell),
        other => panic!("no client {other}"),
    }
}

fn panel(shell: &Shell) {
    let bar = LayerOptions {
        anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
        width: Length::Fill,
        height: Length::Px(34),
        exclusive_zone: 34,
        ..LayerOptions::new("test-panel")
    };
    let bar = shell.layer(bar, Bar::new).unwrap();
    bar.set_label("panel".into());
    bar.on_clicked(|button| say(format!("clicked {button}")));
    bar.on_scrolled(|delta| say(format!("scrolled {delta}")));
    bar.show().unwrap();
    let rest = LayerOptions {
        anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT,
        width: Length::Px(200),
        height: Length::Fill,
        ..LayerOptions::new("test-rest")
    };
    let rest = shell.layer(rest, Bar::new).unwrap();
    bar.on_resized(|size| say(format!("size {size}")));
    rest.on_resized(|size| say(format!("rest {size}")));
    // The compositor places the second surface when the first has its zone.
    let show = Timer::default();
    show.start(
        TimerMode::SingleShot,
        std::time::Duration::from_millis(100),
        {
            let rest = rest.as_weak();
            move || rest.unwrap().show().unwrap()
        },
    );
    shell.run().unwrap();
}

fn prompt(shell: &Shell) {
    let prompt = shell
        .layer(LayerOptions::overlay("test-prompt"), Prompt::new)
        .unwrap();
    prompt.on_resized(|size| {
        say(format!("size {size}"));
        say("active true");
    });
    prompt.on_edited(|text| say(format!("text {text}")));
    prompt.on_escape(|| {
        say("escape");
        quit();
    });
    prompt.show().unwrap();
    shell.run().unwrap();
}

fn region(shell: &Shell) {
    let options = LayerOptions {
        layer: Layer::Overlay,
        anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
        width: Length::Fill,
        height: Length::Px(100),
        exclusive_zone: -1,
        input: InputRegion::Only(vec![Rect {
            x: 0,
            y: 0,
            width: 640,
            height: 100,
        }]),
        ..LayerOptions::new("test-region")
    };
    let bar = shell.layer(options, Bar::new).unwrap();
    bar.on_resized(|size| say(format!("size {size}")));
    bar.on_clicked(|_| say("clicked"));
    bar.show().unwrap();
    shell.run().unwrap();
}

fn content(shell: &Shell) {
    let options = LayerOptions {
        anchor: Anchor::TOP | Anchor::RIGHT,
        keyboard: KeyboardInteractivity::OnDemand,
        ..LayerOptions::new("test-content")
    };
    let window = Rc::new(shell.layer(options, Growing::new).unwrap());
    let step = Rc::new(Cell::new(0));
    let weak = Rc::downgrade(&window);
    window.on_resized(move |size| {
        say(format!("size {size}"));
        let sizes = [120.0, 80.0];
        if let (Some(rows), Some(window)) = (sizes.get(step.get()), weak.upgrade()) {
            step.set(step.get() + 1);
            window.set_rows(*rows);
        }
    });
    window.show().unwrap();
    shell.run().unwrap();
}

fn hidden(shell: &Shell) {
    let window = shell
        .layer(LayerOptions::new("test-hidden"), Moving::new)
        .unwrap();
    window.on_rest(|| say("settled"));
    let weak = window.as_weak();
    // A line on standard input shows or hides the window.
    std::thread::spawn(move || {
        let mut shown = false;
        for _ in std::io::stdin().lines() {
            shown = !shown;
            let toggle = move |window: Moving| {
                if shown {
                    window.show().unwrap();
                    window.set_open(true);
                } else {
                    window.hide().unwrap();
                    window.set_open(false);
                    say("hidden");
                }
            };
            weak.upgrade_in_event_loop(toggle).unwrap();
        }
    });
    say("hidden");
    shell.run().unwrap();
}

/// Changes its size again and again while something moves on it.
fn resizing(shell: &Shell) {
    let options = LayerOptions {
        anchor: Anchor::BOTTOM,
        width: Length::Px(200),
        height: Length::Px(200),
        ..LayerOptions::new("test-resizing")
    };
    let window = Rc::new(shell.layer(options, Moving::new).unwrap());
    window.show().unwrap();
    let step = Cell::new(0);
    let timer = Timer::default();
    let weak = Rc::downgrade(&window);
    timer.start(
        TimerMode::Repeated,
        std::time::Duration::from_millis(23),
        move || {
            let window = weak.upgrade().unwrap();
            step.set(step.get() + 1);
            window.set_open(step.get() % 12 < 11);
            window.update(|o| o.width = Length::Px(200 + 100 * (step.get() % 2)));
            if step.get() == 40 {
                quit();
            }
        },
    );
    shell.run().unwrap();
}

fn lock(shell: &Shell) {
    let windows = Rc::new(RefCell::new(Vec::new()));
    let lock = shell.lock(|update| match update {
        LockUpdate::Locked => say("locked"),
        LockUpdate::Finished => {
            say("finished");
            quit();
        }
    });
    let lock = lock.unwrap();
    for output in shell.outputs() {
        // A screen that comes back gets another surface; two at once would be
        // a protocol error.
        let gone = shell.lock_surface(&lock, &output, Prompt::new).unwrap();
        gone.show().unwrap();
        drop(gone);
        let window = shell.lock_surface(&lock, &output, Prompt::new).unwrap();
        window.set_password(true);
        window.on_resized(|size| say(format!("size {size}")));
        let (lock, weak) = (lock.clone(), window.as_weak());
        window.on_accepted(move |password| {
            if password == "yes" {
                lock.unlock().unwrap();
                say("unlocked");
                quit();
            } else {
                say(format!("wrong {password}"));
                weak.unwrap().invoke_clear();
            }
        });
        window.show().unwrap();
        windows.borrow_mut().push(window);
    }
    shell.run().unwrap();
}
