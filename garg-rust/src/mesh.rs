//! Turns chunk columns into triangle meshes (with hidden-face culling).

use std::collections::HashMap;

use azalea::block::BlockState;

use crate::assets::{Assets, Baked, FluidKind};

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [u8; 4],
}

#[derive(Default)]
pub struct MeshData {
    pub opaque: Vec<Vertex>,
    pub opaque_idx: Vec<u32>,
    pub trans: Vec<Vertex>,
    pub trans_idx: Vec<u32>,
}

/// A copy of one chunk column plus a 1-block border from its neighbors.
/// Indexed [x + 1][y][z + 1] for x, z in -1..=16.
pub struct Column {
    pub cx: i32,
    pub cz: i32,
    pub min_y: i32,
    pub height: usize,
    pub states: Vec<u32>, // 18 * height * 18, 0 = air / unknown
}

impl Column {
    pub fn new(cx: i32, cz: i32, min_y: i32, height: usize) -> Self {
        Column { cx, cz, min_y, height, states: vec![0; 18 * height * 18] }
    }
    #[inline]
    pub fn idx(&self, x: i32, y: i32, z: i32) -> usize {
        ((x + 1) as usize * self.height + y as usize) * 18 + (z + 1) as usize
    }
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        if y < 0 || y >= self.height as i32 {
            return 0;
        }
        self.states[self.idx(x, y, z)]
    }
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, z: i32, s: u32) {
        let i = self.idx(x, y, z);
        self.states[i] = s;
    }
}

/// Baked models cached per block state id.
pub struct ModelCache {
    pub assets: Assets,
    baked: HashMap<u32, std::sync::Arc<Baked>>,
}

impl ModelCache {
    pub fn new(assets: Assets) -> Self {
        ModelCache { assets, baked: HashMap::new() }
    }

    pub fn get(&mut self, id: u32) -> std::sync::Arc<Baked> {
        if let Some(b) = self.baked.get(&id) {
            return b.clone();
        }
        let baked = match BlockState::try_from(id) {
            Ok(state) if !state.is_air() => {
                let block: Box<dyn azalea::block::BlockTrait> = state.into();
                let props = block.property_map();
                self.assets.bake(block.id(), &props)
            }
            _ => Baked::default(),
        };
        let arc = std::sync::Arc::new(baked);
        self.baked.insert(id, arc.clone());
        arc
    }
}

fn mul(c: [u8; 3], shade: f32, tint: bool) -> [u8; 4] {
    let base = if tint { c } else { [255, 255, 255] };
    [
        (base[0] as f32 * shade) as u8,
        (base[1] as f32 * shade) as u8,
        (base[2] as f32 * shade) as u8,
        255,
    ]
}

fn push_quad(v: &mut Vec<Vertex>, idx: &mut Vec<u32>, pos: [[f32; 3]; 4], uv: [[f32; 2]; 4], color: [u8; 4]) {
    let base = v.len() as u32;
    for i in 0..4 {
        v.push(Vertex { pos: pos[i], uv: uv[i], color });
    }
    idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Build the mesh for a column. Positions are relative to the column's origin
/// (x = cx*16, y = min_y, z = cz*16).
pub fn build(col: &Column, cache: &mut ModelCache) -> MeshData {
    let mut out = MeshData::default();
    for x in 0..16 {
        for z in 0..16 {
            for y in 0..col.height as i32 {
                let id = col.get(x, y, z);
                if id == 0 {
                    continue;
                }
                let model = cache.get(id);
                let (fx, fy, fz) = (x as f32, y as f32, z as f32);
                for q in &model.quads {
                    if let Some(d) = q.cull {
                        let o = d.offset();
                        let n = col.get(x + o[0], y + o[1], z + o[2]);
                        if n != 0 && cache.get(n).occludes {
                            continue;
                        }
                    }
                    let pos = q.pos.map(|p| [p[0] + fx, p[1] + fy, p[2] + fz]);
                    let color = mul(model.tint, q.shade, q.tint);
                    if model.translucent {
                        push_quad(&mut out.trans, &mut out.trans_idx, pos, q.uv, color);
                    } else {
                        push_quad(&mut out.opaque, &mut out.opaque_idx, pos, q.uv, color);
                    }
                }
                if let Some((kind, level)) = model.fluid {
                    fluid(col, cache, x, y, z, kind, level, &mut out);
                }
            }
        }
    }
    out
}

fn fluid(col: &Column, cache: &mut ModelCache, x: i32, y: i32, z: i32, kind: FluidKind, level: u8, out: &mut MeshData) {
    let rect = cache.assets.fluid_rect(kind);
    let same = |cache: &mut ModelCache, id: u32| id != 0 && cache.get(id).fluid.is_some_and(|(k, _)| k == kind);
    let above_same = same(cache, col.get(x, y + 1, z));
    let h = if above_same { 1.0 } else if level == 0 { 0.875 } else { (8 - level.min(7)) as f32 / 9.0 };
    let (fx, fy, fz) = (x as f32, y as f32, z as f32);
    let uv = [[rect[0], rect[1]], [rect[0], rect[3]], [rect[2], rect[3]], [rect[2], rect[1]]];
    let tint = if kind == FluidKind::Water { [63, 118, 228] } else { [255, 255, 255] };
    let alpha = if kind == FluidKind::Water { 190 } else { 255 };
    let col_of = |shade: f32| {
        [(tint[0] as f32 * shade) as u8, (tint[1] as f32 * shade) as u8, (tint[2] as f32 * shade) as u8, alpha]
    };
    let (v, idx) = if kind == FluidKind::Water { (&mut out.trans, &mut out.trans_idx) } else { (&mut out.opaque, &mut out.opaque_idx) };
    if !above_same {
        let p = [[fx, fy + h, fz], [fx, fy + h, fz + 1.0], [fx + 1.0, fy + h, fz + 1.0], [fx + 1.0, fy + h, fz]];
        push_quad(v, idx, p, uv, col_of(1.0));
    }
    // Sides facing air (not other fluid or solid blocks).
    let sides: [([i32; 3], [[f32; 3]; 4], f32); 4] = [
        ([0, 0, -1], [[fx + 1.0, fy + h, fz], [fx + 1.0, fy, fz], [fx, fy, fz], [fx, fy + h, fz]], 0.8),
        ([0, 0, 1], [[fx, fy + h, fz + 1.0], [fx, fy, fz + 1.0], [fx + 1.0, fy, fz + 1.0], [fx + 1.0, fy + h, fz + 1.0]], 0.8),
        ([-1, 0, 0], [[fx, fy + h, fz], [fx, fy, fz], [fx, fy, fz + 1.0], [fx, fy + h, fz + 1.0]], 0.6),
        ([1, 0, 0], [[fx + 1.0, fy + h, fz + 1.0], [fx + 1.0, fy, fz + 1.0], [fx + 1.0, fy, fz], [fx + 1.0, fy + h, fz]], 0.6),
    ];
    for (o, p, shade) in sides {
        let n = col.get(x + o[0], y + o[1], z + o[2]);
        if n != 0 && (same(cache, n) || cache.get(n).occludes) {
            continue;
        }
        push_quad(v, idx, p, uv, col_of(shade));
    }
}
