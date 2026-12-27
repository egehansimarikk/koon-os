//! Loads album art for [`crate::media`]: from files, and from the web for
//! players that only have an address (streaming services).

use std::collections::VecDeque;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use crate::pictures::{self, DynamicImage, Pixels};

/// Kept of a picture: enough to scale it down well for a card on any screen.
const KEPT: u32 = 312;
/// How many pictures from the web are remembered (0.4 MB each).
const REMEMBERED: usize = 8;
/// A track that is skipped sooner is not asked for.
const SETTLE: Duration = Duration::from_millis(200);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const TIMEOUT: Duration = Duration::from_secs(10);
const LARGEST_FILE: usize = 10 * 1024 * 1024;
const LARGEST_SIDE: u32 = 8192;

/// A picture that is wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A file, and the track it is for.
    File(PathBuf, String),
    Remote(String),
}

/// Counts what was asked for: only the last one is wanted.
#[derive(Default)]
pub struct Request(Arc<AtomicU64>);

impl Request {
    pub fn next(&self) -> Ticket {
        let mine = self.0.fetch_add(1, Ordering::Relaxed) + 1;
        Ticket(self.0.clone(), mine)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.next();
    }
}

pub struct Ticket(Arc<AtomicU64>, u64);

impl Ticket {
    fn is_wanted(&self) -> bool {
        self.0.load(Ordering::Relaxed) == self.1
    }
}

/// The last pictures from the web, by address.
#[derive(Default)]
struct Cache(VecDeque<(String, Pixels)>);

impl Cache {
    fn get(&mut self, url: &str) -> Option<Pixels> {
        let at = self.0.iter().position(|(u, _)| u == url)?;
        let entry = self.0.remove(at)?;
        let picture = entry.1.clone();
        self.0.push_back(entry);
        Some(picture)
    }

    fn put(&mut self, url: &str, picture: Pixels) {
        self.0.retain(|(u, _)| u != url);
        if self.0.len() >= REMEMBERED {
            self.0.pop_front();
        }
        self.0.push_back((url.to_string(), picture));
    }
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

/// A picture that was loaded before.
pub fn cached(url: &str) -> Option<Pixels> {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    cache.get(url)
}

/// The middle of the picture, or nothing if it cannot be had or something else
/// was asked for in the meantime.
pub async fn load(source: &Source, ticket: Ticket) -> Option<Pixels> {
    if matches!(source, Source::Remote(_)) {
        tokio::time::sleep(SETTLE).await;
    }
    let source = source.clone();
    let read = move || {
        if !ticket.is_wanted() {
            return None;
        }
        match source {
            Source::File(path, _) => pictures::middle(&pictures::read(&path)?, KEPT),
            Source::Remote(url) => {
                let picture = fetch(&url, &ticket)
                    .and_then(|bytes| bytes.map(decode).transpose())
                    // Without the address, which may say what is played.
                    .inspect_err(|err| log::warn!("album art from the web: {err}"))
                    .ok()??;
                let picture = pictures::middle(&picture, KEPT)?;
                let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
                cache.put(&url, picture.clone());
                Some(picture)
            }
        }
    };
    tokio::task::spawn_blocking(read).await.ok().flatten()
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// `None` if it is not wanted any more.
fn fetch(url: &str, ticket: &Ticket) -> Result<Option<Vec<u8>>, Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(TIMEOUT))
        .max_redirects(3)
        // Says nothing about the user or the computer.
        .user_agent("koon-shell")
        .build()
        .into();
    let mut response = agent.get(url).call()?;
    let limit = LARGEST_FILE as u64;
    let mut body = response.body_mut().with_config().limit(limit).reader();
    let mut bytes = Vec::new();
    let mut part = [0; 16 * 1024];
    while ticket.is_wanted() {
        match body.read(&mut part)? {
            0 => return Ok(Some(bytes)),
            n => bytes.extend_from_slice(&part[..n]),
        }
    }
    Ok(None)
}

fn decode(bytes: Vec<u8>) -> Result<DynamicImage, Failure> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST_SIDE);
    limits.max_image_height = Some(LARGEST_SIDE);
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits);
    Ok(reader.decode()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(width, height)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    /// Answers `/cover` with a picture, `/page` with text, anything else with
    /// 404, and counts.
    fn server() -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                counter.fetch_add(1, Ordering::SeqCst);
                let mut request = [0; 2048];
                let n = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..n]).into_owned();
                let (status, body) = match request.split(' ').nth(1) {
                    Some("/cover") => ("200 OK", png(1280, 720)),
                    Some("/page") => ("200 OK", b"<html>".to_vec()),
                    _ => ("404 Not Found", png(9, 9)),
                };
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(&[head.into_bytes(), body].concat());
            }
        });
        (address, count)
    }

    #[tokio::test]
    async fn a_remote_picture_is_loaded_once() {
        let (server, count) = server();
        let request = Request::default();
        let url = format!("{server}/cover");
        assert!(cached(&url).is_none());
        let picture = load(&Source::Remote(url.clone()), request.next()).await;
        let picture = picture.expect("the picture");
        assert_eq!((picture.width(), picture.height()), (KEPT, KEPT));
        assert!(cached(&url).is_some());
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn what_is_no_picture_is_nothing() {
        let (server, _) = server();
        let request = Request::default();
        for url in [
            format!("{server}/page"),
            format!("{server}/missing"),
            "http://127.0.0.1:1/refused".to_string(),
            "http://".to_string(),
        ] {
            let source = Source::Remote(url.clone());
            assert!(load(&source, request.next()).await.is_none(), "{url}");
            assert!(cached(&url).is_none());
        }
        let folder = tempfile();
        for file in ["missing.png", "text.png"] {
            let source = Source::File(folder.join(file), String::new());
            assert!(load(&source, request.next()).await.is_none(), "{file}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn tempfile() -> PathBuf {
        let folder = std::env::temp_dir().join(format!("koon-art-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("text.png"), "no picture").unwrap();
        folder
    }

    #[tokio::test]
    async fn a_skipped_track_is_never_asked_for() {
        let (server, count) = server();
        let request = Request::default();
        let source = Source::Remote(format!("{server}/cover"));
        let skipped = request.next();
        let _now = request.next();
        assert!(load(&source, skipped).await.is_none());
        assert_eq!(count.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_the_last_pictures_are_remembered() {
        let mut cache = Cache::default();
        for name in 0..REMEMBERED {
            cache.put(&name.to_string(), Pixels::new(1, 1));
        }
        // The first one is shown again, so the second one is the oldest.
        assert!(cache.get("0").is_some());
        cache.put("new", Pixels::new(1, 1));
        assert!(cache.get("1").is_none());
        assert!(cache.get("0").is_some() && cache.get("new").is_some());
        assert_eq!(cache.0.len(), REMEMBERED);
    }
}
