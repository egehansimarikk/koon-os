//! A small on-disk cache under `$XDG_CACHE_HOME/koon-store/`.
//!
//! * `api/<key>.json`: answers of Flathub and the manifest. Fresh for
//!   [`TTL`]; after that they are asked again, and the old answer is used
//!   only when the network fails (the caller is told it is stale).
//! * `icons/<hash>`: downloaded icons and screenshots, kept until the cache
//!   is cleared.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::net::{self, NetError};

/// How long an answer is used without asking again.
pub const TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone)]
pub struct Cache {
    dir: PathBuf,
}

/// Whether a saved answer may be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fresh {
    /// Use a saved answer that is younger than [`TTL`].
    Use,
    /// Ask again (the user pressed refresh); the saved answer is still the
    /// fallback when the network fails.
    Reload,
}

/// An answer and whether it is older than [`TTL`] (the network failed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub bytes: Vec<u8>,
    pub stale: bool,
}

/// A name that is safe as a file name and the same for the same text.
pub fn file_key(text: &str) -> String {
    // FNV-1a: stable across runs, unlike `DefaultHasher`.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let readable: String = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{readable}-{hash:016x}")
}

impl Cache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `$XDG_CACHE_HOME/koon-store`.
    pub fn standard() -> Self {
        Self::new(koon_sys::cache_dir().join("koon-store"))
    }

    fn api_file(&self, key: &str) -> PathBuf {
        self.dir.join("api").join(format!("{}.json", file_key(key)))
    }

    fn icon_file(&self, url: &str) -> PathBuf {
        self.dir.join("icons").join(file_key(url))
    }

    fn age(path: &Path) -> Option<Duration> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
        Some(SystemTime::now().duration_since(modified).unwrap_or_default())
    }

    /// The saved answer for `key`, if it is younger than `ttl`.
    pub async fn fresh(&self, key: &str, ttl: Duration) -> Option<Vec<u8>> {
        let path = self.api_file(key);
        if Self::age(&path)? > ttl {
            return None;
        }
        tokio::fs::read(path).await.ok()
    }

    /// The saved answer for `key`, however old.
    pub async fn any(&self, key: &str) -> Option<Vec<u8>> {
        tokio::fs::read(self.api_file(key)).await.ok()
    }

    pub async fn store(&self, key: &str, bytes: &[u8]) {
        if let Err(err) = koon_sys::write_bytes(&self.api_file(key), bytes).await {
            tracing::warn!("cannot cache {key}: {err}");
        }
    }

    /// Runs `fetch` unless a fresh answer is saved; saves what it returns. If
    /// it fails and an old answer is saved, that is returned as stale.
    pub async fn through<F>(&self, key: &str, fresh: Fresh, fetch: F) -> Result<Fetched, NetError>
    where
        F: std::future::Future<Output = Result<Vec<u8>, NetError>>,
    {
        if fresh == Fresh::Use
            && let Some(bytes) = self.fresh(key, TTL).await
        {
            return Ok(Fetched { bytes, stale: false });
        }
        match fetch.await {
            Ok(bytes) => {
                self.store(key, &bytes).await;
                Ok(Fetched { bytes, stale: false })
            }
            Err(err) => match self.any(key).await {
                Some(bytes) => Ok(Fetched { bytes, stale: true }),
                None => Err(err),
            },
        }
    }

    /// The bytes of an image address: from disk, or downloaded and saved.
    pub async fn image(&self, url: &str) -> Result<Vec<u8>, NetError> {
        let path = self.icon_file(url);
        if let Ok(bytes) = tokio::fs::read(&path).await {
            return Ok(bytes);
        }
        let bytes = net::get(url, net::API_TIMEOUT).await?;
        if let Err(err) = koon_sys::write_bytes(&path, &bytes).await {
            tracing::warn!("cannot cache an image: {err}");
        }
        Ok(bytes)
    }

    /// Removes everything and returns how many bytes that freed.
    pub async fn clear(&self) -> Result<u64, String> {
        let freed = self.size().await;
        match tokio::fs::remove_dir_all(&self.dir).await {
            Ok(()) => Ok(freed),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(format!("{}: {e}", self.dir.display())),
        }
    }

    /// The size of everything in the cache, in bytes.
    pub async fn size(&self) -> u64 {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || dir_size(&dir)).await.unwrap_or(0)
    }
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::{Path, PathBuf};

    /// A folder that is removed when it goes out of scope.
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "koon-store-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).expect("create a temporary folder");
            Self(dir)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::TempDir;
    use super::*;

    #[test]
    fn file_keys_are_stable_and_safe() {
        let key = file_key("https://dl.flathub.org/media/icons/128x128/org.mozilla.firefox.png");
        assert_eq!(key, file_key("https://dl.flathub.org/media/icons/128x128/org.mozilla.firefox.png"));
        assert!(key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        assert_ne!(file_key("a/b"), file_key("a/c"));
        assert!(!file_key("../../etc/passwd").contains('/'));
    }

    #[tokio::test]
    async fn answers_are_reused_while_fresh() {
        let tmp = TempDir::new();
        let cache = Cache::new(tmp.path().to_owned());
        assert!(cache.fresh("k", TTL).await.is_none());
        let first = cache.through("k", Fresh::Use, async { Ok(b"one".to_vec()) }).await.expect("fetched");
        assert_eq!(first, Fetched { bytes: b"one".to_vec(), stale: false });
        // The second call must not run its fetch.
        let second = cache.through("k", Fresh::Use, async { Err(NetError::Offline) }).await.expect("cached");
        assert_eq!(second.bytes, b"one");
        assert!(!second.stale);
        // A reload asks again even though the answer is fresh.
        let reloaded = cache.through("k", Fresh::Reload, async { Ok(b"two".to_vec()) }).await.expect("reloaded");
        assert_eq!(reloaded.bytes, b"two");
        // And if that fails, the saved answer still serves.
        let fallback = cache.through("k", Fresh::Reload, async { Err(NetError::Offline) }).await.expect("fallback");
        assert_eq!((fallback.bytes, fallback.stale), (b"two".to_vec(), true));
    }

    #[tokio::test]
    async fn an_old_answer_serves_when_the_network_fails() {
        let tmp = TempDir::new();
        let cache = Cache::new(tmp.path().to_owned());
        cache.store("k", b"old").await;
        let file = cache.api_file("k");
        let long_ago = SystemTime::now() - TTL * 2;
        let handle = std::fs::File::options().write(true).open(&file).expect("open");
        handle.set_modified(long_ago).expect("set mtime");
        let served = cache.through("k", Fresh::Use, async { Err(NetError::Offline) }).await.expect("stale answer");
        assert_eq!(served, Fetched { bytes: b"old".to_vec(), stale: true });
        // Without any saved answer the error is passed on.
        assert_eq!(cache.through("other", Fresh::Use, async { Err(NetError::Offline) }).await, Err(NetError::Offline));
    }

    #[tokio::test]
    async fn clearing_frees_what_was_stored() {
        let tmp = TempDir::new();
        let cache = Cache::new(tmp.path().join("koon-store"));
        cache.store("a", b"12345").await;
        cache.store("b", b"678").await;
        assert_eq!(cache.size().await, 8);
        assert_eq!(cache.clear().await, Ok(8));
        assert_eq!(cache.size().await, 0);
        assert_eq!(cache.clear().await, Ok(0));
    }
}
