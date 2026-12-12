//! Block models and textures, read at runtime from the player's own Minecraft client jar
//! (downloaded by the launcher from Mojang). Nothing from the game is shipped with Garg Rust.
//!
//! Supports the vanilla resource formats: blockstates (variants + multipart), block models
//! with parents, texture variables, elements, element rotation, face UVs/rotation, cullface
//! and tintindex. Variant x/y rotation is applied; uvlock is ignored.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

pub const TILE: u32 = 16;
pub const ATLAS_TILES: u32 = 64; // 64x64 tiles of 16px = 1024x1024
pub const ATLAS_SIZE: u32 = TILE * ATLAS_TILES;

/// Where resource files come from: a jar (zip) or a folder laid out the same way.
pub enum Source {
    Zip(HashMap<String, Vec<u8>>),
    Dir(std::path::PathBuf),
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, String> {
        if path.is_dir() {
            return Ok(Source::Dir(path.to_path_buf()));
        }
        let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut files = HashMap::new();
        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else { continue };
            let Ok(name) = entry.name() else { continue };
            let name = name.to_string();
            let wanted = name.starts_with("assets/minecraft/blockstates/")
                || name.starts_with("assets/minecraft/models/block/")
                || name.starts_with("assets/minecraft/textures/block/");
            if !wanted || entry.is_dir() {
                continue;
            }
            let mut buf = Vec::with_capacity(entry.size() as usize);
            if entry.read_to_end(&mut buf).is_ok() {
                files.insert(name, buf);
            }
        }
        Ok(Source::Zip(files))
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        match self {
            Source::Zip(m) => m.get(rel).cloned(),
            Source::Dir(d) => std::fs::read(d.join(rel)).ok(),
        }
    }

    fn json(&self, rel: &str) -> Option<Value> {
        serde_json::from_slice(&self.read(rel)?).ok()
    }
}

/// Strip "minecraft:" and return the path part.
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Dir {
    pub const ALL: [Dir; 6] = [Dir::Down, Dir::Up, Dir::North, Dir::South, Dir::West, Dir::East];
    fn parse(s: &str) -> Option<Dir> {
        Some(match s {
            "down" | "bottom" => Dir::Down,
            "up" | "top" => Dir::Up,
            "north" => Dir::North,
            "south" => Dir::South,
            "west" => Dir::West,
            "east" => Dir::East,
            _ => return None,
        })
    }
    pub fn offset(self) -> [i32; 3] {
        match self {
            Dir::Down => [0, -1, 0],
            Dir::Up => [0, 1, 0],
            Dir::North => [0, 0, -1],
            Dir::South => [0, 0, 1],
            Dir::West => [-1, 0, 0],
            Dir::East => [1, 0, 0],
        }
    }
    fn from_vec(v: [f32; 3]) -> Dir {
        let [x, y, z] = v;
        if y.abs() >= x.abs() && y.abs() >= z.abs() {
            if y > 0.0 { Dir::Up } else { Dir::Down }
        } else if x.abs() >= z.abs() {
            if x > 0.0 { Dir::East } else { Dir::West }
        } else if z > 0.0 {
            Dir::South
        } else {
            Dir::North
        }
    }
}

/// A quad in block space (0..1), ready to mesh.
#[derive(Clone, Debug)]
pub struct Quad {
    pub pos: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4], // atlas UVs (0..1)
    pub cull: Option<Dir>,
    pub tint: bool,
    pub shade: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Baked {
    pub quads: Vec<Quad>,
    /// Hides the neighbor's touching face (a full, opaque cube).
    pub occludes: bool,
    pub translucent: bool,
    pub tint: [u8; 3],
    /// Fluid to draw in this block ("water" / "lava"), with its level.
    pub fluid: Option<(FluidKind, u8)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidKind {
    Water,
    Lava,
}

pub struct Atlas {
    pub pixels: Vec<u8>, // RGBA, ATLAS_SIZE²
    slots: HashMap<String, (u32, bool)>, // texture path -> (slot, fully opaque)
    next: u32,
}

impl Atlas {
    fn new() -> Self {
        let mut a = Atlas { pixels: vec![0; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize], slots: HashMap::new(), next: 0 };
        // Slot 0: "missing texture" checker.
        let mut px = vec![0u8; (TILE * TILE * 4) as usize];
        for y in 0..TILE {
            for x in 0..TILE {
                let on = (x / 8 + y / 8) % 2 == 0;
                let i = ((y * TILE + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(if on { &[200, 0, 200, 255] } else { &[20, 20, 20, 255] });
            }
        }
        a.put(0, &px);
        a.slots.insert("__missing".into(), (0, true));
        a.next = 1;
        a
    }

    fn put(&mut self, slot: u32, px: &[u8]) {
        let (tx, ty) = (slot % ATLAS_TILES, slot / ATLAS_TILES);
        for y in 0..TILE {
            let dst = (((ty * TILE + y) * ATLAS_SIZE + tx * TILE) * 4) as usize;
            let src = (y * TILE * 4) as usize;
            self.pixels[dst..dst + (TILE * 4) as usize].copy_from_slice(&px[src..src + (TILE * 4) as usize]);
        }
    }

    /// UV rect (u0, v0, u1, v1) in atlas space for a slot.
    fn rect(slot: u32) -> [f32; 4] {
        let s = ATLAS_SIZE as f32;
        let (tx, ty) = ((slot % ATLAS_TILES) as f32, (slot / ATLAS_TILES) as f32);
        let t = TILE as f32;
        [tx * t / s, ty * t / s, (tx + 1.0) * t / s, (ty + 1.0) * t / s]
    }
}

pub struct Assets {
    src: Source,
    pub atlas: Atlas,
    models: HashMap<String, Option<Arc<ResolvedModel>>>,
    blockstates: HashMap<String, Option<Value>>,
    pub atlas_dirty: bool,
}

#[derive(Debug)]
struct ResolvedModel {
    textures: HashMap<String, String>,
    elements: Vec<Value>,
}

/// Face shading like the vanilla look: top brightest, bottom darkest.
fn shade_for(d: Dir) -> f32 {
    match d {
        Dir::Up => 1.0,
        Dir::Down => 0.5,
        Dir::North | Dir::South => 0.8,
        Dir::West | Dir::East => 0.6,
    }
}

fn tint_for(id: &str) -> [u8; 3] {
    if id.contains("water") {
        [63, 118, 228]
    } else if id == "birch_leaves" {
        [128, 167, 85]
    } else if id == "spruce_leaves" {
        [97, 153, 97]
    } else if id.contains("leaves") || id.contains("vine") {
        [119, 171, 47]
    } else {
        [145, 189, 89]
    }
}

fn is_translucent_id(id: &str) -> bool {
    id == "water" || id == "ice" || id.contains("stained_glass") || id == "slime_block" || id == "honey_block" || id == "nether_portal"
}

impl Assets {
    pub fn new(src: Source) -> Self {
        Assets { src, atlas: Atlas::new(), models: HashMap::new(), blockstates: HashMap::new(), atlas_dirty: true }
    }

    /// Put a texture in the atlas (first 16x16 frame), returning (slot, opaque).
    fn texture(&mut self, tex: &str) -> (u32, bool) {
        let path = short(tex).to_string();
        if let Some(s) = self.atlas.slots.get(&path) {
            return *s;
        }
        let rel = format!("assets/minecraft/textures/{path}.png");
        let res = self.src.read(&rel).and_then(|bytes| image::load_from_memory(&bytes).ok()).map(|img| {
            let img = img.to_rgba8();
            let w = img.width().max(1);
            // Animated textures are tall strips: use the top square frame.
            let frame = image::imageops::crop_imm(&img, 0, 0, w, w.min(img.height())).to_image();
            image::imageops::resize(&frame, TILE, TILE, image::imageops::FilterType::Nearest)
        });
        let entry = match res {
            Some(px) if self.atlas.next < ATLAS_TILES * ATLAS_TILES => {
                let opaque = px.pixels().all(|p| p[3] == 255);
                let slot = self.atlas.next;
                self.atlas.next += 1;
                self.atlas.put(slot, px.as_raw());
                self.atlas_dirty = true;
                (slot, opaque)
            }
            _ => (0, true),
        };
        self.atlas.slots.insert(path, entry);
        entry
    }

    fn model(&mut self, name: &str) -> Option<Arc<ResolvedModel>> {
        let name = short(name).to_string();
        if let Some(m) = self.models.get(&name) {
            return m.clone();
        }
        // Walk the parent chain; children override textures, nearest elements win.
        let mut textures: HashMap<String, String> = HashMap::new();
        let mut elements: Option<Vec<Value>> = None;
        let mut cur = Some(name.clone());
        let mut depth = 0;
        while let Some(n) = cur.take() {
            depth += 1;
            if depth > 16 || n.starts_with("builtin/") {
                break;
            }
            let Some(v) = self.src.json(&format!("assets/minecraft/models/{n}.json")) else { break };
            if let Some(t) = v.get("textures").and_then(Value::as_object) {
                for (k, val) in t {
                    if let Some(s) = val.as_str() {
                        textures.entry(k.clone()).or_insert_with(|| s.to_string());
                    }
                }
            }
            if elements.is_none() {
                if let Some(e) = v.get("elements").and_then(Value::as_array) {
                    elements = Some(e.clone());
                }
            }
            cur = v.get("parent").and_then(Value::as_str).map(|p| short(p).to_string());
        }
        let res = elements.map(|elements| Arc::new(ResolvedModel { textures, elements }));
        self.models.insert(name, res.clone());
        res
    }

    fn resolve_tex(textures: &HashMap<String, String>, r: &str) -> Option<String> {
        let mut cur = r.to_string();
        for _ in 0..8 {
            match cur.strip_prefix('#') {
                Some(var) => cur = textures.get(var)?.clone(),
                None => return Some(cur),
            }
        }
        None
    }

    fn blockstate(&mut self, id: &str) -> Option<Value> {
        if let Some(v) = self.blockstates.get(id) {
            return v.clone();
        }
        let v = self.src.json(&format!("assets/minecraft/blockstates/{id}.json"));
        self.blockstates.insert(id.to_string(), v.clone());
        v
    }

    /// Which models (with x/y rotation) a block state uses.
    fn models_for(&mut self, id: &str, props: &HashMap<&str, &str>) -> Vec<(String, i32, i32)> {
        let Some(bs) = self.blockstate(id) else { return vec![] };
        let pick = |v: &Value| -> Option<(String, i32, i32)> {
            let v = if let Some(arr) = v.as_array() { arr.first()? } else { v };
            Some((
                v.get("model")?.as_str()?.to_string(),
                v.get("x").and_then(Value::as_i64).unwrap_or(0) as i32,
                v.get("y").and_then(Value::as_i64).unwrap_or(0) as i32,
            ))
        };
        let matches = |cond: &Value| -> bool {
            let check = |obj: &serde_json::Map<String, Value>| {
                obj.iter().all(|(k, want)| {
                    let have = props.get(k.as_str()).copied().unwrap_or("");
                    let want = match want {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    want.split('|').any(|w| w == have)
                })
            };
            match cond {
                Value::Object(o) => {
                    if let Some(Value::Array(any)) = o.get("OR") {
                        any.iter().any(|c| c.as_object().is_some_and(&check))
                    } else if let Some(Value::Array(all)) = o.get("AND") {
                        all.iter().all(|c| c.as_object().is_some_and(&check))
                    } else {
                        check(o)
                    }
                }
                _ => true,
            }
        };
        if let Some(vars) = bs.get("variants").and_then(Value::as_object) {
            // Best match: every listed property equals the state's value.
            for (key, v) in vars {
                let ok = key.is_empty()
                    || key.split(',').all(|kv| {
                        let mut it = kv.splitn(2, '=');
                        let (k, val) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                        props.get(k).copied() == Some(val)
                    });
                if ok {
                    return pick(v).into_iter().collect();
                }
            }
            return vars.values().next().and_then(pick).into_iter().collect();
        }
        if let Some(parts) = bs.get("multipart").and_then(Value::as_array) {
            return parts
                .iter()
                .filter(|p| p.get("when").is_none_or(&matches))
                .filter_map(|p| p.get("apply").and_then(pick))
                .collect();
        }
        vec![]
    }

    /// Bake a block state into quads.
    pub fn bake(&mut self, id: &str, props: &HashMap<&str, &str>) -> Baked {
        let mut out = Baked { tint: tint_for(id), translucent: is_translucent_id(id), ..Default::default() };
        if id == "water" || id == "lava" || props.get("waterlogged") == Some(&"true") {
            let kind = if id == "lava" { FluidKind::Lava } else { FluidKind::Water };
            let level = props.get("level").and_then(|l| l.parse().ok()).unwrap_or(0);
            out.fluid = Some((kind, level));
            if id == "water" || id == "lava" {
                out.translucent = id == "water";
                return out;
            }
        }
        let models = self.models_for(id, props);
        let mut full_cube = false;
        let mut all_opaque = true;
        for (mname, rx, ry) in &models {
            let Some(model) = self.model(mname) else { continue };
            if model.elements.len() == 1 {
                let e = &model.elements[0];
                let from = vec3(e.get("from"));
                let to = vec3(e.get("to"));
                full_cube = from == [0.0; 3] && to == [16.0; 3] && e.get("faces").and_then(Value::as_object).is_some_and(|f| f.len() == 6);
            }
            for e in model.elements.clone() {
                let from = vec3(e.get("from"));
                let to = vec3(e.get("to"));
                let rot = e.get("rotation");
                let Some(faces) = e.get("faces").and_then(Value::as_object) else { continue };
                for (fname, face) in faces {
                    let Some(dir) = Dir::parse(fname) else { continue };
                    let tex_ref = face.get("texture").and_then(Value::as_str).unwrap_or("#missing");
                    let tex = Self::resolve_tex(&model.textures, tex_ref).unwrap_or_else(|| "__missing".into());
                    let (slot, opaque) = self.texture(&tex);
                    all_opaque &= opaque;
                    let uv = face.get("uv").and_then(Value::as_array).map(|a| {
                        let f = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                        [f(0), f(1), f(2), f(3)]
                    }).unwrap_or_else(|| default_uv(dir, from, to));
                    let uv_rot = face.get("rotation").and_then(Value::as_i64).unwrap_or(0) as i32;
                    let cull = face.get("cullface").and_then(Value::as_str).and_then(Dir::parse);
                    let tint = face.get("tintindex").is_some();
                    let mut corners = face_corners(dir, from, to);
                    if let Some(r) = rot {
                        rotate_element(&mut corners, r);
                    }
                    for c in corners.iter_mut() {
                        *c = rotate_variant(*c, *rx, *ry);
                    }
                    let cull = cull.map(|d| {
                        let o = d.offset();
                        Dir::from_vec(rotate_variant_dir([o[0] as f32, o[1] as f32, o[2] as f32], *rx, *ry))
                    });
                    let normal = normal_of(&corners);
                    let rect = Atlas::rect(slot);
                    out.quads.push(Quad {
                        pos: corners,
                        uv: face_uvs(rect, uv, uv_rot),
                        cull,
                        tint,
                        shade: shade_for(Dir::from_vec(normal)),
                    });
                }
            }
        }
        out.occludes = models.len() == 1 && full_cube && all_opaque && !out.translucent;
        out
    }

    /// Atlas UV rect for a fluid's still texture.
    pub fn fluid_rect(&mut self, kind: FluidKind) -> [f32; 4] {
        let (slot, _) = self.texture(match kind {
            FluidKind::Water => "block/water_still",
            FluidKind::Lava => "block/lava_still",
        });
        Atlas::rect(slot)
    }
}

fn vec3(v: Option<&Value>) -> [f32; 3] {
    let a = v.and_then(Value::as_array);
    let f = |i: usize| a.and_then(|a| a.get(i)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    [f(0), f(1), f(2)]
}

/// Vanilla's default UVs when a face doesn't list them.
fn default_uv(d: Dir, f: [f32; 3], t: [f32; 3]) -> [f32; 4] {
    match d {
        Dir::Down => [f[0], 16.0 - t[2], t[0], 16.0 - f[2]],
        Dir::Up => [f[0], f[2], t[0], t[2]],
        Dir::North => [16.0 - t[0], 16.0 - t[1], 16.0 - f[0], 16.0 - f[1]],
        Dir::South => [f[0], 16.0 - t[1], t[0], 16.0 - f[1]],
        Dir::West => [f[2], 16.0 - t[1], t[2], 16.0 - f[1]],
        Dir::East => [16.0 - t[2], 16.0 - t[1], 16.0 - f[2], 16.0 - f[1]],
    }
}

/// Corners TL, BL, BR, TR (as seen from outside) in block space 0..1.
fn face_corners(d: Dir, f: [f32; 3], t: [f32; 3]) -> [[f32; 3]; 4] {
    let (x0, y0, z0) = (f[0] / 16.0, f[1] / 16.0, f[2] / 16.0);
    let (x1, y1, z1) = (t[0] / 16.0, t[1] / 16.0, t[2] / 16.0);
    match d {
        Dir::North => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        Dir::South => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
        Dir::West => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        Dir::East => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
        Dir::Up => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        Dir::Down => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
    }
}

fn face_uvs(rect: [f32; 4], uv: [f32; 4], rot: i32) -> [[f32; 2]; 4] {
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * (t / 16.0);
    let (u0, v0) = (lerp(rect[0], rect[2], uv[0]), lerp(rect[1], rect[3], uv[1]));
    let (u1, v1) = (lerp(rect[0], rect[2], uv[2]), lerp(rect[1], rect[3], uv[3]));
    let mut c = [[u0, v0], [u0, v1], [u1, v1], [u1, v0]];
    let steps = ((rot / 90) % 4 + 4) % 4;
    c.rotate_left(steps as usize);
    c
}

fn rotate_element(c: &mut [[f32; 3]; 4], r: &Value) {
    let origin = vec3(r.get("origin"));
    let o = [origin[0] / 16.0, origin[1] / 16.0, origin[2] / 16.0];
    let angle = r.get("angle").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let a = angle.to_radians();
    let (s, co) = (a.sin(), a.cos());
    let axis = r.get("axis").and_then(Value::as_str).unwrap_or("y");
    for p in c.iter_mut() {
        let (x, y, z) = (p[0] - o[0], p[1] - o[1], p[2] - o[2]);
        let (nx, ny, nz) = match axis {
            "x" => (x, y * co - z * s, y * s + z * co),
            "z" => (x * co - y * s, x * s + y * co, z),
            _ => (x * co + z * s, y, -x * s + z * co),
        };
        *p = [nx + o[0], ny + o[1], nz + o[2]];
    }
}

/// Variant rotation: x first, then y, around the block center (clockwise like vanilla).
fn rotate_variant(p: [f32; 3], rx: i32, ry: i32) -> [f32; 3] {
    let c = [p[0] - 0.5, p[1] - 0.5, p[2] - 0.5];
    let r = rotate_variant_dir(c, rx, ry);
    [r[0] + 0.5, r[1] + 0.5, r[2] + 0.5]
}

fn rotate_variant_dir(mut v: [f32; 3], rx: i32, ry: i32) -> [f32; 3] {
    for _ in 0..((rx / 90).rem_euclid(4)) {
        // x rotation by +90: y -> -z
        v = [v[0], v[2], -v[1]];
    }
    for _ in 0..((ry / 90).rem_euclid(4)) {
        // y rotation by +90 (clockwise from above): north -> east
        v = [-v[2], v[1], v[0]];
    }
    v
}

fn normal_of(c: &[[f32; 3]; 4]) -> [f32; 3] {
    let a = [c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]];
    let b = [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]];
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_turns_north_to_east() {
        let v = rotate_variant_dir([0.0, 0.0, -1.0], 0, 90);
        assert_eq!(Dir::from_vec(v), Dir::East);
        let v = rotate_variant_dir([0.0, 1.0, 0.0], 90, 0);
        assert_eq!(Dir::from_vec(v), Dir::North);
    }

    #[test]
    fn normals_point_outward() {
        for d in Dir::ALL {
            let c = face_corners(d, [0.0; 3], [16.0; 3]);
            assert_eq!(Dir::from_vec(normal_of(&c)), d, "{d:?}");
        }
    }
}
