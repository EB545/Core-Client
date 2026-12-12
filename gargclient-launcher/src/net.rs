//! HTTP helpers and verified, parallel file downloads.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use serde::de::DeserializeOwned;
use sha1::{Digest, Sha1};

use crate::paths::ensure_parent;
use crate::progress::{Event, Reporter};

pub const USER_AGENT: &str = concat!(
    "gargclient-launcher/",
    env!("CARGO_PKG_VERSION"),
    " (github.com/your-name/gargclient)"
);

pub fn client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .build()?)
}

pub fn get_json<T: DeserializeOwned>(http: &reqwest::blocking::Client, url: &str) -> Result<T> {
    let resp = http.get(url).send().with_context(|| format!("GET {url}"))?;
    let status = resp.status();
    if !status.is_success() {
        bail!("GET {url} returned {status}");
    }
    resp.json().with_context(|| format!("parsing JSON from {url}"))
}

/// A file to download, optionally checked against a SHA-1.
#[derive(Clone, Debug)]
pub struct Download {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub executable: bool,
}

pub fn sha1_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// True if the file already exists and matches the expected hash/size.
pub fn is_valid(d: &Download) -> bool {
    let Ok(meta) = std::fs::metadata(&d.path) else {
        return false;
    };
    if let Some(size) = d.size
        && meta.len() != size {
            return false;
        }
    match &d.sha1 {
        Some(expected) => sha1_file(&d.path)
            .map(|h| h.eq_ignore_ascii_case(expected))
            .unwrap_or(false),
        None => true,
    }
}

fn fetch_one(http: &reqwest::blocking::Client, d: &Download) -> Result<()> {
    ensure_parent(&d.path)?;
    let mut last_err = None;
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(500 * attempt));
        }
        match try_fetch(http, d) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap())
}

fn try_fetch(http: &reqwest::blocking::Client, d: &Download) -> Result<()> {
    let resp = http.get(&d.url).send().with_context(|| format!("GET {}", d.url))?;
    if !resp.status().is_success() {
        bail!("GET {} returned {}", d.url, resp.status());
    }
    let bytes = resp.bytes()?;
    if let Some(expected) = &d.sha1 {
        let got = hex::encode(Sha1::digest(&bytes));
        if !got.eq_ignore_ascii_case(expected) {
            bail!("hash mismatch for {} (expected {expected}, got {got})", d.url);
        }
    }
    // Write to a temp file then rename, so a half-written file never looks valid.
    let tmp = d.path.with_extension("part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &d.path)?;
    #[cfg(unix)]
    if d.executable {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&d.path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Download everything that is missing or corrupt, in parallel.
pub fn download_all(
    http: &reqwest::blocking::Client,
    items: Vec<Download>,
    threads: usize,
    report: &Reporter,
) -> Result<()> {
    let total = items.len() as u64;
    let done = AtomicU64::new(0);
    report(Event::Progress { done: 0, total });
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads.clamp(1, 64))
        .build()?;
    let errors: Vec<anyhow::Error> = pool.install(|| {
        items
            .par_iter()
            .filter_map(|d| {
                let res = if is_valid(d) { Ok(()) } else { fetch_one(http, d) };
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                report(Event::Progress { done: n, total });
                res.err()
            })
            .collect()
    });
    if let Some(first) = errors.into_iter().next() {
        return Err(first.context("some downloads failed"));
    }
    Ok(())
}
