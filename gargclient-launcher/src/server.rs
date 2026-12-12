//! Singleplayer for Garg Rust: runs Mojang's official server on this computer for one world,
//! connects Garg Rust to it, and shuts it down when Garg Rust closes.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::auth::Account;
use crate::config::Config;
use crate::net::{self, Download};
use crate::paths::Paths;
use crate::progress::{Event, Reporter};
use crate::version::{self, JavaVersion};
use crate::java;

pub const EULA_URL: &str = "https://aka.ms/MinecraftEULA";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldInfo {
    pub name: String,
    pub gamemode: String, // survival | creative | adventure
    pub difficulty: String,
    pub cheats: bool,
    #[serde(default)]
    pub seed: String,
}

pub fn worlds_dir(paths: &Paths) -> PathBuf {
    paths.root.join("worlds")
}

/// Folder-safe version of a world name.
pub fn folder_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() { "World".into() } else { s }
}

pub fn list_worlds(paths: &Paths) -> Vec<WorldInfo> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(worlds_dir(paths)) {
        for e in rd.flatten() {
            let meta = e.path().join("garg-world.json");
            if let Ok(t) = std::fs::read_to_string(meta) {
                if let Ok(w) = serde_json::from_str::<WorldInfo>(&t) {
                    out.push(w);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn create_world(paths: &Paths, info: &WorldInfo) -> Result<()> {
    let dir = worlds_dir(paths).join(folder_name(&info.name));
    if dir.join("garg-world.json").exists() {
        bail!("a world called '{}' already exists", info.name);
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("garg-world.json"), serde_json::to_string_pretty(info)?)?;
    Ok(())
}

pub fn delete_world(paths: &Paths, name: &str) -> Result<()> {
    let dir = worlds_dir(paths).join(folder_name(name));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("deleting {}", dir.display()))?;
    }
    Ok(())
}

fn free_port() -> Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn write_properties(dir: &Path, info: &WorldInfo, port: u16) -> Result<()> {
    let file = dir.join("server.properties");
    let first_time = !dir.join("world").exists();
    let mut props = vec![
        ("server-ip".to_string(), "127.0.0.1".to_string()),
        ("server-port".into(), port.to_string()),
        ("online-mode".into(), "false".into()),
        // Garg Rust's chat isn't signed; allow it on your own world.
        ("enforce-secure-profile".into(), "false".into()),
        ("motd".into(), format!("GargClient - {}", info.name)),
        ("gamemode".into(), info.gamemode.clone()),
        ("force-gamemode".into(), "true".into()),
        ("difficulty".into(), info.difficulty.clone()),
        ("spawn-protection".into(), "0".into()),
        ("max-players".into(), "4".into()),
        ("view-distance".into(), "8".into()),
        ("simulation-distance".into(), "6".into()),
        ("level-name".into(), "world".into()),
    ];
    if first_time && !info.seed.trim().is_empty() {
        props.push(("level-seed".into(), info.seed.trim().into()));
    }
    let mut text = String::from("# Written by GargClient for singleplayer\n");
    for (k, v) in props {
        text.push_str(&format!("{k}={v}\n"));
    }
    std::fs::write(file, text)?;
    Ok(())
}

/// Download (or verify) the official server jar and the Java runtime it needs.
fn prepare_server(paths: &Paths, cfg: &Config, report: &Reporter) -> Result<(PathBuf, PathBuf)> {
    let http = net::client()?;
    let mc = cfg.minecraft_version.trim();
    report(Event::Stage(format!("Getting the Minecraft {mc} server")));
    let v = version::vanilla(&http, paths, mc)?;
    let server = v.downloads.get("server").context("this version has no server download")?;
    let jar = paths.version_dir(mc).join(format!("server-{mc}.jar"));
    net::download_all(
        &http,
        vec![Download {
            url: server.url.clone(),
            path: jar.clone(),
            sha1: server.sha1.clone(),
            size: server.size,
            executable: false,
        }],
        1,
        report,
    )?;
    let java = match &cfg.java_path {
        Some(p) if !p.as_os_str().is_empty() => p.clone(),
        _ => {
            let want = v.java_version.clone().unwrap_or(JavaVersion {
                component: "java-runtime-epsilon".into(),
                major_version: 25,
            });
            java::ensure_runtime(&http, paths, &want, cfg.download_threads, report)?
        }
    };
    Ok((jar, java))
}

/// A running local server. Stops itself when dropped.
pub struct LocalServer {
    child: Child,
    pub port: u16,
}

impl LocalServer {
    pub fn command(&mut self, cmd: &str) {
        if let Some(stdin) = self.child.stdin.as_mut() {
            let _ = writeln!(stdin, "{cmd}");
            let _ = stdin.flush();
        }
    }

    pub fn stop(&mut self) {
        self.command("stop");
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = self.child.kill();
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.stop();
        }
    }
}

/// Start the world's server and wait until it's ready for players.
pub fn start(paths: &Paths, cfg: &Config, world: &str, acc: &Account, report: &Reporter) -> Result<LocalServer> {
    if !cfg.eula_accepted {
        bail!("You need to accept the Minecraft EULA first (Garg Rust → Singleplayer).");
    }
    let dir = worlds_dir(paths).join(folder_name(world));
    let info: WorldInfo = serde_json::from_str(
        &std::fs::read_to_string(dir.join("garg-world.json")).context("world not found")?,
    )?;
    let (jar, java) = prepare_server(paths, cfg, report)?;
    let port = free_port()?;
    write_properties(&dir, &info, port)?;
    std::fs::write(dir.join("eula.txt"), "# Accepted in GargClient by the player\neula=true\n")?;

    report(Event::Stage(format!("Starting world '{}'", info.name)));
    let mut child = Command::new(&java)
        .args(["-Xms512M", "-Xmx2G", "-jar"])
        .arg(&jar)
        .arg("nogui")
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", java.display()))?;

    // Watch the log for "Done (…)! For help, type "help"".
    let (tx, rx) = channel::<String>();
    if let Some(out) = child.stdout.take() {
        let r = report.clone();
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(line.clone());
                r(Event::Log(format!("[world] {line}")));
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let r = report.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                r(Event::Log(format!("[world] {line}")));
            }
        });
    }
    let mut server = LocalServer { child, port };

    report(Event::Stage("Generating / loading the world…".into()));
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if Instant::now() > deadline {
            server.stop();
            bail!("the world took too long to start; see the log");
        }
        if let Ok(Some(status)) = server.child.try_wait() {
            bail!("the world server stopped ({status}); see the log");
        }
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(line) if line.contains("Done (") => break,
            Ok(line) if line.contains("Failed to bind") || line.contains("FAILED TO BIND") => {
                bail!("couldn't open a port for the world")
            }
            _ => {}
        }
    }
    if info.cheats {
        server.command(&format!("op {}", acc.name));
    }
    report(Event::Log(format!("[world] ready on 127.0.0.1:{port}")));
    Ok(server)
}

#[cfg(test)]
mod tests {
    #[test]
    fn folder_names() {
        assert_eq!(super::folder_name("My World!"), "My World_");
        assert_eq!(super::folder_name("  "), "World");
        assert_eq!(super::folder_name("../evil"), "___evil");
    }
}

#[cfg(test)]
mod lifecycle_test {
    use std::sync::{Arc, Mutex};

    /// Runs against a stand-in server jar prepared in $GARG_FAKE_HOME (see the CI-free test notes).
    #[test]
    #[ignore]
    fn start_and_stop_world() {
        let home = std::env::var("GARG_FAKE_HOME").expect("set GARG_FAKE_HOME");
        let paths = crate::paths::Paths::at(home.into()).unwrap();
        let mut cfg = crate::config::Config::default();
        cfg.eula_accepted = true;
        cfg.java_path = Some("/usr/bin/java".into());
        let info = super::WorldInfo {
            name: "Test World".into(),
            gamemode: "creative".into(),
            difficulty: "easy".into(),
            cheats: true,
            seed: "12345".into(),
        };
        let _ = super::delete_world(&paths, &info.name);
        super::create_world(&paths, &info).unwrap();
        assert_eq!(super::list_worlds(&paths).len(), 1);

        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = log.clone();
        let report: crate::progress::Reporter = Arc::new(move |e| {
            if let crate::progress::Event::Log(s) = e {
                l2.lock().unwrap().push(s);
            }
        });
        let acc = crate::auth::offline("eymen").unwrap();
        let mut srv = super::start(&paths, &cfg, "Test World", &acc, &report).unwrap();
        assert!(srv.port > 0);
        srv.stop();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let log = log.lock().unwrap().join("\n");
        println!("{log}");
        assert!(log.contains("eula=true"));
        assert!(log.contains("prop online-mode=false"));
        assert!(log.contains("prop gamemode=creative"));
        assert!(log.contains("prop level-seed=12345"));
        assert!(log.contains(&format!("prop server-port={}", srv.port)));
        assert!(log.contains("got command: op eymen"));
        assert!(log.contains("got command: stop"));
        assert!(paths.root.join("worlds/Test World/world").exists());
    }
}
