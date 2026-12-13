//! Installs everything a version needs, builds the java command line, and runs the game.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Context, Result};

use crate::auth::Account;
use crate::config::Config;
use crate::net::{self, Download};
use crate::paths::Paths;
use crate::progress::{Event, Reporter};
use crate::version::{self, Argument, Features, JavaVersion, VersionJson};
use crate::{assets, java, mods, updater};

pub struct Prepared {
    pub version: VersionJson,
    pub java: PathBuf,
    pub classpath: Vec<PathBuf>,
    pub game_dir: PathBuf,
    pub natives_dir: PathBuf,
    /// `-Dlog4j.configurationFile=...` for this version, if Mojang provides one.
    pub log_config: Option<String>,
}

/// Download/verify the version, libraries, assets, Java and mods.
pub fn prepare(paths: &Paths, cfg: &Config, report: &Reporter) -> Result<Prepared> {
    let http = net::client()?;
    let mc = cfg.minecraft_version.trim();
    let threads = cfg.download_threads;

    // Fabric when it supports this version and the player hasn't picked vanilla.
    let use_fabric = !cfg.vanilla
        && match version::fabric_supports(&http, mc) {
            Ok(yes) => yes,
            // Offline: trust a cached Fabric profile if there is one.
            Err(_) => mc == crate::config::DEFAULT_MC_VERSION,
        };
    report(Event::Stage(if use_fabric {
        format!("Resolving Minecraft {mc} + Fabric")
    } else {
        format!("Resolving Minecraft {mc}")
    }));
    let vanilla = version::vanilla(&http, paths, mc)?;
    let merged = if use_fabric {
        let loader = if cfg.fabric_loader.trim().is_empty() {
            version::newest_fabric_loader(&http)?
        } else {
            cfg.fabric_loader.trim().to_string()
        };
        let fabric = version::fabric_profile(&http, paths, mc, &loader)?;
        version::merge(vanilla, fabric)
    } else {
        vanilla
    };
    report(Event::Log(format!("[launcher] profile {}", merged.id)));

    // Client jar + libraries
    report(Event::Stage("Downloading game and libraries".into()));
    let client = merged
        .downloads
        .get("client")
        .context("version has no client download")?;
    let client_jar = paths.version_dir(mc).join(format!("{mc}.jar"));
    let mut files = vec![Download {
        url: client.url.clone(),
        path: client_jar.clone(),
        sha1: client.sha1.clone(),
        size: client.size,
        executable: false,
    }];
    let features = feature_flags(cfg);
    let mut classpath = vec![];
    let mut seen = HashSet::new();
    let mut natives = vec![];
    for lib in &merged.libraries {
        if !version::rules_allow(lib.rules.as_deref(), &features) {
            continue;
        }
        if let Some(d) = lib.download(&paths.libraries())?
            && seen.insert(d.path.clone()) {
                classpath.push(d.path.clone());
                files.push(d);
            }
        // Before 1.19, native files ship in separate jars that have to be unpacked.
        if let Some(d) = lib.native_download(&paths.libraries(), version::os_name(), version::os_arch())? {
            natives.push((d.path.clone(), lib.native_excludes()));
            files.push(d);
        }
    }
    classpath.push(client_jar);

    // Mojang's log4j config for this version (it also blocks the Log4Shell lookups on old versions).
    let mut log_config = None;
    if let Some(client) = merged.logging.as_ref().and_then(|l| l.client.as_ref()) {
        let path = paths.assets().join("log_configs").join(&client.file.id);
        files.push(Download {
            url: client.file.url.clone(),
            path: path.clone(),
            sha1: client.file.sha1.clone(),
            size: client.file.size,
            executable: false,
        });
        log_config = Some(client.argument.replace("${path}", &path.to_string_lossy()));
    }
    net::download_all(&http, files, threads, report)?;

    // Assets
    if let Some(index) = &merged.asset_index {
        report(Event::Stage("Downloading assets".into()));
        let objects = assets::asset_downloads(&http, paths, index)?;
        net::download_all(&http, objects, threads, report)?;
    }

    // Java
    let java = match &cfg.java_path {
        Some(p) if !p.as_os_str().is_empty() => {
            if !p.exists() {
                bail!("java_path {} doesn't exist", p.display());
            }
            p.clone()
        }
        _ => {
            let want = merged.java_version.clone().unwrap_or(JavaVersion {
                component: "java-runtime-epsilon".into(),
                major_version: 25,
            });
            java::ensure_runtime(&http, paths, &want, threads, report)?
        }
    };

    // Mods: the CoreClient mod comes from the newest GitHub release when one is set up,
    // otherwise from the jar paths the user added. It only exists for 26.1.x.
    let instance = cfg.instance_for_version();
    let game_dir = paths.instance(&instance);
    let mut local = if cfg.has_coreclient_mod() { cfg.local_mods.clone() } else { vec![] };
    if use_fabric && cfg.has_coreclient_mod() && !cfg.update_repo.trim().is_empty() {
        let got = updater::latest(&http, &cfg.update_repo)
            .and_then(|rel| updater::ensure_mod_jar(&http, &rel, &paths.root.join("mod-cache")));
        match got {
            Ok(Some(jar)) => {
                report(Event::Log(format!("[update] using CoreClient mod {}", jar.display())));
                local.retain(|p| {
                    let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                    !n.starts_with("gargclient") && !n.starts_with("coreclient")
                });
                local.push(jar);
            }
            Ok(None) => report(Event::Log("[update] latest release has no mod jar; using local jars".into())),
            Err(e) => report(Event::Log(format!("[update] couldn't get the mod from GitHub ({e:#}); using local jars"))),
        }
    }
    if use_fabric {
        let mut wanted = cfg.enabled_mods_for_version();
        if crate::optimizer::Preset::from_config(&cfg.optimizer) != crate::optimizer::Preset::Off {
            for (slug, _, _) in crate::optimizer::PERF_MODS {
                // A mod the player switched off on the Mods page stays off.
                if !wanted.iter().any(|m| m == slug) && cfg.mod_enabled(slug) {
                    wanted.push(slug.to_string());
                }
            }
        }
        mods::sync(&http, &paths.mods_dir(&instance), mc, &wanted, &cfg.pins_for_version(), &local, report)?;
    }

    let natives_dir = paths.natives_dir(&merged.id);
    std::fs::create_dir_all(&natives_dir)?;
    for (jar, exclude) in &natives {
        version::extract_natives(jar, &natives_dir, exclude)?;
    }
    std::fs::create_dir_all(&game_dir)?;

    Ok(Prepared { version: merged, java, classpath, game_dir, natives_dir, log_config })
}

fn feature_flags(cfg: &Config) -> Features {
    Features { has_custom_resolution: cfg.resolution.is_some() }
}

/// JVM flags tuned for a smooth client (G1 with short pauses).
pub fn tuned_jvm_flags(memory_mb: u32) -> Vec<String> {
    let mem = memory_mb.max(1024);
    vec![
        format!("-Xmx{mem}M"),
        format!("-Xms{}M", (mem / 2).max(512)),
        "-XX:+UseG1GC".into(),
        "-XX:+UnlockExperimentalVMOptions".into(),
        "-XX:G1NewSizePercent=20".into(),
        "-XX:G1ReservePercent=20".into(),
        "-XX:MaxGCPauseMillis=50".into(),
        "-XX:G1HeapRegionSize=32M".into(),
        "-XX:+DisableExplicitGC".into(),
    ]
}

fn expand(args: &[Argument], features: &Features, vars: &HashMap<&str, String>) -> Vec<String> {
    let mut out = vec![];
    for a in args {
        let values = match a {
            Argument::Plain(s) => vec![s.clone()],
            Argument::Ruled { rules, value } => {
                if !version::rules_allow(Some(rules), features) {
                    continue;
                }
                value.to_vec()
            }
        };
        out.extend(values.into_iter().map(|v| substitute(&v, vars)));
    }
    out
}

fn substitute(s: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let key = &after[..end];
                match vars.get(key) {
                    Some(v) => out.push_str(v),
                    None => {
                        out.push_str("${");
                        out.push_str(key);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The full argument list (without the java executable itself).
pub fn build_args(p: &Prepared, cfg: &Config, paths: &Paths, acc: &Account) -> Vec<String> {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let cp = p
        .classpath
        .iter()
        .map(|x| x.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(sep);
    let (w, h) = cfg.resolution.unwrap_or((854, 480));
    let assets_index = p
        .version
        .asset_index
        .as_ref()
        .map(|a| a.id.clone())
        .or_else(|| p.version.assets.clone())
        .unwrap_or_default();

    let vars: HashMap<&str, String> = HashMap::from([
        ("auth_player_name", acc.name.clone()),
        ("auth_uuid", acc.uuid.clone()),
        ("auth_access_token", acc.access_token.clone()),
        ("auth_xuid", acc.xuid.clone()),
        ("clientid", cfg.client_id().unwrap_or_default()),
        ("user_type", if acc.offline { "legacy".into() } else { "msa".into() }),
        ("user_properties", "{}".into()),
        ("auth_session", format!("token:{}:{}", acc.access_token, acc.uuid)),
        ("version_name", p.version.id.clone()),
        ("version_type", "CoreClient".into()),
        ("game_directory", p.game_dir.to_string_lossy().into_owned()),
        ("assets_root", paths.assets().to_string_lossy().into_owned()),
        ("game_assets", paths.assets().to_string_lossy().into_owned()),
        ("assets_index_name", assets_index),
        ("natives_directory", p.natives_dir.to_string_lossy().into_owned()),
        ("library_directory", paths.libraries().to_string_lossy().into_owned()),
        ("classpath_separator", sep.into()),
        ("classpath", cp.clone()),
        ("launcher_name", "coreclient-launcher".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
        ("resolution_width", w.to_string()),
        ("resolution_height", h.to_string()),
    ]);
    let features = feature_flags(cfg);

    let mut args = tuned_jvm_flags(cfg.memory_mb);
    args.extend(crate::optimizer::jvm_flags(crate::optimizer::Preset::from_config(&cfg.optimizer)));
    if p.version.arguments.jvm.is_empty() {
        // Very old versions have no jvm section.
        args.push(format!("-Djava.library.path={}", vars["natives_directory"]));
        args.push("-cp".into());
        args.push(cp);
    } else {
        args.extend(expand(&p.version.arguments.jvm, &features, &vars));
    }
    // Belt and braces against Log4Shell on old versions, on top of Mojang's config file.
    args.push("-Dlog4j2.formatMsgNoLookups=true".into());
    if let Some(log) = &p.log_config {
        args.push(log.clone());
    }
    args.extend(cfg.extra_jvm_args.iter().cloned());
    args.push(p.version.main_class.clone());

    if let Some(legacy) = &p.version.minecraft_arguments {
        args.extend(legacy.split_whitespace().map(|a| substitute(a, &vars)));
    }
    args.extend(expand(&p.version.arguments.game, &features, &vars));
    args
}

/// Start the game and stream its output. Returns the exit code.
pub fn run(
    p: &Prepared,
    cfg: &Config,
    paths: &Paths,
    acc: &Account,
    report: &Reporter,
    stop: &AtomicBool,
) -> Result<i32> {
    let args = build_args(p, cfg, paths, acc);
    let shown: Vec<String> = args
        .iter()
        .map(|a| if a == &acc.access_token && !acc.offline { "<token>".into() } else { a.clone() })
        .collect();
    report(Event::Log(format!("[launcher] {} {}", p.java.display(), shown.join(" "))));
    report(Event::Stage(format!("Running {} as {}", p.version.id, acc.name)));

    let mut cmd = Command::new(&p.java);
    cmd.args(&args).current_dir(&p.game_dir).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // With the optimizer on, Windows gives the game more CPU time than background apps.
        const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
        if crate::optimizer::Preset::from_config(&cfg.optimizer) != crate::optimizer::Preset::Off {
            cmd.creation_flags(ABOVE_NORMAL_PRIORITY_CLASS);
        }
    }
    let mut child = cmd.spawn().with_context(|| format!("starting {}", p.java.display()))?;

    let mut readers = vec![];
    if let Some(out) = child.stdout.take() {
        let r = report.clone();
        readers.push(std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                r(Event::Log(line));
            }
        }));
    }
    if let Some(err) = child.stderr.take() {
        let r = report.clone();
        readers.push(std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                r(Event::Log(line));
            }
        }));
    }
    report(Event::Running(true));
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if stop.load(Ordering::Relaxed) {
            report(Event::Log("[launcher] stopping the game".into()));
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    report(Event::Running(false));
    for t in readers {
        let _ = t.join();
    }
    let code = status.code().unwrap_or(-1);
    report(Event::Stage(format!("Game exited with code {code}")));
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitution() {
        let vars = HashMap::from([("a", "1".to_string()), ("b", "two".to_string())]);
        assert_eq!(substitute("${a}-${b}", &vars), "1-two");
        assert_eq!(substitute("-Dx=${missing}", &vars), "-Dx=${missing}");
        assert_eq!(substitute("plain", &vars), "plain");
        assert_eq!(substitute("broken ${a", &vars), "broken ${a");
    }

    #[test]
    fn args_from_profile() {
        let v: VersionJson = serde_json::from_str(r#"{
            "id":"fabric-loader-0.19.5-26.1.2","mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
            "assetIndex":{"id":"30","url":"u","sha1":"s"},
            "arguments":{
              "jvm":[{"rules":[{"action":"allow","os":{"name":"osx"}}],"value":["-XstartOnFirstThread"]},
                     "-Djava.library.path=${natives_directory}","-cp","${classpath}"],
              "game":["--username","${auth_player_name}","--assetIndex","${assets_index_name}",
                      {"rules":[{"action":"allow","features":{"has_custom_resolution":true}}],
                       "value":["--width","${resolution_width}","--height","${resolution_height}"]},
                      {"rules":[{"action":"allow","features":{"is_demo_user":true}}],"value":"--demo"}]}}"#).unwrap();
        let paths = Paths { root: PathBuf::from("/data") };
        let p = Prepared {
            version: v,
            java: PathBuf::from("java"),
            classpath: vec![PathBuf::from("/a.jar"), PathBuf::from("/b.jar")],
            game_dir: PathBuf::from("/game"),
            natives_dir: PathBuf::from("/nat"),
            log_config: None,
        };
        let mut cfg = Config::default();
        cfg.resolution = Some((1280, 720));
        let acc = crate::auth::offline("Steve").unwrap();
        let args = build_args(&p, &cfg, &paths, &acc);
        assert!(args.contains(&"-Djava.library.path=/nat".to_string()));
        assert!(!args.contains(&"--demo".to_string()));
        assert!(args.windows(2).any(|w| w[0] == "--width" && w[1] == "1280"));
        assert!(args.windows(2).any(|w| w[0] == "--assetIndex" && w[1] == "30"));
        let main = args.iter().position(|a| a.ends_with("KnotClient")).unwrap();
        let cp = args.iter().position(|a| a == "-cp").unwrap();
        assert!(cp < main, "jvm args must come before the main class");
        assert_eq!(args[0], "-Xmx4096M");
        if !cfg!(target_os = "macos") {
            assert!(!args.contains(&"-XstartOnFirstThread".to_string()));
        }
    }

    #[test]
    fn legacy_game_arguments() {
        let v: VersionJson = serde_json::from_str(
            r#"{"id":"1.8.9","mainClass":"net.minecraft.client.main.Main",
                "minecraftArguments":"--username ${auth_player_name} --session ${auth_session} --userProperties ${user_properties} --gameDir ${game_directory}"}"#,
        )
        .unwrap();
        let p = Prepared {
            version: v,
            java: PathBuf::from("java"),
            classpath: vec![PathBuf::from("/a.jar")],
            game_dir: PathBuf::from("/g"),
            natives_dir: PathBuf::from("/nat"),
            log_config: Some("-Dlog4j.configurationFile=/cfg.xml".into()),
        };
        let cfg = Config::default();
        let paths = Paths::at(std::env::temp_dir().join("cc-legacy-args")).unwrap();
        let acc = Account {
            name: "Steve".into(),
            uuid: "u".into(),
            access_token: "t".into(),
            expires_at: 0,
            xuid: String::new(),
            refresh_token: None,
            offline: true,
        };
        let args = build_args(&p, &cfg, &paths, &acc);
        let main = args.iter().position(|a| a == "net.minecraft.client.main.Main").unwrap();
        // old versions get the library path and classpath added for them
        assert!(args[..main].iter().any(|a| a == "-Djava.library.path=/nat"));
        assert!(args[..main].iter().any(|a| a == "-Dlog4j2.formatMsgNoLookups=true"));
        assert!(args[..main].iter().any(|a| a == "-Dlog4j.configurationFile=/cfg.xml"));
        assert_eq!(
            &args[main + 1..],
            ["--username", "Steve", "--session", "token:t:u", "--userProperties", "{}", "--gameDir", "/g"]
        );
    }

}

