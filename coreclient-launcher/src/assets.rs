//! Game assets (sounds, languages, ...), stored by hash like the official launcher does.

use std::collections::HashMap;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::net::{self, Download};
use crate::paths::{ensure_parent, Paths};
use crate::version::AssetIndexRef;

pub const RESOURCES: &str = "https://resources.download.minecraft.net";

#[derive(Deserialize)]
struct AssetIndex {
    objects: HashMap<String, AssetObject>,
}

#[derive(Deserialize)]
struct AssetObject {
    hash: String,
    size: u64,
}

/// Fetch the asset index and return every object as a download.
pub fn asset_downloads(
    http: &reqwest::blocking::Client,
    paths: &Paths,
    index: &AssetIndexRef,
) -> Result<Vec<Download>> {
    let index_file = paths.assets().join("indexes").join(format!("{}.json", index.id));
    let idx = Download {
        url: index.url.clone(),
        path: index_file.clone(),
        sha1: Some(index.sha1.clone()),
        size: index.size,
        executable: false,
    };
    if !net::is_valid(&idx) {
        let bytes = http
            .get(&index.url)
            .send()
            .and_then(|r| r.error_for_status())
            .with_context(|| format!("fetching asset index {}", index.id))?
            .bytes()?;
        ensure_parent(&index_file)?;
        std::fs::write(&index_file, &bytes)?;
    }
    let parsed: AssetIndex = serde_json::from_str(&std::fs::read_to_string(&index_file)?)
        .context("parsing asset index")?;

    let objects = paths.assets().join("objects");
    let mut seen = std::collections::HashSet::new();
    Ok(parsed
        .objects
        .into_values()
        .filter(|o| seen.insert(o.hash.clone()))
        .map(|o| {
            let prefix = &o.hash[..2];
            Download {
                url: format!("{RESOURCES}/{prefix}/{}", o.hash),
                path: objects.join(prefix).join(&o.hash),
                sha1: Some(o.hash.clone()),
                size: Some(o.size),
                executable: false,
            }
        })
        .collect())
}
