//! Mojang version JSON, Fabric profile merging, and OS rules.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::net::{self, Download};
use crate::paths::{ensure_parent, Paths};

pub const VERSION_MANIFEST: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";

// ---------- manifest ----------

#[derive(Deserialize)]
pub struct Manifest {
    pub versions: Vec<ManifestEntry>,
}

#[derive(Deserialize)]
pub struct ManifestEntry {
    pub id: String,
    pub url: String,
    pub sha1: String,
}

// ---------- version JSON ----------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionJson {
    pub id: String,
    #[serde(default)]
    pub inherits_from: Option<String>,
    #[serde(default)]
    pub main_class: String,
    #[serde(default)]
    pub arguments: Arguments,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(default)]
    pub downloads: HashMap<String, Artifact>,
    #[serde(default)]
    pub java_version: Option<JavaVersion>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    /// Pre-1.13 style; kept so old versions at least parse.
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Argument>,
    #[serde(default)]
    pub jvm: Vec<Argument>,
}

/// Either a plain string or `{ "rules": [...], "value": "x" | ["x", "y"] }`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Argument {
    Plain(String),
    Ruled { rules: Vec<Rule>, value: StringOrList },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StringOrList {
    One(String),
    Many(Vec<String>),
}

impl StringOrList {
    pub fn to_vec(&self) -> Vec<String> {
        match self {
            Self::One(s) => vec![s.clone()],
            Self::Many(v) => v.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    /// Fabric-style: maven repo base URL.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Artifact {
    #[serde(default)]
    pub path: Option<String>,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndexRef {
    pub id: String,
    pub url: String,
    pub sha1: String,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersion {
    pub component: String,
    pub major_version: u32,
}

// ---------- OS + rules ----------

pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "osx",
        _ => "linux",
    }
}

pub fn os_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86" => "x86",
        "aarch64" => "arm64",
        "arm" => "arm32",
        _ => "x86_64",
    }
}

/// Features the launcher claims to support when evaluating argument rules.
#[derive(Clone, Debug, Default)]
pub struct Features {
    pub has_custom_resolution: bool,
}

impl Features {
    fn get(&self, name: &str) -> bool {
        match name {
            "has_custom_resolution" => self.has_custom_resolution,
            // is_demo_user, quick play, etc. are never claimed.
            _ => false,
        }
    }
}

fn rule_matches(rule: &Rule, features: &Features, os: &str, arch: &str) -> bool {
    if let Some(o) = &rule.os {
        if let Some(name) = &o.name
            && name != os {
                return false;
            }
        if let Some(a) = &o.arch {
            let a = if a == "x86_64" || a == "amd64" { "x86_64" } else { a.as_str() };
            let a = if a == "aarch64" { "arm64" } else { a };
            if a != arch {
                return false;
            }
        }
        // `version` is a regex on the OS version; only used for ancient macOS/Windows quirks.
    }
    if let Some(fs) = &rule.features {
        for (k, want) in fs {
            if features.get(k) != *want {
                return false;
            }
        }
    }
    true
}

/// Mojang semantics: no rules = allowed; otherwise the last matching rule wins.
pub fn rules_allow(rules: Option<&[Rule]>, features: &Features) -> bool {
    rules_allow_on(rules, features, os_name(), os_arch())
}

pub fn rules_allow_on(rules: Option<&[Rule]>, features: &Features, os: &str, arch: &str) -> bool {
    let Some(rules) = rules else { return true };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        if rule_matches(r, features, os, arch) {
            allowed = r.action == "allow";
        }
    }
    allowed
}

// ---------- maven ----------

/// `group:artifact:version[:classifier][@ext]` -> relative path.
pub fn maven_path(coord: &str) -> Result<String> {
    let (coord, ext) = match coord.split_once('@') {
        Some((c, e)) => (c, e),
        None => (coord, "jar"),
    };
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() < 3 {
        bail!("bad maven coordinate: {coord}");
    }
    let (group, artifact, version) = (parts[0], parts[1], parts[2]);
    let file = match parts.get(3) {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{ext}"),
        None => format!("{artifact}-{version}.{ext}"),
    };
    Ok(format!("{}/{artifact}/{version}/{file}", group.replace('.', "/")))
}

/// Key used to de-duplicate libraries: group:artifact[:classifier], version ignored.
fn library_key(name: &str) -> String {
    let base = name.split('@').next().unwrap_or(name);
    let p: Vec<&str> = base.split(':').collect();
    match p.len() {
        0..=2 => base.to_string(),
        3 => format!("{}:{}", p[0], p[1]),
        _ => format!("{}:{}:{}", p[0], p[1], p[3]),
    }
}

impl Library {
    /// Where to fetch it from and where it lives on disk, if it applies to this OS.
    pub fn download(&self, libs_root: &Path) -> Result<Option<Download>> {
        if let Some(art) = self.downloads.as_ref().and_then(|d| d.artifact.as_ref()) {
            let rel = match &art.path {
                Some(p) => p.clone(),
                None => maven_path(&self.name)?,
            };
            if art.url.is_empty() {
                // Some entries ship inside other jars; nothing to fetch.
                return Ok(None);
            }
            return Ok(Some(Download {
                url: art.url.clone(),
                path: libs_root.join(rel),
                sha1: art.sha1.clone(),
                size: art.size,
                executable: false,
            }));
        }
        let rel = maven_path(&self.name)?;
        let base = self
            .url
            .clone()
            .unwrap_or_else(|| "https://libraries.minecraft.net/".into());
        let base = if base.ends_with('/') { base } else { format!("{base}/") };
        Ok(Some(Download {
            url: format!("{base}{rel}"),
            path: libs_root.join(rel),
            sha1: self.sha1.clone(),
            size: self.size,
            executable: false,
        }))
    }
}

// ---------- merging ----------

/// Apply a child profile (e.g. Fabric) on top of its parent (vanilla).
pub fn merge(parent: VersionJson, child: VersionJson) -> VersionJson {
    let mut out = parent;
    out.id = child.id;
    out.inherits_from = None;
    if !child.main_class.is_empty() {
        out.main_class = child.main_class;
    }
    // Child args go after the parent's.
    out.arguments.jvm.extend(child.arguments.jvm);
    out.arguments.game.extend(child.arguments.game);

    // Child libraries win over parent libraries with the same group:artifact.
    let child_keys: HashSet<String> = child.libraries.iter().map(|l| library_key(&l.name)).collect();
    let mut libs = child.libraries;
    libs.extend(
        out.libraries
            .into_iter()
            .filter(|l| !child_keys.contains(&library_key(&l.name))),
    );
    out.libraries = libs;

    if child.asset_index.is_some() {
        out.asset_index = child.asset_index;
    }
    if child.java_version.is_some() {
        out.java_version = child.java_version;
    }
    for (k, v) in child.downloads {
        out.downloads.insert(k, v);
    }
    if child.kind.is_some() {
        out.kind = child.kind;
    }
    out
}

// ---------- fetching ----------

fn cached_json(
    http: &reqwest::blocking::Client,
    url: &str,
    file: &Path,
    sha1: Option<&str>,
) -> Result<Value> {
    let d = Download {
        url: url.into(),
        path: file.to_path_buf(),
        sha1: sha1.map(str::to_string),
        size: None,
        executable: false,
    };
    // Unhashed files (Fabric profile) are re-fetched when possible, cached copy as fallback.
    let need = sha1.is_none() || !net::is_valid(&d);
    if need {
        match net::get_json::<Value>(http, url) {
            Ok(v) => {
                ensure_parent(file)?;
                std::fs::write(file, serde_json::to_vec_pretty(&v)?)?;
                return Ok(v);
            }
            Err(e) if !file.exists() => return Err(e),
            Err(_) => {} // offline: use the cached copy
        }
    }
    let text = std::fs::read_to_string(file)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn vanilla(http: &reqwest::blocking::Client, paths: &Paths, id: &str) -> Result<VersionJson> {
    let file = paths.version_dir(id).join(format!("{id}.json"));
    let manifest: Result<Manifest> = net::get_json(http, VERSION_MANIFEST);
    let value = match manifest {
        Ok(m) => {
            let entry = m
                .versions
                .iter()
                .find(|v| v.id == id)
                .ok_or_else(|| anyhow!("Minecraft {id} isn't in Mojang's version list"))?;
            cached_json(http, &entry.url, &file, Some(&entry.sha1))?
        }
        Err(e) if file.exists() => {
            let _ = e;
            serde_json::from_str(&std::fs::read_to_string(&file)?)?
        }
        Err(e) => return Err(e.context("fetching the version manifest")),
    };
    serde_json::from_value(value).with_context(|| format!("parsing version {id}"))
}

#[derive(Deserialize)]
struct LoaderEntry {
    version: String,
    #[serde(default)]
    stable: bool,
}

pub fn newest_fabric_loader(http: &reqwest::blocking::Client) -> Result<String> {
    let list: Vec<LoaderEntry> = net::get_json(http, &format!("{FABRIC_META}/versions/loader"))?;
    list.into_iter()
        .find(|l| l.stable)
        .map(|l| l.version)
        .ok_or_else(|| anyhow!("no stable Fabric loader found"))
}

pub fn fabric_profile(
    http: &reqwest::blocking::Client,
    paths: &Paths,
    mc: &str,
    loader: &str,
) -> Result<VersionJson> {
    let id = format!("fabric-loader-{loader}-{mc}");
    let url = format!("{FABRIC_META}/versions/loader/{mc}/{loader}/profile/json");
    let file = paths.version_dir(&id).join(format!("{id}.json"));
    let v = cached_json(http, &url, &file, None)
        .with_context(|| format!("Fabric loader {loader} for {mc}"))?;
    serde_json::from_value(v).context("parsing Fabric profile")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_paths() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.19.5").unwrap(),
            "net/fabricmc/fabric-loader/0.19.5/fabric-loader-0.19.5.jar"
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.4.1:natives-windows").unwrap(),
            "org/lwjgl/lwjgl/3.4.1/lwjgl-3.4.1-natives-windows.jar"
        );
        assert_eq!(
            maven_path("a.b:c:1@zip").unwrap(),
            "a/b/c/1/c-1.zip"
        );
    }

    #[test]
    fn rules() {
        let f = Features::default();
        let only_windows: Vec<Rule> = serde_json::from_str(
            r#"[{"action":"allow","os":{"name":"windows"}}]"#,
        )
        .unwrap();
        assert!(rules_allow_on(Some(&only_windows), &f, "windows", "x86_64"));
        assert!(!rules_allow_on(Some(&only_windows), &f, "linux", "x86_64"));

        let not_osx: Vec<Rule> = serde_json::from_str(
            r#"[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]"#,
        )
        .unwrap();
        assert!(rules_allow_on(Some(&not_osx), &f, "linux", "x86_64"));
        assert!(!rules_allow_on(Some(&not_osx), &f, "osx", "arm64"));

        let arm: Vec<Rule> = serde_json::from_str(
            r#"[{"action":"allow","os":{"name":"osx","arch":"aarch64"}}]"#,
        )
        .unwrap();
        assert!(rules_allow_on(Some(&arm), &f, "osx", "arm64"));
        assert!(!rules_allow_on(Some(&arm), &f, "osx", "x86_64"));

        let res: Vec<Rule> = serde_json::from_str(
            r#"[{"action":"allow","features":{"has_custom_resolution":true}}]"#,
        )
        .unwrap();
        assert!(!rules_allow_on(Some(&res), &f, "linux", "x86_64"));
        let f2 = Features { has_custom_resolution: true };
        assert!(rules_allow_on(Some(&res), &f2, "linux", "x86_64"));
    }

    #[test]
    fn merge_prefers_child_libraries() {
        let parent: VersionJson = serde_json::from_str(
            r#"{"id":"26.1.2","mainClass":"net.minecraft.client.main.Main",
                "arguments":{"game":["--username","${auth_player_name}"],"jvm":["-cp","${classpath}"]},
                "libraries":[{"name":"org.ow2.asm:asm:9.6","downloads":{"artifact":{"path":"org/ow2/asm/asm/9.6/asm-9.6.jar","url":"https://x/asm-9.6.jar","sha1":"aa","size":1}}},
                             {"name":"com.google.code.gson:gson:2.11.0","downloads":{"artifact":{"url":"https://x/gson.jar"}}}]}"#,
        )
        .unwrap();
        let child: VersionJson = serde_json::from_str(
            r#"{"id":"fabric-loader-0.19.5-26.1.2","inheritsFrom":"26.1.2",
                "mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
                "arguments":{"game":[],"jvm":["-DFabricMcEmu= net.minecraft.client.main.Main "]},
                "libraries":[{"name":"org.ow2.asm:asm:9.9","url":"https://maven.fabricmc.net/"},
                             {"name":"net.fabricmc:fabric-loader:0.19.5","url":"https://maven.fabricmc.net/"}]}"#,
        )
        .unwrap();
        let m = merge(parent, child);
        assert_eq!(m.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");
        let names: Vec<_> = m.libraries.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "org.ow2.asm:asm:9.9",
                "net.fabricmc:fabric-loader:0.19.5",
                "com.google.code.gson:gson:2.11.0"
            ]
        );
        assert_eq!(m.arguments.jvm.len(), 3);
        let d = m.libraries[0].download(Path::new("/libs")).unwrap().unwrap();
        assert_eq!(d.url, "https://maven.fabricmc.net/org/ow2/asm/asm/9.9/asm-9.9.jar");
    }
}
