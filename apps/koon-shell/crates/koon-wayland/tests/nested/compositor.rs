//! A headless Wayfire and the programs that run in it.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crate::input::Input;

const PATIENCE: Duration = Duration::from_secs(5);
/// How long something that must not happen gets to happen.
const SILENCE: Duration = Duration::from_millis(400);

const CONFIG: &str = "
[core]
plugins = session-lock
xwayland = false
[output]
mode = 1280x720@60000
";

pub struct Compositor {
    process: Child,
    folder: PathBuf,
}

impl Compositor {
    pub fn start() -> Self {
        let name = format!("koon-nested-{}-{:?}", std::process::id(), Instant::now());
        let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("wayfire.ini"), CONFIG).unwrap();
        let log = std::fs::File::create(folder.join("log")).unwrap();
        let process = Command::new("wayfire")
            .arg("-c")
            .arg(folder.join("wayfire.ini"))
            .env("XDG_RUNTIME_DIR", &folder)
            .env("WLR_BACKENDS", "headless")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("wayfire is installed");
        let this = Self { process, folder };
        let started = Instant::now();
        while this.socket().is_none() {
            assert!(
                started.elapsed() < PATIENCE,
                "wayfire does not start, see {:?}",
                this.folder
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        this
    }

    fn socket(&self) -> Option<PathBuf> {
        let files = std::fs::read_dir(&self.folder).ok()?;
        let is_socket = |path: &PathBuf| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("wayland-") && !name.ends_with(".lock")
        };
        files.filter_map(|f| Some(f.ok()?.path())).find(is_socket)
    }

    pub fn client(&self, name: &str) -> Client {
        self.spawn(name, Stdio::inherit())
    }

    /// Runs a program until it ends and returns what it sent to the
    /// compositor and got from it, one message per line.
    pub fn trace(&self, name: &str) -> Vec<String> {
        let path = self.folder.join("trace");
        let file = std::fs::File::create(&path).unwrap();
        self.spawn(name, file.into()).ends();
        let trace = std::fs::read_to_string(path).unwrap();
        trace.lines().map(String::from).collect()
    }

    fn spawn(&self, name: &str, stderr: Stdio) -> Client {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .env("KOON_NESTED_CLIENT", name)
            .env("WAYLAND_DISPLAY", self.socket().unwrap())
            .env("XDG_RUNTIME_DIR", &self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .env(
                "WAYLAND_DEBUG",
                if name == "resizing" { "client" } else { "" },
            )
            .stderr(stderr)
            .spawn()
            .unwrap();
        let (tx, lines) = channel();
        let output = BufReader::new(process.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        Client {
            name: name.to_owned(),
            process,
            lines,
        }
    }

    pub fn input(&self) -> Input {
        Input::connect(&self.socket().unwrap())
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        if std::thread::panicking() {
            eprintln!("the compositor's log is in {:?}", self.folder);
        } else {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

fn found_in(lines: &[&str], said: &str) -> Option<usize> {
    lines.iter().position(|line| *line == said)
}

pub struct Client {
    name: String,
    process: Child,
    lines: Receiver<String>,
}

impl Client {
    #[track_caller]
    pub fn expect_line(&mut self, mut wanted: impl FnMut(&str) -> bool) {
        let end = Instant::now() + PATIENCE;
        let mut seen = Vec::new();
        loop {
            match self
                .lines
                .recv_timeout(end.saturating_duration_since(Instant::now()))
            {
                Ok(line) if wanted(&line) => return,
                Ok(line) => seen.push(line),
                Err(e) => panic!("{}: {e}; it said {seen:?}", self.name),
            }
        }
    }

    /// Waits until the program says `line`; skips what it says before.
    #[track_caller]
    pub fn expect(&mut self, line: &str) {
        eprintln!("    {}: waiting for {line:?}", self.name);
        self.expect_line(|said| said == line);
    }

    /// Waits until the program said all of `lines`, in any order.
    #[track_caller]
    pub fn expect_all(&mut self, lines: &[&str]) {
        let mut missing = lines.to_vec();
        while !missing.is_empty() {
            let mut found = None;
            self.expect_line(|said| {
                found_in(&missing, said)
                    .inspect(|i| found = Some(*i))
                    .is_some()
            });
            missing.remove(found.unwrap());
        }
    }

    #[track_caller]
    pub fn never(&mut self, line: &str) {
        let end = Instant::now() + SILENCE;
        loop {
            match self
                .lines
                .recv_timeout(end.saturating_duration_since(Instant::now()))
            {
                Ok(said) => assert_ne!(said, line, "{}", self.name),
                Err(RecvTimeoutError::Timeout) => return,
                Err(e) => panic!("{}: {e}", self.name),
            }
        }
    }

    pub fn signal(&mut self) {
        self.process
            .stdin
            .as_mut()
            .unwrap()
            .write_all(b"\n")
            .unwrap();
    }

    pub fn kill(&mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }

    #[track_caller]
    pub fn ends(&mut self) {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if let Some(status) = self.process.try_wait().unwrap() {
                assert!(status.success(), "{}: {status}", self.name);
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{} does not end", self.name);
    }

    /// Processor time used so far, in ticks of 10 ms.
    pub fn cpu_ticks(&self) -> u64 {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", self.process.id())).unwrap();
        let fields: Vec<&str> = stat.rsplit(") ").next().unwrap().split(' ').collect();
        fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
