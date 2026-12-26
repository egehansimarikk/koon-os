//! HTTPS through `curl`, the way the other Kōon apps do it: no TLS or HTTP
//! stack in this program, only `https://` addresses (also after redirects),
//! arguments passed one by one and never through a shell, and no identifier
//! sent but the program's name and version.

use std::path::Path;
use std::time::Duration;

use koon_sys::SysError;

/// The only thing the servers learn about this program.
pub const USER_AGENT: &str = concat!("koon-store/", env!("CARGO_PKG_VERSION"));

/// How long a small request may take, from first byte sent to last received.
pub const API_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetError {
    /// The server could not be reached: no network, DNS or connection failure.
    #[error("no connection")]
    Offline,
    #[error("timed out")]
    Timeout,
    /// The server answered with an HTTP error.
    #[error("the server answered with an error: {0}")]
    Http(String),
    #[error("curl is not installed")]
    NoCurl,
    #[error("only https:// addresses are allowed: {0}")]
    Insecure(String),
    #[error("{0}")]
    Failed(String),
}

/// An `https://` address with a host and no whitespace or control characters.
pub fn is_https(url: &str) -> bool {
    url.len() > "https://".len()
        && url.starts_with("https://")
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn base_args() -> Vec<String> {
    ["--silent", "--show-error", "--location", "--fail", "--proto", "=https", "--proto-redir", "=https"]
        .iter()
        .chain(["--connect-timeout", "10", "--user-agent", USER_AGENT].iter())
        .map(|a| (*a).to_owned())
        .collect()
}

/// The arguments of a `GET` that must finish within `max_time`.
pub fn get_args(url: &str, max_time: Duration) -> Vec<String> {
    let mut args = base_args();
    args.extend(["--max-time".into(), max_time.as_secs().max(1).to_string(), "--".into(), url.to_owned()]);
    args
}

/// The arguments of a `POST` of a JSON `body`.
pub fn post_json_args(url: &str, body: &str, max_time: Duration) -> Vec<String> {
    let mut args = base_args();
    args.extend([
        "--max-time".into(),
        max_time.as_secs().max(1).to_string(),
        "--header".into(),
        "Content-Type: application/json".into(),
        "--data-raw".into(),
        body.to_owned(),
        "--".into(),
        url.to_owned(),
    ]);
    args
}

/// The arguments of a download into `dest`. There is no overall time limit,
/// only one for a stalled transfer: under 1 KiB/s for 30 s.
pub fn download_args(url: &str, dest: &Path) -> Vec<String> {
    let mut args = base_args();
    args.extend([
        "--speed-limit".into(),
        "1024".into(),
        "--speed-time".into(),
        "30".into(),
        "--output".into(),
        dest.to_string_lossy().into_owned(),
        "--".into(),
        url.to_owned(),
    ]);
    args
}

/// What a failed `curl` run means.
pub fn classify(err: SysError) -> NetError {
    match err {
        SysError::NotFound(_) => NetError::NoCurl,
        SysError::Timeout(_) => NetError::Timeout,
        SysError::Spawn { message, .. } => NetError::Failed(message),
        SysError::Failed { code, stderr, .. } => classify_exit(code, &stderr),
    }
}

/// Maps `curl`'s exit code (see `man curl`, EXIT CODES).
pub fn classify_exit(code: i32, stderr: &str) -> NetError {
    match code {
        // Could not resolve proxy or host, or connect.
        5..=7 => NetError::Offline,
        28 => NetError::Timeout,
        22 => NetError::Http(stderr.trim().trim_start_matches("curl: (22) ").to_owned()),
        // Protocol not allowed, or redirected to one that is not.
        1 | 2 | 4 => NetError::Insecure(stderr.trim().to_owned()),
        _ => NetError::Failed(stderr.trim().to_owned()),
    }
}

fn checked(url: &str) -> Result<(), NetError> {
    if is_https(url) { Ok(()) } else { Err(NetError::Insecure(url.to_owned())) }
}

async fn run(args: &[String], timeout: Duration) -> Result<Vec<u8>, NetError> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    koon_sys::run_bytes("curl", &args, timeout + Duration::from_secs(5)).await.map_err(classify)
}

pub async fn get(url: &str, timeout: Duration) -> Result<Vec<u8>, NetError> {
    checked(url)?;
    run(&get_args(url, timeout), timeout).await
}

pub async fn post_json(url: &str, body: &str, timeout: Duration) -> Result<Vec<u8>, NetError> {
    checked(url)?;
    run(&post_json_args(url, body, timeout), timeout).await
}

/// The size a download will have, from the headers of a `HEAD` request.
/// `None` when the server does not say (or does not answer `HEAD`).
pub async fn content_length(url: &str) -> Option<u64> {
    checked(url).ok()?;
    let mut args = base_args();
    args.extend(["--head".into(), "--max-time".into(), "15".into(), "--".into(), url.to_owned()]);
    let headers = run(&args, Duration::from_secs(15)).await.ok()?;
    parse_content_length(&String::from_utf8_lossy(&headers))
}

/// The last `Content-Length` of the header blocks of a redirected `HEAD`.
pub fn parse_content_length(headers: &str) -> Option<u64> {
    headers
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim().eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
        })
        .next_back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_addresses_pass() {
        assert!(is_https("https://flathub.org/api/v2/search"));
        assert!(!is_https("http://flathub.org"));
        assert!(!is_https("ftp://x.org/a"));
        assert!(!is_https("https://"));
        assert!(!is_https("https://x.org/a b"));
        assert!(!is_https("file:///etc/passwd"));
        assert!(!is_https("-o /etc/passwd"));
    }

    #[test]
    fn requests_are_https_only_and_end_options_before_the_address() {
        let args = get_args("https://x.org/a", Duration::from_secs(9));
        let joined = args.join(" ");
        assert!(joined.contains("--proto =https --proto-redir =https"));
        assert!(joined.contains("--max-time 9"));
        // The address comes after `--`, so it can never be taken for an option.
        let dash = args.iter().position(|a| a == "--").expect("separator");
        assert_eq!(args[dash + 1], "https://x.org/a");
        assert_eq!(args.len(), dash + 2);
        assert!(args.iter().any(|a| a == USER_AGENT));
    }

    #[test]
    fn a_post_body_is_one_argument() {
        let body = r#"{"query":"a b; rm -rf /"}"#;
        let args = post_json_args("https://x.org/s", body, Duration::from_secs(5));
        assert_eq!(args.iter().filter(|a| a.as_str() == body).count(), 1);
    }

    #[test]
    fn downloads_name_their_destination() {
        let args = download_args("https://x.org/a.AppImage", Path::new("/tmp/a.part"));
        let at = args.iter().position(|a| a == "--output").expect("--output");
        assert_eq!(args[at + 1], "/tmp/a.part");
        assert!(args.contains(&"--speed-time".to_owned()));
    }

    #[test]
    fn curl_exit_codes_become_errors() {
        assert_eq!(classify_exit(6, "Could not resolve host"), NetError::Offline);
        assert_eq!(classify_exit(7, ""), NetError::Offline);
        assert_eq!(classify_exit(28, ""), NetError::Timeout);
        assert_eq!(
            classify_exit(22, "curl: (22) The requested URL returned error: 404"),
            NetError::Http("The requested URL returned error: 404".into())
        );
        assert!(matches!(classify_exit(1, "Protocol \"http\" not supported"), NetError::Insecure(_)));
        assert!(matches!(classify_exit(35, "TLS"), NetError::Failed(_)));
        assert_eq!(classify(SysError::NotFound("curl".into())), NetError::NoCurl);
    }

    #[test]
    fn content_length_comes_from_the_last_response() {
        let headers =
            "HTTP/2 302\r\ncontent-length: 0\r\nlocation: https://y\r\n\r\nHTTP/2 200\r\nContent-Length: 12345\r\n\r\n";
        assert_eq!(parse_content_length(headers), Some(12345));
        assert_eq!(parse_content_length("HTTP/2 200\r\n\r\n"), None);
        assert_eq!(parse_content_length("content-length: soon"), None);
    }

    #[tokio::test]
    async fn insecure_addresses_are_refused_before_curl_runs() {
        let err = get("http://example.org", API_TIMEOUT).await.unwrap_err();
        assert!(matches!(err, NetError::Insecure(_)));
    }
}
