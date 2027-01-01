//! The 16×16 block sheet uses the block ID for side faces. Tiles 100..=116
//! and 197..=209 hold alternate faces and details, separate from item icons.
use crate::block_ids::block;
use crate::shapes::{ChestPair, FACING_DIRS};

pub const TILE_PX: usize = 16;
pub const LOTUS_CENTER: u8 = 207;
pub const LOTUS_PETAL: u8 = 208;
pub const LOTUS_RHIZOME: u8 = 209;
pub const ATLAS_TILES_X: usize = 16;
pub const ATLAS_TILES_Y: usize = 16;
pub const ATLAS_WIDTH: usize = TILE_PX * ATLAS_TILES_X; // 256
pub const ATLAS_HEIGHT: usize = TILE_PX * ATLAS_TILES_Y; // 256

/// Face kind for selecting tile texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceRole {
    Top,
    Side,
    Bottom,
}

/// Returns `(u0, v0, u1, v1)` UV rectangle in the 256x256 procedural atlas.
pub fn tile_uv(tile_idx: u8) -> [f32; 4] {
    let col = (tile_idx as usize) % ATLAS_TILES_X;
    let row = (tile_idx as usize) / ATLAS_TILES_X;
    let inset = 0.25 / ATLAS_WIDTH as f32;
    let u0 = col as f32 / ATLAS_TILES_X as f32 + inset;
    let u1 = (col + 1) as f32 / ATLAS_TILES_X as f32 - inset;
    let v0 = row as f32 / ATLAS_TILES_Y as f32 + inset;
    let v1 = (row + 1) as f32 / ATLAS_TILES_Y as f32 - inset;
    [u0, v0, u1, v1]
}

pub fn block_tile_index(id: u8, role: FaceRole) -> u8 {
    use FaceRole::*;
    match (id, role) {
        (block::WATER_HYACINTH, Top) => 206,
        (block::LOTUS_FLOWER, Top) => block::LOTUS_LEAF,
        (block::GRASS, Top) => 100,
        (block::GRASS | block::SAVANNA_GRASS | block::PODZOL, Bottom) => block::DIRT,
        (block::LOG, Top | Bottom) => 101,
        (block::FURNACE, Top | Bottom) => 102,
        (block::CRAFTING_TABLE, Top) => 103,
        (block::CUTTER, Top) => 117,
        (block::CROP_MILL, Top) => 118,
        (block::CUTTER | block::CROP_MILL, Bottom) => block::PLANKS,
        (block::CRAFTING_TABLE | block::SIGN | block::BOOKSHELF, Bottom)
        | (block::SIGN | block::BOOKSHELF, Top) => block::PLANKS,
        (block::FARMLAND, Top) => 104,
        (block::CHEST, Top | Bottom) => 105,
        (block::BARREL, Top | Bottom) => 107,
        (block::BASALT, Top | Bottom) => 108,
        (block::JUNGLE_LOG..=block::PINE_LOG, Top | Bottom) => 109 + (id - block::JUNGLE_LOG),
        (block::SAVANNA_GRASS, Top) => 197,
        (block::PODZOL, Top) => 198,
        (block::TUNDRA_MOSS, Top) => 199,
        (block::TUNDRA_MOSS, Bottom) => block::PERMAFROST,
        _ => id,
    }
}

pub fn chest_tile(meta: u8, [x, y, z]: [i32; 3], pair: Option<ChestPair>) -> u8 {
    let (fx, fz) = FACING_DIRS[(meta & 3) as usize];
    let facing = x * fx + z * fz;
    if let Some(p) = pair {
        let half = u8::from(p.dx * fz - p.dz * fx < 0);
        match facing {
            1 => 200 + half,
            -1 => 202 + (1 - half),
            _ if y != 0 => 204 + u8::from(p.dx + p.dz < 0),
            _ => block::CHEST,
        }
    } else if facing == 1 {
        106
    } else if y != 0 {
        105
    } else {
        block::CHEST
    }
}
