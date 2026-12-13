//! Installs mods from Modrinth and the user's own jars into the instance's mods folder.
//!
//! Files the launcher put there are tracked in `.gargclient-managed.json`, so turning a mod off
//! removes it again. Jars the user dropped in by hand are never touched.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::net::{self, Download};
use crate::progress::{Event, Reporter};

const MODRINTH: &str = "https://api.modrinth.com/v2";
const MANAGED: &str = ".gargclient-managed.json";

#[derive(Deserialize)]
struct MrVersion {
    version_number: String,
    version_type: String,
    files: Vec<MrFile>,
}

#[derive(Deserialize)]
struct MrFile {
    url: String,
    filename: String,
    primary: bool,
    size: u64,
    hashes: MrHashes,
}

#[derive(Deserialize)]
struct MrHashes {
    sha1: String,
}

/// One result from a Modrinth search.
#[derive(Clone, Debug, Deserialize)]
pub struct SearchHit {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub downloads: u64,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<SearchHit>,
}

/// Fabric mods on Modrinth that have a build for `mc`. An empty query lists the most downloaded.
pub fn search(http: &reqwest::blocking::Client, query: &str, mc: &str) -> Result<Vec<SearchHit>> {
    let facets = format!(r#"[["categories:fabric"],["versions:{mc}"],["project_type:mod"]]"#);
    let index = if query.trim().is_empty() { "downloads" } else { "relevance" };
    let url = format!(
        "{MODRINTH}/search?query={}&facets={}&index={index}&limit=20",
        urlencoding::encode(query.trim()),
        urlencoding::encode(&facets)
    );
    let r: SearchResponse = net::get_json(http, &url).context("searching Modrinth")?;
    Ok(r.hits)
}

fn newest_file(
    http: &reqwest::blocking::Client,
    slug: &str,
    mc: &str,
) -> Result<Option<(String, MrFile)>> {
    let loaders = urlencoding::encode(r#"["fabric"]"#);
    let versions = urlencoding::encode(&format!(r#"["{mc}"]"#)).into_owned();
    let url = format!("{MODRINTH}/project/{slug}/version?loaders={loaders}&game_versions={versions}");
    let list: Vec<MrVersion> = net::get_json(http, &url)?;
    // Newest first; prefer a release over a beta/alpha.
    let pick = list
        .iter()
        .position(|v| v.version_type == "release")
        .or(if list.is_empty() { None } else { Some(0) });
    let Some(i) = pick else { return Ok(None) };
    let v = list.into_iter().nth(i).unwrap();
    let label = v.version_number.clone();
    let mut files = v.files;
    let idx = files.iter().position(|f| f.primary).unwrap_or(0);
    if files.is_empty() {
        return Ok(None);
    }
    Ok(Some((label, files.swap_remove(idx))))
}

fn load_managed(mods: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(mods.join(MANAGED))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Sync the mods folder. `fabric-api` is always included.
pub fn sync(
    http: &reqwest::blocking::Client,
    mods_dir: &Path,
    mc: &str,
    modrinth: &[String],
    local: &[std::path::PathBuf],
    report: &Reporter,
) -> Result<()> {
    std::fs::create_dir_all(mods_dir)?;
    report(Event::Stage("Checking mods".into()));

    let mut slugs = vec!["fabric-api".to_string()];
    for s in modrinth {
        let s = s.trim().to_lowercase();
        if !s.is_empty() && !slugs.contains(&s) {
            slugs.push(s);
        }
    }

    let mut wanted = BTreeSet::new();
    let mut downloads = vec![];
    for slug in &slugs {
        match newest_file(http, slug, mc) {
            Ok(Some((ver, f))) => {
                report(Event::Log(format!("[mods] {slug} {ver}")));
                wanted.insert(f.filename.clone());
                downloads.push(Download {
                    url: f.url,
                    path: mods_dir.join(&f.filename),
                    sha1: Some(f.hashes.sha1),
                    size: Some(f.size),
                    executable: false,
                });
            }
            Ok(None) if slug == "fabric-api" => bail!("Fabric API has no build for {mc} yet"),
            Ok(None) => report(Event::Log(format!("[mods] {slug}: no Fabric build for {mc}, skipped"))),
            Err(e) if slug == "fabric-api" => return Err(e.context("looking up Fabric API")),
            Err(e) => report(Event::Log(format!("[mods] {slug}: lookup failed ({e:#}), skipped"))),
        }
    }

    for jar in local {
        let name = jar
            .file_name()
            .and_then(|n| n.to_str())
            .context("bad local mod path")?
            .to_string();
        if !jar.exists() {
            report(Event::Log(format!("[mods] local mod not found: {}", jar.display())));
            continue;
        }
        std::fs::copy(jar, mods_dir.join(&name))
            .with_context(|| format!("copying {}", jar.display()))?;
        report(Event::Log(format!("[mods] local {name}")));
        wanted.insert(name);
    }

    // Remove files we installed earlier that are no longer wanted (old versions, toggled off).
    for old in load_managed(mods_dir).difference(&wanted) {
        let p = mods_dir.join(old);
        if p.exists() {
            std::fs::remove_file(&p)?;
            report(Event::Log(format!("[mods] removed {old}")));
        }
    }

    net::download_all(http, downloads, 8, report)?;
    std::fs::write(mods_dir.join(MANAGED), serde_json::to_string_pretty(&wanted)?)?;
    Ok(())
}
