//! Temporary download links: a tiny loopback HTTP server, optionally published
//! through a Cloudflare quick tunnel.
//!
//! Only the files the user picked are reachable, by index, under a random
//! token. No request path is ever turned into a file system path.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Child;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::ffmpeg;
use crate::probe::format_size;

/// What the running share has done and how long it has left.
#[derive(Default)]
pub struct Stats {
    /// Downloads that reached the last byte of a file.
    downloads: AtomicU64,
    /// Wall clock, so time asleep counts. None lasts until sharing stops.
    expires: Mutex<Option<SystemTime>>,
}

#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub downloads: u64,
    /// Milliseconds since 1970.
    pub expires_at: Option<u64>,
    pub expired: bool,
}

impl Stats {
    /// Count the link's life from now.
    pub fn last_for(&self, lifetime: Option<Duration>) {
        *self.expires.lock().unwrap() = lifetime.map(|t| SystemTime::now() + t);
    }

    fn expired(&self) -> bool {
        self.expires
            .lock()
            .unwrap()
            .is_some_and(|end| SystemTime::now() >= end)
    }

    pub fn status(&self) -> Status {
        // Copied out, so the lock is free again before expired() takes it.
        let expires = *self.expires.lock().unwrap();
        Status {
            downloads: self.downloads.load(Ordering::Relaxed),
            expires_at: expires
                .and_then(|end| end.duration_since(UNIX_EPOCH).ok())
                .map(|since| since.as_millis() as u64),
            expired: self.expired(),
        }
    }
}

pub struct Server {
    pub url: String,
    pub port: u16,
    pub stats: Arc<Stats>,
    /// Dropping the server stops it and every download in progress.
    _stop: DropGuard,
}

fn token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub async fn serve(files: Vec<PathBuf>, lifetime: Option<Duration>) -> Result<Server, String> {
    if files.is_empty() || !files.iter().all(|f| f.is_file()) {
        return Err("Nothing to share, or a file has been moved".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = token()?;
    let url = format!("http://127.0.0.1:{port}/{token}/");
    let stop = CancellationToken::new();
    let (files, token, stopped) = (Arc::new(files), Arc::new(token), stop.clone());
    let slots = Arc::new(Semaphore::new(32));
    let stats = Arc::new(Stats::default());
    stats.last_for(lifetime);
    let kept = stats.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let accepted = tokio::select! {
                _ = stopped.cancelled() => break,
                accepted = listener.accept() => accepted,
            };
            let Ok((stream, _)) = accepted else { continue };
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                continue;
            };
            let (files, token, stopped) = (files.clone(), token.clone(), stopped.clone());
            let stats = kept.clone();
            tauri::async_runtime::spawn(async move {
                tokio::select! {
                    _ = stopped.cancelled() => {}
                    _ = answer(stream, &files, &token, &stats) => {}
                }
                drop(slot);
            });
        }
    });
    Ok(Server {
        url,
        port,
        stats,
        _stop: stop.drop_guard(),
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn index_page(files: &[PathBuf], token: &str) -> String {
    let rows: String = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let size = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
            format!(
                "<li><a href=\"/{token}/{i}\">{}</a><span>{}</span></li>",
                escape(&name_of(f)),
                format_size(size)
            )
        })
        .collect();
    format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\">\
<title>ByteTrim download</title><style>body{{font:15px system-ui;max-width:34rem;margin:3rem auto;padding:0 1rem}}\
li{{display:flex;justify-content:space-between;gap:1rem;padding:.6rem 0;border-bottom:1px solid #8884}}\
ul{{padding:0}}a{{color:inherit;overflow-wrap:anywhere}}:root{{color-scheme:light dark}}</style>\
<h1>Your files</h1><ul>{rows}</ul>"
    )
}

/// Parse a single `Range: bytes=` value into inclusive offsets.
fn byte_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let range = match (start.parse::<u64>().ok(), end.parse::<u64>().ok()) {
        (Some(a), Some(b)) => (a, b.min(last)),
        (Some(a), None) => (a, last),
        (None, Some(n)) if n > 0 => (size.saturating_sub(n), last),
        _ => return None,
    };
    (range.0 <= range.1).then_some(range)
}

async fn head(
    stream: &mut TcpStream,
    status: &str,
    length: u64,
    extra: &str,
) -> std::io::Result<()> {
    let text = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\
Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n{extra}\r\n"
    );
    stream.write_all(text.as_bytes()).await
}

async fn answer(
    mut stream: TcpStream,
    files: &[PathBuf],
    token: &str,
    stats: &Stats,
) -> std::io::Result<()> {
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = match timeout(Duration::from_secs(10), stream.read(&mut buffer)).await {
            Ok(Ok(n)) if n > 0 => n,
            _ => return Ok(()),
        };
        request.extend_from_slice(&buffer[..n]);
        if request.len() > 8192 {
            return Ok(());
        }
    }
    let request = String::from_utf8_lossy(&request);
    let mut lines = request.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method != "GET" && method != "HEAD" {
        return head(&mut stream, "405 Method Not Allowed", 0, "").await;
    }

    let rest = path
        .strip_prefix('/')
        .and_then(|p| p.strip_prefix(token))
        .filter(|r| r.is_empty() || r.starts_with('/'))
        .map(|r| r.trim_start_matches('/'));
    // Only someone who holds the link learns that it has expired. A download
    // already running is left to finish.
    if rest.is_some() && stats.expired() {
        let text = "This link has expired.";
        let kind = "Content-Type: text/plain; charset=utf-8\r\n";
        head(&mut stream, "410 Gone", text.len() as u64, kind).await?;
        if method == "GET" {
            stream.write_all(text.as_bytes()).await?;
        }
        return stream.shutdown().await;
    }
    let file = match rest {
        Some("") => {
            let page = index_page(files, token);
            let kind = "Content-Type: text/html; charset=utf-8\r\n";
            head(&mut stream, "200 OK", page.len() as u64, kind).await?;
            if method == "GET" {
                stream.write_all(page.as_bytes()).await?;
            }
            return stream.shutdown().await;
        }
        Some(index) => index.parse::<usize>().ok().and_then(|i| files.get(i)),
        None => None,
    };
    let Some(path) = file else {
        return head(&mut stream, "404 Not Found", 0, "").await;
    };

    let mut file = tokio::fs::File::open(path).await?;
    let size = file.metadata().await?.len();
    let range = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("range"))
        .and_then(|(_, v)| byte_range(v, size));
    let mut extra = format!(
        "Content-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n\
Content-Disposition: attachment; filename*=UTF-8''{}\r\n",
        percent_encode(&name_of(path))
    );
    let (status, start, length) = match range {
        Some((a, b)) => {
            extra.push_str(&format!("Content-Range: bytes {a}-{b}/{size}\r\n"));
            ("206 Partial Content", a, b - a + 1)
        }
        None => ("200 OK", 0, size),
    };
    head(&mut stream, status, length, &extra).await?;
    if method == "GET" {
        file.seek(SeekFrom::Start(start)).await?;
        let mut reader = BufReader::with_capacity(256 * 1024, file.take(length));
        let sent = tokio::io::copy_buf(&mut reader, &mut stream).await?;
        // Resumed and split downloads count once, on the piece with the end.
        if sent == length && start + length == size {
            stats.downloads.fetch_add(1, Ordering::Relaxed);
        }
    }
    stream.shutdown().await
}

/// The public URL in a line of cloudflared's log, if there is one.
fn tunnel_url(line: &str) -> Option<&str> {
    line.split(|c: char| c.is_whitespace() || c == '|')
        .find(|w| {
            w.starts_with("https://")
                && w.ends_with(".trycloudflare.com")
                && *w != "https://api.trycloudflare.com"
        })
}

/// Publish the local server. The tunnel lives as long as the returned child.
pub async fn tunnel(cloudflared: &Path, port: u16) -> Result<(String, Child), String> {
    let mut child = ffmpeg::command(cloudflared)
        .args(["tunnel", "--no-autoupdate", "--url"])
        .arg(format!("http://127.0.0.1:{port}"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start cloudflared: {e}"))?;
    let mut lines = BufReader::new(child.stderr.take().expect("piped stderr")).lines();
    let mut url = None;
    let wait = timeout(Duration::from_secs(40), async {
        while let Ok(Some(line)) = lines.next_line().await {
            if url.is_none() {
                url = tunnel_url(&line).map(str::to_string);
            }
            // Printed once Cloudflare's edge can actually reach us.
            if url.is_some() && line.contains("Registered tunnel connection") {
                break;
            }
        }
    });
    let _ = wait.await;
    let url = url.ok_or("Cloudflare did not return a link. Try again in a moment.")?;
    tauri::async_runtime::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Ok((url, child))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tunnel_urls_and_ranges() {
        let line = "INF |  https://a-b-c.trycloudflare.com   |";
        assert_eq!(tunnel_url(line), Some("https://a-b-c.trycloudflare.com"));
        assert_eq!(
            tunnel_url("Post https://api.trycloudflare.com failed"),
            None
        );
        assert_eq!(byte_range("bytes=2-", 10), Some((2, 9)));
        assert_eq!(byte_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(byte_range("bytes=20-", 10), None);
    }
}
