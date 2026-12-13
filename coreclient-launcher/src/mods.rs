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
/// What the launcher installed last time, by Modrinth slug, so the Mods page can show versions.
pub const INSTALLED: &str = ".coreclient-mods.json";

#[derive(Deserialize)]
struct MrVersion {
    #[serde(default)]
    id: String,
    version_number: String,
    version_type: String,
    #[serde(default)]
    date_published: String,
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
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub display_categories: Vec<String>,
    #[serde(default)]
    pub date_modified: String,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<SearchHit>,
    #[serde(default)]
    total_hits: u64,
}

/// How search results are ordered: (Modrinth index, label).
pub const SORTS: &[(&str, &str)] = &[
    ("relevance", "Relevance"),
    ("downloads", "Downloads"),
    ("follows", "Follows"),
    ("updated", "Recently updated"),
    ("newest", "Newest"),
];

pub const PAGE: usize = 20;

/// One page of Fabric mods on Modrinth that have a build for `mc`, plus the total number of matches.
pub fn search(
    http: &reqwest::blocking::Client,
    query: &str,
    mc: &str,
    sort: &str,
    offset: usize,
) -> Result<(Vec<SearchHit>, u64)> {
    let facets = format!(r#"[["categories:fabric"],["versions:{mc}"],["project_type:mod"]]"#);
    // "Relevance" with no query is meaningless, so it falls back to the most downloaded.
    let index = if sort == "relevance" && query.trim().is_empty() { "downloads" } else { sort };
    let url = format!(
        "{MODRINTH}/search?query={}&facets={}&index={index}&limit={PAGE}&offset={offset}",
        urlencoding::encode(query.trim()),
        urlencoding::encode(&facets)
    );
    let r: SearchResponse = net::get_json(http, &url).context("searching Modrinth")?;
    Ok((r.hits, r.total_hits))
}

#[derive(Clone, Debug, Deserialize)]
pub struct License {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// A Modrinth project page.
#[derive(Clone, Debug, Deserialize)]
pub struct Project {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// The long description, in Markdown.
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub followers: u64,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub license: Option<License>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub issues_url: Option<String>,
    #[serde(default)]
    pub wiki_url: Option<String>,
    #[serde(default)]
    pub discord_url: Option<String>,
}

/// A build of a mod for one Minecraft version.
#[derive(Clone, Debug)]
pub struct VersionInfo {
    pub id: String,
    pub number: String,
    /// "release", "beta" or "alpha"
    pub kind: String,
    pub date: String,
}

pub fn project(http: &reqwest::blocking::Client, slug: &str) -> Result<Project> {
    net::get_json(http, &format!("{MODRINTH}/project/{}", urlencoding::encode(slug)))
        .with_context(|| format!("loading {slug} from Modrinth"))
}

/// Several projects in one request (for the installed list). Missing slugs are left out.
pub fn projects(http: &reqwest::blocking::Client, slugs: &[String]) -> Result<Vec<Project>> {
    if slugs.is_empty() {
        return Ok(vec![]);
    }
    let ids = serde_json::to_string(slugs)?;
    net::get_json(http, &format!("{MODRINTH}/projects?ids={}", urlencoding::encode(&ids)))
        .context("loading mods from Modrinth")
}

fn fabric_versions(http: &reqwest::blocking::Client, slug: &str, mc: &str) -> Result<Vec<MrVersion>> {
    let loaders = urlencoding::encode(r#"["fabric"]"#);
    let versions = urlencoding::encode(&format!(r#"["{mc}"]"#)).into_owned();
    let url = format!(
        "{MODRINTH}/project/{}/version?loaders={loaders}&game_versions={versions}",
        urlencoding::encode(slug)
    );
    net::get_json(http, &url)
}

/// Fabric builds of a mod for `mc`, newest first.
pub fn versions(http: &reqwest::blocking::Client, slug: &str, mc: &str) -> Result<Vec<VersionInfo>> {
    Ok(fabric_versions(http, slug, mc)?
        .into_iter()
        .map(|v| VersionInfo { id: v.id, number: v.version_number, kind: v.version_type, date: v.date_published })
        .collect())
}

/// What `sync` installed for one Modrinth mod.
#[derive(Clone, Debug, Default, serde::Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    pub file: String,
    #[serde(default)]
    pub version_id: String,
}

/// The mods `sync` installed into `mods_dir`, by slug.
pub fn installed(mods_dir: &Path) -> std::collections::BTreeMap<String, Installed> {
    std::fs::read_to_string(mods_dir.join(INSTALLED))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// A jar in the mods folder that the launcher didn't put there (the player dropped it in by hand).
/// Disabled ones end in `.jar.disabled`, the same convention other launchers use.
#[derive(Clone, Debug, PartialEq)]
pub struct LooseJar {
    pub name: String,
    pub enabled: bool,
}

pub fn loose_jars(mods_dir: &Path, skip: &BTreeSet<String>) -> Vec<LooseJar> {
    let managed = load_managed(mods_dir);
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(mods_dir) else { return out };
    for e in rd.flatten() {
        let file = e.file_name().to_string_lossy().into_owned();
        let (name, enabled) = if let Some(n) = file.strip_suffix(".disabled") {
            (n.to_string(), false)
        } else {
            (file.clone(), true)
        };
        if !name.ends_with(".jar") || managed.contains(&name) || skip.contains(&name) {
            continue;
        }
        out.push(LooseJar { name, enabled });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Turn a hand-added jar on or off by renaming it to/from `.jar.disabled`.
pub fn set_loose_enabled(mods_dir: &Path, name: &str, on: bool) -> Result<()> {
    let jar = mods_dir.join(name);
    let off = mods_dir.join(format!("{name}.disabled"));
    let (from, to) = if on { (off, jar) } else { (jar, off) };
    if from.exists() {
        std::fs::rename(&from, &to).with_context(|| format!("renaming {}", from.display()))?;
    }
    Ok(())
}

/// The file to install for a mod: the pinned build if there is one, else the newest release
/// (or the newest beta/alpha when there is no release). Returns (version number, version id, file).
fn pick_file(
    http: &reqwest::blocking::Client,
    slug: &str,
    mc: &str,
    pin: Option<&str>,
) -> Result<Option<(String, String, MrFile)>> {
    let list = fabric_versions(http, slug, mc)?;
    let pinned = pin.and_then(|id| list.iter().position(|v| v.id == id));
    let pick = pinned
        .or_else(|| list.iter().position(|v| v.version_type == "release"))
        .or(if list.is_empty() { None } else { Some(0) });
    let Some(i) = pick else { return Ok(None) };
    let v = list.into_iter().nth(i).unwrap();
    let mut files = v.files;
    if files.is_empty() {
        return Ok(None);
    }
    let idx = files.iter().position(|f| f.primary).unwrap_or(0);
    Ok(Some((v.version_number, v.id, files.swap_remove(idx))))
}

fn load_managed(mods: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(mods.join(MANAGED))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Sync the mods folder. `fabric-api` is always included. `pins` maps a slug to the Modrinth version id
/// the player chose; other mods get their newest build.
pub fn sync(
    http: &reqwest::blocking::Client,
    mods_dir: &Path,
    mc: &str,
    modrinth: &[String],
    pins: &std::collections::BTreeMap<String, String>,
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
    let mut record = std::collections::BTreeMap::new();
    let mut downloads = vec![];
    for slug in &slugs {
        match pick_file(http, slug, mc, pins.get(slug).map(|s| s.as_str())) {
            Ok(Some((ver, id, f))) => {
                report(Event::Log(format!("[mods] {slug} {ver}")));
                wanted.insert(f.filename.clone());
                record.insert(slug.clone(), Installed { version: ver, file: f.filename.clone(), version_id: id });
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
        // A copy the player switched off in the mods folder stays off.
        let _ = std::fs::remove_file(mods_dir.join(format!("{name}.disabled")));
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
    std::fs::write(mods_dir.join(INSTALLED), serde_json::to_string_pretty(&record)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_jars_skip_managed_and_toggle_by_renaming() {
        let dir = std::env::temp_dir().join(format!("cc-loose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANAGED), r#"["sodium.jar"]"#).unwrap();
        for f in ["sodium.jar", "mine.jar", "old.jar.disabled", "notes.txt"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let skip: BTreeSet<String> = ["coreclient.jar".to_string()].into();
        let got = loose_jars(&dir, &skip);
        assert_eq!(
            got,
            vec![LooseJar { name: "mine.jar".into(), enabled: true }, LooseJar { name: "old.jar".into(), enabled: false }]
        );
        set_loose_enabled(&dir, "mine.jar", false).unwrap();
        set_loose_enabled(&dir, "old.jar", true).unwrap();
        assert!(dir.join("mine.jar.disabled").exists() && !dir.join("mine.jar").exists());
        assert!(dir.join("old.jar").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
