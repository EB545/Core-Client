//! Map colors for block ids (e.g. "grass_block"). Matched by name so new blocks still get a sensible color.

pub fn color(id: &str) -> [u8; 3] {
    let has = |s: &str| id.contains(s);
    if has("water") || id == "bubble_column" || id == "kelp" || id == "seagrass" || id == "tall_seagrass" {
        [52, 92, 196]
    } else if has("lava") || has("magma") {
        [230, 110, 30]
    } else if id == "grass_block" || has("moss") {
        [92, 160, 64]
    } else if has("leaves") || has("vine") {
        [48, 110, 40]
    } else if id == "short_grass" || id == "tall_grass" || has("fern") || has("bush") || has("sapling") {
        [110, 170, 70]
    } else if has("flower") || has("tulip") || has("poppy") || has("dandelion") || has("orchid") || has("allium") {
        [210, 90, 120]
    } else if has("sand") && !has("stone") {
        [220, 206, 150]
    } else if has("snow") || has("powder_snow") {
        [240, 244, 250]
    } else if has("ice") {
        [150, 190, 240]
    } else if has("log") || has("wood") || has("planks") || has("stem") || has("hyphae") {
        [140, 100, 60]
    } else if id == "dirt" || id == "coarse_dirt" || id == "rooted_dirt" || has("farmland") || id == "dirt_path" || has("podzol") || has("mud") {
        [134, 96, 67]
    } else if has("gravel") || has("clay") {
        [150, 146, 142]
    } else if has("netherrack") || has("nether_") || has("crimson") {
        [120, 40, 40]
    } else if has("warped") {
        [40, 120, 110]
    } else if has("end_stone") || has("purpur") {
        [220, 220, 160]
    } else if has("deepslate") || has("blackstone") || has("basalt") || has("obsidian") || id == "bedrock" {
        [70, 70, 78]
    } else if has("terracotta") || has("brick") {
        [160, 90, 70]
    } else if has("glass") {
        [190, 220, 230]
    } else if has("wool") || has("concrete") || has("carpet") {
        [200, 200, 205]
    } else if has("ore") {
        [140, 140, 150]
    } else if has("stone") || has("andesite") || has("diorite") || has("granite") || has("tuff") || has("cobble") || has("calcite") {
        [125, 125, 128]
    } else {
        // Anything else: a stable muted color from the name.
        let h = id.bytes().fold(2166136261u32, |a, b| (a ^ b as u32).wrapping_mul(16777619));
        [90 + (h % 90) as u8, 90 + ((h >> 8) % 90) as u8, 90 + ((h >> 16) % 90) as u8]
    }
}
