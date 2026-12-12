//! A generated test world and a tiny resource pack of simple textures made here
//! (no Mojang files), used to check the 3D renderer without a server: `GargRust --demo`.

use std::path::{Path, PathBuf};

use azalea::block::BlockState;
use azalea::registry::builtin::BlockKind;

use crate::mesh::Column;
use crate::world_view::WorldSource;

fn id(k: BlockKind) -> u32 {
    BlockState::from(k).id() as u32
}

fn hash(x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (z as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

fn height(x: i32, z: i32) -> i32 {
    let (fx, fz) = (x as f32, z as f32);
    let h = 64.0 + 6.0 * (fx * 0.05).sin() * (fz * 0.04).cos() + 4.0 * (fx * 0.013 + fz * 0.021).sin()
        + 2.0 * ((fx + fz) * 0.11).sin();
    h as i32
}

pub struct DemoWorld;

impl WorldSource for DemoWorld {
    fn loaded(&self, _cx: i32, _cz: i32) -> bool {
        true
    }

    fn column(&self, cx: i32, cz: i32) -> Option<Column> {
        let min_y = -64;
        let mut col = Column::new(cx, cz, min_y, 384);
        let (stone, dirt, grass, sand, water) =
            (id(BlockKind::Stone), id(BlockKind::Dirt), id(BlockKind::GrassBlock), id(BlockKind::Sand), id(BlockKind::Water));
        let (log, leaves, tall) = (id(BlockKind::OakLog), id(BlockKind::OakLeaves), id(BlockKind::ShortGrass));
        let sea = 62;
        for lx in -1..=16 {
            for lz in -1..=16 {
                let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                let h = height(x, z);
                for y in (min_y + 60)..=h.max(sea) {
                    let s = if y > h {
                        water
                    } else if y == h {
                        if h <= sea + 1 { sand } else { grass }
                    } else if y > h - 4 {
                        if h <= sea + 1 { sand } else { dirt }
                    } else {
                        stone
                    };
                    col.set(lx, y - min_y, lz, s);
                }
                if h > sea + 1 {
                    let r = hash(x, z) % 100;
                    if r < 12 {
                        col.set(lx, h + 1 - min_y, lz, tall);
                    }
                }
            }
        }
        // Trees (placed so leaves can spill into the border).
        for lx in -3..=18 {
            for lz in -3..=18 {
                let (x, z) = (cx * 16 + lx, cz * 16 + lz);
                if hash(x, z) % 97 != 0 {
                    continue;
                }
                let h = height(x, z);
                if h <= 63 {
                    continue;
                }
                for dy in 1..=5 {
                    if (-1..=16).contains(&lx) && (-1..=16).contains(&lz) {
                        col.set(lx, h + dy - min_y, lz, log);
                    }
                }
                for dx in -2..=2i32 {
                    for dz in -2..=2i32 {
                        for dy in 4..=6 {
                            if dx.abs() + dz.abs() > 3 || (dx == 0 && dz == 0 && dy < 6) {
                                continue;
                            }
                            let (px, pz) = (lx + dx, lz + dz);
                            if (-1..=16).contains(&px) && (-1..=16).contains(&pz) {
                                col.set(px, h + dy - min_y, pz, leaves);
                            }
                        }
                    }
                }
            }
        }
        Some(col)
    }
}

/// Write a tiny resource pack (simple generated textures) and return its folder.
pub fn write_demo_pack(dir: &Path) -> std::io::Result<PathBuf> {
    let root = dir.join("garg-demo-pack");
    let bs = root.join("assets/minecraft/blockstates");
    let models = root.join("assets/minecraft/models/block");
    let tex = root.join("assets/minecraft/textures/block");
    for d in [&bs, &models, &tex] {
        std::fs::create_dir_all(d)?;
    }
    let noise_tex = |name: &str, base: [u8; 3], var: u8, alpha_holes: bool| -> std::io::Result<()> {
        let mut img = image::RgbaImage::new(16, 16);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let h = hash(x as i32 * 7 + name.len() as i32, y as i32 * 13);
            let d = (h % (var as u32 * 2 + 1)) as i32 - var as i32;
            let c = |v: u8| (v as i32 + d).clamp(0, 255) as u8;
            let a = if alpha_holes && h % 5 == 0 { 0 } else { 255 };
            *p = image::Rgba([c(base[0]), c(base[1]), c(base[2]), a]);
        }
        img.save(tex.join(format!("{name}.png"))).map_err(std::io::Error::other)
    };
    noise_tex("stone", [125, 125, 125], 14, false)?;
    noise_tex("dirt", [134, 96, 67], 14, false)?;
    noise_tex("sand", [219, 207, 163], 10, false)?;
    noise_tex("grass_block_top", [150, 150, 150], 22, false)?; // tinted green in game
    noise_tex("oak_log", [110, 85, 52], 16, false)?;
    noise_tex("oak_log_top", [160, 130, 80], 12, false)?;
    noise_tex("oak_leaves", [140, 140, 140], 30, true)?;
    noise_tex("short_grass", [150, 150, 150], 30, true)?;
    noise_tex("water_still", [180, 180, 180], 10, false)?;
    // Grass side: dirt with a grass strip on top (tinted overlay isn't supported; keep it simple).
    {
        let mut img = image::RgbaImage::new(16, 16);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let h = hash(x as i32, y as i32 * 3);
            let d = (h % 21) as i32 - 10;
            let c = |v: u8| (v as i32 + d).clamp(0, 255) as u8;
            *p = if y < 3 + (h % 2) {
                image::Rgba([c(95), c(150), c(60), 255])
            } else {
                image::Rgba([c(134), c(96), c(67), 255])
            };
        }
        img.save(tex.join("grass_block_side.png")).map_err(std::io::Error::other)?;
    }
    let w = |p: PathBuf, s: &str| std::fs::write(p, s);
    for b in ["stone", "dirt", "sand"] {
        w(bs.join(format!("{b}.json")), &format!(r#"{{"variants":{{"":{{"model":"block/{b}"}}}}}}"#))?;
        w(models.join(format!("{b}.json")), &format!(r#"{{"parent":"block/cube_all","textures":{{"all":"block/{b}"}}}}"#))?;
    }
    w(bs.join("grass_block.json"), r#"{"variants":{"":{"model":"block/grass_block"}}}"#)?;
    w(models.join("grass_block.json"), r#"{"parent":"block/cube","textures":{"down":"block/dirt","up":"block/grass_block_top","north":"block/grass_block_side","south":"block/grass_block_side","west":"block/grass_block_side","east":"block/grass_block_side"},"tinted_top":true}"#)?;
    w(bs.join("oak_log.json"), r#"{"variants":{"axis=y":{"model":"block/oak_log"},"axis=x":{"model":"block/oak_log","x":90,"y":90},"axis=z":{"model":"block/oak_log","x":90}}}"#)?;
    w(models.join("oak_log.json"), r#"{"parent":"block/cube_column","textures":{"end":"block/oak_log_top","side":"block/oak_log"}}"#)?;
    w(bs.join("oak_leaves.json"), r#"{"variants":{"":{"model":"block/oak_leaves"}}}"#)?;
    w(models.join("oak_leaves.json"), r#"{"parent":"block/leaves","textures":{"all":"block/oak_leaves"}}"#)?;
    w(bs.join("short_grass.json"), r#"{"variants":{"":{"model":"block/short_grass"}}}"#)?;
    w(models.join("short_grass.json"), r#"{"parent":"block/cross","textures":{"cross":"block/short_grass"}}"#)?;
    // Parent shapes, written in the same format the game uses.
    let face = |tex: &str, cull: &str, tint: bool| {
        let t = if tint { r#","tintindex":0"# } else { "" };
        format!(r##""{cull}":{{"texture":"#{tex}","cullface":"{cull}"{t}}}"##)
    };
    let cube = |faces: [(&str, &str, bool); 6]| {
        let f: Vec<String> = faces.iter().map(|(t, c, tint)| face(t, c, *tint)).collect();
        format!(r#"{{"elements":[{{"from":[0,0,0],"to":[16,16,16],"faces":{{{}}}}}]}}"#, f.join(","))
    };
    w(models.join("cube.json"), &cube([("down", "down", false), ("up", "up", true), ("north", "north", false), ("south", "south", false), ("west", "west", false), ("east", "east", false)]))?;
    w(models.join("cube_all.json"), &cube([("all", "down", false), ("all", "up", false), ("all", "north", false), ("all", "south", false), ("all", "west", false), ("all", "east", false)]))?;
    w(models.join("leaves.json"), &cube([("all", "down", true), ("all", "up", true), ("all", "north", true), ("all", "south", true), ("all", "west", true), ("all", "east", true)]))?;
    w(models.join("cube_column.json"), &cube([("end", "down", false), ("end", "up", false), ("side", "north", false), ("side", "south", false), ("side", "west", false), ("side", "east", false)]))?;
    w(models.join("cross.json"), r##"{"elements":[
        {"from":[0.8,0,8],"to":[15.2,16,8],"rotation":{"origin":[8,8,8],"axis":"y","angle":45},"faces":{"north":{"texture":"#cross","tintindex":0},"south":{"texture":"#cross","tintindex":0}}},
        {"from":[8,0,0.8],"to":[8,16,15.2],"rotation":{"origin":[8,8,8],"axis":"y","angle":45},"faces":{"west":{"texture":"#cross","tintindex":0},"east":{"texture":"#cross","tintindex":0}}}]}"##)?;
    w(bs.join("water.json"), r#"{"variants":{"":{"model":"block/water"}}}"#)?;
    w(models.join("water.json"), r#"{"textures":{"particle":"block/water_still"}}"#)?;
    Ok(root)
}
