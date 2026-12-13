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
    #[serde(default, rename = "type")]
    pub kind: String,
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
    /// Pre-1.13 style: one string of game arguments.
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
    /// Mojang's log4j config (it also turns off the Log4Shell lookups on old versions).
    #[serde(default)]
    pub logging: Option<Logging>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Logging {
    #[serde(default)]
    pub client: Option<LoggingClient>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoggingClient {
    pub argument: String,
    pub file: LoggingFile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoggingFile {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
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
    /// Old versions (before 1.19): OS name -> classifier of a jar of native files to unpack.
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub extract: Option<Extract>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: Option<HashMap<String, Artifact>>,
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
        // Old natives-only entries (e.g. lwjgl-platform) have classifiers but no main jar.
        if let Some(d) = &self.downloads
            && d.artifact.is_none()
        {
            return Ok(None);
        }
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

impl Library {
    /// The jar of native files to unpack for this OS, for versions before 1.19.
    pub fn native_download(&self, libs_root: &Path, os: &str, arch: &str) -> Result<Option<Download>> {
        let Some(classifier) = self.natives.as_ref().and_then(|n| n.get(os)) else {
            return Ok(None);
        };
        let bits = if arch.contains("64") || arch == "x86_64" || arch == "arm64" { "64" } else { "32" };
        let classifier = classifier.replace("${arch}", bits);
        let Some(art) = self
            .downloads
            .as_ref()
            .and_then(|d| d.classifiers.as_ref())
            .and_then(|c| c.get(&classifier))
        else {
            return Ok(None);
        };
        let rel = match &art.path {
            Some(p) => p.clone(),
            None => {
                let base = self.name.split('@').next().unwrap_or(&self.name);
                maven_path(&format!("{base}:{classifier}"))?
            }
        };
        Ok(Some(Download {
            url: art.url.clone(),
            path: libs_root.join(rel),
            sha1: art.sha1.clone(),
            size: art.size,
            executable: false,
        }))
    }

    pub fn native_excludes(&self) -> Vec<String> {
        self.extract.as_ref().map(|e| e.exclude.clone()).unwrap_or_default()
    }
}

/// Unpack a natives jar into `dir`, skipping META-INF and the library's own excludes.
pub fn extract_natives(jar: &Path, dir: &Path, exclude: &[String]) -> Result<()> {
    let file = std::fs::File::open(jar).with_context(|| format!("opening {}", jar.display()))?;
    let mut zip = zip::ZipArchive::new(file).with_context(|| format!("reading {}", jar.display()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(name) = entry.enclosed_name() else { continue };
        let name_str = name.to_string_lossy().replace('\\', "/");
        if entry.is_dir()
            || name_str.starts_with("META-INF/")
            || exclude.iter().any(|e| name_str.starts_with(e.as_str()))
        {
            continue;
        }
        let out = dir.join(&name);
        ensure_parent(&out)?;
        let mut f = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut f)?;
    }
    Ok(())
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

/// Minecraft releases the launcher can start, newest first: every full release from 1.8 on.
/// Cached so the version picker works offline.
pub fn release_versions(http: &reqwest::blocking::Client, paths: &Paths) -> Result<Vec<String>> {
    let file = paths.versions().join("release-list.json");
    let fresh: Result<Manifest> = net::get_json(http, VERSION_MANIFEST);
    let list: Vec<String> = match fresh {
        Ok(m) => {
            let mut out = vec![];
            for v in m.versions {
                if v.kind != "release" {
                    continue;
                }
                let stop = v.id == "1.8";
                out.push(v.id);
                if stop {
                    break; // older than 1.8 needs a different asset layout
                }
            }
            ensure_parent(&file)?;
            std::fs::write(&file, serde_json::to_vec(&out)?)?;
            out
        }
        Err(e) => match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text)?,
            Err(_) => return Err(e.context("fetching the version list")),
        },
    };
    Ok(list)
}

/// Whether Fabric has a loader for this Minecraft version (1.14 and newer).
pub fn fabric_supports(http: &reqwest::blocking::Client, mc: &str) -> Result<bool> {
    let list: Vec<Value> = net::get_json(http, &format!("{FABRIC_META}/versions/loader/{mc}"))?;
    Ok(!list.is_empty())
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

    #[test]
    fn legacy_natives() {
        // Trimmed from Mojang's 1.8.9 version file.
        let v: VersionJson = serde_json::from_str(
            r#"{"id":"1.8.9","mainClass":"net.minecraft.client.main.Main",
                "minecraftArguments":"--username ${auth_player_name} --version ${version_name} --userProperties ${user_properties}",
                "logging":{"client":{"argument":"-Dlog4j.configurationFile=${path}",
                    "file":{"id":"client-1.7.xml","url":"https://x/client-1.7.xml","sha1":"ab"}}},
                "libraries":[
                  {"name":"org.lwjgl.lwjgl:lwjgl-platform:2.9.4-nightly-20150209",
                   "natives":{"linux":"natives-linux","osx":"natives-osx","windows":"natives-windows"},
                   "extract":{"exclude":["META-INF/"]},
                   "downloads":{"classifiers":{
                     "natives-windows":{"path":"org/lwjgl/lwjgl/lwjgl-platform/2.9.4-nightly-20150209/lwjgl-platform-2.9.4-nightly-20150209-natives-windows.jar","url":"https://l/w.jar","sha1":"1","size":1},
                     "natives-linux":{"path":"p/linux.jar","url":"https://l/l.jar"}}}},
                  {"name":"tv.twitch:twitch-platform:6.5",
                   "natives":{"windows":"natives-windows-${arch}"},
                   "downloads":{"classifiers":{"natives-windows-64":{"path":"t/64.jar","url":"https://t/64.jar"},
                                               "natives-windows-32":{"path":"t/32.jar","url":"https://t/32.jar"}}}},
                  {"name":"com.mojang:netty:1.6",
                   "downloads":{"artifact":{"path":"com/mojang/netty/1.6/netty-1.6.jar","url":"https://l/n.jar","sha1":"2","size":2}}}
                ]}"#,
        )
        .unwrap();
        let root = Path::new("/libs");
        // natives-only entries have no main jar to put on the classpath
        assert!(v.libraries[0].download(root).unwrap().is_none());
        let n = v.libraries[0].native_download(root, "windows", "x86_64").unwrap().unwrap();
        assert!(n.url.ends_with("/w.jar"));
        assert!(n.path.ends_with("lwjgl-platform-2.9.4-nightly-20150209-natives-windows.jar"));
        assert_eq!(v.libraries[0].native_excludes(), vec!["META-INF/".to_string()]);
        // ${arch} picks the 64-bit jar on 64-bit systems
        let t = v.libraries[1].native_download(root, "windows", "x86_64").unwrap().unwrap();
        assert!(t.url.ends_with("/64.jar"));
        assert!(v.libraries[1].native_download(root, "osx", "x86_64").unwrap().is_none());
        // ordinary libraries are unchanged
        assert!(v.libraries[2].download(root).unwrap().unwrap().url.ends_with("/n.jar"));
        assert!(v.libraries[2].native_download(root, "windows", "x86_64").unwrap().is_none());
        assert_eq!(v.logging.unwrap().client.unwrap().file.id, "client-1.7.xml");
    }

    #[test]
    fn natives_are_unpacked_without_meta_inf() {
        let dir = std::env::temp_dir().join(format!("cc-natives-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("n.jar");
        {
            let f = std::fs::File::create(&jar).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let o = zip::write::SimpleFileOptions::default();
            use std::io::Write;
            z.start_file("lwjgl64.dll", o).unwrap();
            z.write_all(b"dll").unwrap();
            z.start_file("META-INF/MANIFEST.MF", o).unwrap();
            z.write_all(b"m").unwrap();
            z.start_file("skipme/x.txt", o).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        let out = dir.join("out");
        extract_natives(&jar, &out, &["skipme/".to_string()]).unwrap();
        assert_eq!(std::fs::read(out.join("lwjgl64.dll")).unwrap(), b"dll");
        assert!(!out.join("META-INF").exists());
        assert!(!out.join("skipme").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

}
