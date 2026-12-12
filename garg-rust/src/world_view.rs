//! Keeps meshes for the chunks around the player up to date, on a background thread.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use azalea::core::position::{ChunkPos, ChunkSectionBlockPos};
use azalea::world::World;
use parking_lot::{Mutex, RwLock};

use crate::mesh::{self, Column, MeshData, ModelCache};

pub const RENDER_DISTANCE: i32 = 8;

/// Something that can give a chunk column (the server's world, or the demo world).
pub trait WorldSource: Send + Sync {
    fn loaded(&self, cx: i32, cz: i32) -> bool;
    /// Copy a column and its 1-block border. None if the column itself isn't loaded.
    fn column(&self, cx: i32, cz: i32) -> Option<Column>;
}

pub struct AzaleaSource(pub Arc<RwLock<World>>);

impl WorldSource for AzaleaSource {
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.0.read().chunks.get(&ChunkPos::new(cx, cz)).is_some()
    }

    fn column(&self, cx: i32, cz: i32) -> Option<Column> {
        // Grab the chunk handles quickly, then read them without holding the world lock.
        let (min_y, height, chunks) = {
            let w = self.0.read();
            let min_y = w.chunks.min_y();
            let height = w.chunks.height() as usize;
            let mut chunks = HashMap::new();
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if let Some(c) = w.chunks.get(&ChunkPos::new(cx + dx, cz + dz)) {
                        chunks.insert((dx, dz), c);
                    }
                }
            }
            (min_y, height, chunks)
        };
        chunks.get(&(0, 0))?;
        let mut col = Column::new(cx, cz, min_y, height);
        for ((dx, dz), chunk) in chunks {
            let chunk = chunk.read();
            // Which local x/z of this neighbor fall inside our 18x18 window.
            let xs: Vec<(i32, u8)> = match dx {
                -1 => vec![(-1, 15)],
                1 => vec![(16, 0)],
                _ => (0..16).map(|x| (x, x as u8)).collect(),
            };
            let zs: Vec<(i32, u8)> = match dz {
                -1 => vec![(-1, 15)],
                1 => vec![(16, 0)],
                _ => (0..16).map(|z| (z, z as u8)).collect(),
            };
            for (si, section) in chunk.sections.iter().enumerate() {
                if section.block_count == 0 {
                    continue;
                }
                for ly in 0..16u8 {
                    let y = si as i32 * 16 + ly as i32;
                    if y >= height as i32 {
                        break;
                    }
                    for &(x, lx) in &xs {
                        for &(z, lz) in &zs {
                            let s = section.get_block_state(ChunkSectionBlockPos::new(lx, ly, lz));
                            let id = s.id() as u32;
                            if id != 0 {
                                col.set(x, y, z, id);
                            }
                        }
                    }
                }
            }
        }
        Some(col)
    }
}

/// Mesh updates for the renderer: Some = new mesh, None = unload.
pub type MeshUpdate = ((i32, i32), Option<(i32, MeshData)>); // ((cx, cz), (min_y, mesh))

pub struct Mesher {
    pub source: Arc<Mutex<Option<Arc<dyn WorldSource>>>>,
    pub center: Arc<Mutex<(i32, i32)>>,
    pub dirty: Arc<Mutex<HashSet<(i32, i32)>>>,
    pub out: Arc<Mutex<Vec<MeshUpdate>>>,
    pub atlas: Arc<Mutex<Option<Vec<u8>>>>,
}

impl Mesher {
    pub fn start(cache: ModelCache) -> Arc<Mesher> {
        let m = Arc::new(Mesher {
            source: Arc::new(Mutex::new(None)),
            center: Arc::new(Mutex::new((0, 0))),
            dirty: Arc::new(Mutex::new(HashSet::new())),
            out: Arc::new(Mutex::new(vec![])),
            atlas: Arc::new(Mutex::new(None)),
        });
        let me = m.clone();
        std::thread::Builder::new()
            .name("garg-mesher".into())
            .spawn(move || me.run(cache))
            .expect("spawn mesher");
        m
    }

    /// Mark a block's column (and the neighbor columns it borders) for rebuilding.
    pub fn block_changed(&self, x: i32, z: i32) {
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let mut d = self.dirty.lock();
        d.insert((cx, cz));
        let (lx, lz) = (x.rem_euclid(16), z.rem_euclid(16));
        if lx == 0 { d.insert((cx - 1, cz)); }
        if lx == 15 { d.insert((cx + 1, cz)); }
        if lz == 0 { d.insert((cx, cz - 1)); }
        if lz == 15 { d.insert((cx, cz + 1)); }
    }

    pub fn chunk_arrived(&self, cx: i32, cz: i32) {
        let mut d = self.dirty.lock();
        for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            d.insert((cx + dx, cz + dz));
        }
    }

    fn run(&self, mut cache: ModelCache) {
        let mut meshed: HashSet<(i32, i32)> = HashSet::new();
        let mut last_source: usize = 0;
        loop {
            let source = self.source.lock().clone();
            let Some(source) = source else {
                if !meshed.is_empty() {
                    let mut out = self.out.lock();
                    for k in meshed.drain() {
                        out.push((k, None));
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            // New world (reconnect, dimension change): drop everything.
            let id = Arc::as_ptr(&source) as *const () as usize;
            if id != last_source {
                last_source = id;
                let mut out = self.out.lock();
                for k in meshed.drain() {
                    out.push((k, None));
                }
            }
            let (pcx, pcz) = *self.center.lock();
            let r = RENDER_DISTANCE;

            // Unload far columns.
            let far: Vec<_> = meshed
                .iter()
                .copied()
                .filter(|(x, z)| (x - pcx).abs() > r + 1 || (z - pcz).abs() > r + 1)
                .collect();
            if !far.is_empty() {
                let mut out = self.out.lock();
                for k in far {
                    meshed.remove(&k);
                    out.push((k, None));
                }
            }

            // Build the nearest missing/dirty columns first.
            let dirty: HashSet<(i32, i32)> = std::mem::take(&mut *self.dirty.lock());
            let mut todo: Vec<(i32, i32)> = vec![];
            for dx in -r..=r {
                for dz in -r..=r {
                    let k = (pcx + dx, pcz + dz);
                    if (!meshed.contains(&k) || dirty.contains(&k)) && source.loaded(k.0, k.1) {
                        todo.push(k);
                    }
                }
            }
            // Keep dirty ones we didn't get to.
            todo.sort_by_key(|(x, z)| (x - pcx).pow(2) + (z - pcz).pow(2));
            let budget = 6;
            for k in todo.iter().skip(budget) {
                if dirty.contains(k) {
                    self.dirty.lock().insert(*k);
                }
            }
            let mut built = 0;
            for k in todo.into_iter().take(budget) {
                if let Some(col) = source.column(k.0, k.1) {
                    let data = mesh::build(&col, &mut cache);
                    self.out.lock().push((k, Some((col.min_y, data))));
                    meshed.insert(k);
                    built += 1;
                }
            }
            if cache.assets.atlas_dirty {
                cache.assets.atlas_dirty = false;
                *self.atlas.lock() = Some(cache.assets.atlas.pixels.clone());
            }
            if built == 0 {
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }
}
