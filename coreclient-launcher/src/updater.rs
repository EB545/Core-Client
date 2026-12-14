//! Self-update from GitHub Releases.
//!
//! A release (tag `vX.Y.Z`) is expected to carry:
//! - `CoreClient.exe` + `CoreClient.exe.sha256` (Windows launcher)
//! - `coreclient-X.Y.Z.jar` + `coreclient-X.Y.Z.jar.sha256` (the HUD mod)
//!
//! The GitHub Actions workflow in `.github/workflows/release.yml` produces exactly these.
//!
//! Private repos: put a read-only GitHub token in `github-token.txt` in the launcher's data folder
//! (`%APPDATA%\coreclient\CoreClient\data` on Windows). The token is only ever sent to api.github.com,
//! never stored in the exe, and without the file everything works anonymously as before.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::paths::ensure_parent;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    /// API address of the file. Private repos only serve files through this, with a token.
    #[serde(default)]
    url: String,
}

const TOKEN_FILE: &str = "github-token.txt";

/// Where the token file goes.
pub fn token_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "coreclient", "CoreClient").map(|d| d.data_dir().join(TOKEN_FILE))
}

/// The token from `github-token.txt`, if there is one.
fn github_token() -> Option<String> {
    let text = std::fs::read_to_string(token_path()?).ok()?;
    let t = text.trim();
    (!t.is_empty() && !t.contains(char::is_whitespace)).then(|| t.to_string())
}

/// GET with GitHub's headers, and the token when the request goes to api.github.com.
fn gh_get(http: &reqwest::blocking::Client, url: &str, accept: &str) -> reqwest::blocking::RequestBuilder {
    let req = http.get(url).header("Accept", accept).header("X-GitHub-Api-Version", "2022-11-28");
    match github_token() {
        Some(token) if url.starts_with("https://api.github.com/") => req.bearer_auth(token),
        _ => req,
    }
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// URL of the `.sha256` file next to it, if the release has one.
    pub sha256_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub launcher: Option<Asset>,
    pub mod_jar: Option<Asset>,
    /// Release title and notes, for the "What's new" card.
    pub title: String,
    pub notes: String,
}

/// `v1.2.3` / `1.2.3` -> (1, 2, 3). Missing parts count as 0.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>());
    let a = it.next()?.ok()?;
    let b = it.next().unwrap_or(Ok(0)).ok()?;
    let c = it.next().unwrap_or(Ok(0)).ok()?;
    Some((a, b, c))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Accepts `owner/repo` or a full `https://github.com/owner/repo` link.
pub fn normalize_repo(repo: &str) -> Option<String> {
    let r = repo
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .trim_start_matches("github.com/");
    let parts: Vec<&str> = r.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() == 2 {
        Some(format!("{}/{}", parts[0], parts[1]))
    } else {
        None
    }
}

/// Latest published release of `repo`.
pub fn latest(http: &reqwest::blocking::Client, repo: &str) -> Result<Release> {
    let repo = normalize_repo(repo).ok_or_else(|| anyhow!("update repo should look like owner/name"))?;
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = gh_get(http, &url, "application/vnd.github+json")
        .send()
        .with_context(|| format!("checking {url}"))?;
    match resp.status().as_u16() {
        200 => {}
        404 if github_token().is_none() => bail!(
            "no published release found in github.com/{repo} (if the repo is private, put a token in {TOKEN_FILE})"
        ),
        404 => bail!("no published release found in github.com/{repo}, or the token can't read it"),
        401 => bail!("GitHub rejected the token in {TOKEN_FILE} (expired or deleted?)"),
        403 | 429 => bail!("GitHub rate limit reached; try again later"),
        s => bail!("GitHub returned {s}"),
    }
    let r: GhRelease = resp.json()?;
    if r.draft || r.prerelease {
        bail!("latest release is a draft or pre-release");
    }
    // With a token, download through the API (the only way for private repos); otherwise the normal links.
    let use_api = github_token().is_some();
    let link = |a: &GhAsset| {
        if use_api && !a.url.is_empty() { a.url.clone() } else { a.browser_download_url.clone() }
    };
    let find = |pred: &dyn Fn(&str) -> bool| -> Option<Asset> {
        let a = r.assets.iter().find(|a| pred(&a.name))?;
        let sha_name = format!("{}.sha256", a.name);
        Some(Asset {
            name: a.name.clone(),
            url: link(a),
            sha256_url: r.assets.iter().find(|x| x.name == sha_name).map(&link),
        })
    };
    Ok(Release {
        version: r.tag_name.trim_start_matches(['v', 'V']).to_string(),
        launcher: find(&|n| n.eq_ignore_ascii_case("CoreClient.exe"))
            .or_else(|| find(&|n| n.eq_ignore_ascii_case("GargClient.exe"))),
        title: r.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.tag_name.clone()),
        notes: r.body.clone().unwrap_or_default(),
        mod_jar: find(&|n| {
            let n = n.to_ascii_lowercase();
            (n.starts_with("coreclient") || n.starts_with("gargclient")) && n.ends_with(".jar") && !n.contains("sources")
        }),
    })
}

/// One entry for the launcher's news cards.
#[derive(Clone, Debug)]
pub struct NewsItem {
    pub version: String,
    pub title: String,
    pub notes: String,
    /// "2026-12-13"
    pub date: String,
}

#[derive(Deserialize)]
struct GhReleaseBrief {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
}

/// The newest `count` published releases, newest first, for the news cards.
pub fn recent(http: &reqwest::blocking::Client, repo: &str, count: usize) -> Result<Vec<NewsItem>> {
    let repo = normalize_repo(repo).ok_or_else(|| anyhow!("update repo should look like owner/name"))?;
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page={}", count.clamp(1, 20));
    let resp = gh_get(http, &url, "application/vnd.github+json")
        .send()
        .with_context(|| format!("checking {url}"))?;
    if !resp.status().is_success() {
        bail!("GitHub returned {}", resp.status());
    }
    let list: Vec<GhReleaseBrief> = resp.json()?;
    Ok(list
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .take(count)
        .map(|r| NewsItem {
            version: r.tag_name.trim_start_matches(['v', 'V']).to_string(),
            title: r.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.tag_name.clone()),
            notes: r.body.unwrap_or_default(),
            date: r.published_at.unwrap_or_default().chars().take(10).collect(),
        })
        .collect())
}

fn fetch_bytes(http: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>> {
    // API asset addresses answer with the file itself when asked for octet-stream, then redirect to
    // GitHub's storage; reqwest drops the token on that cross-host redirect.
    let resp = gh_get(http, url, "application/octet-stream").send().with_context(|| format!("GET {url}"))?;
    if !resp.status().is_success() {
        bail!("GET {url} returned {}", resp.status());
    }
    Ok(resp.bytes()?.to_vec())
}

/// Download an asset and check it against its `.sha256` file.
pub fn download_verified(http: &reqwest::blocking::Client, asset: &Asset) -> Result<Vec<u8>> {
    let bytes = fetch_bytes(http, &asset.url)?;
    let Some(sha_url) = &asset.sha256_url else {
        bail!("{} has no .sha256 file in the release; refusing to install it", asset.name);
    };
    let expected_text = String::from_utf8(fetch_bytes(http, sha_url)?)?;
    let expected = expected_text
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow!("empty checksum file"))?
        .to_ascii_lowercase();
    let got = hex::encode(Sha256::digest(&bytes));
    if got != expected {
        bail!("{} failed its checksum (download corrupted?)", asset.name);
    }
    Ok(bytes)
}

/// Replace the running launcher with the release's exe. Call `restart()` afterwards.
pub fn install_launcher(http: &reqwest::blocking::Client, rel: &Release) -> Result<()> {
    if !cfg!(windows) {
        bail!("self-update is only built for the Windows exe; rebuild from source on this OS");
    }
    let asset = rel
        .launcher
        .as_ref()
        .ok_or_else(|| anyhow!("release {} has no CoreClient.exe", rel.version))?;
    let bytes = download_verified(http, asset)?;
    let exe = std::env::current_exe()?;
    let tmp = exe.with_file_name("CoreClient.update.tmp");
    std::fs::write(&tmp, &bytes).with_context(|| format!("writing {}", tmp.display()))?;
    let res = self_replace::self_replace(&tmp);
    let _ = std::fs::remove_file(&tmp);
    res.context("replacing CoreClient.exe")?;
    Ok(())
}

/// Start the (new) launcher and quit this one.
pub fn restart() -> ! {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
    std::process::exit(0);
}

/// Make sure the release's mod jar is in `dir` and return its path.
pub fn ensure_mod_jar(http: &reqwest::blocking::Client, rel: &Release, dir: &Path) -> Result<Option<PathBuf>> {
    let Some(asset) = &rel.mod_jar else { return Ok(None) };
    let path = dir.join(&asset.name);
    if path.exists() {
        return Ok(Some(path));
    }
    let bytes = download_verified(http, asset)?;
    ensure_parent(&path)?;
    std::fs::write(&path, bytes)?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.4"), Some((1, 4, 0)));
        assert_eq!(parse_version("2.0.0-beta.1"), Some((2, 0, 0)));
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }

    #[test]
    fn repos() {
        assert_eq!(normalize_repo("eymen/CoreClient").as_deref(), Some("eymen/CoreClient"));
        assert_eq!(
            normalize_repo("https://github.com/eymen/CoreClient.git/").as_deref(),
            Some("eymen/CoreClient")
        );
        assert_eq!(normalize_repo("CoreClient"), None);
    }
}
