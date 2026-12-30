//! Shared chunk constants, distant LOD axis, and 9-species tree generation.

use crate::block_ids::{block, TreeSpeciesId};
pub use crate::trees::{build_tree_cells, TreeCell};

pub const CHUNK: i32 = 16;
pub const CHUNK_USIZE: usize = 16;
pub const DEPTH: i32 = 60;
pub const HEIGHT: i32 = 192 + DEPTH; // 252
pub const HEIGHT_USIZE: usize = 252;
pub const CHUNK_VOLUME: usize = CHUNK_USIZE * CHUNK_USIZE * HEIGHT_USIZE; // 64512

#[derive(Debug, Clone, Copy)]
pub struct TreeSpeciesSpec {
    pub species: TreeSpeciesId,
    pub log: u8,
    pub leaves: u8,
    pub min_trunk: i32,
    pub max_trunk: i32,
    pub crown_radius: f64,
    pub can_giant: bool,
    pub giant_min: i32,
    pub giant_max: i32,
    pub giant_crown_radius: f64,
}

pub fn tree_species_spec(species: TreeSpeciesId) -> TreeSpeciesSpec {
    use TreeSpeciesId::*;
    match species {
        Oak => TreeSpeciesSpec {
            species,
            log: block::LOG,
            leaves: block::LEAVES,
            min_trunk: 4,
            max_trunk: 6,
            crown_radius: 2.4,
            can_giant: true,
            giant_min: 11,
            giant_max: 15,
            giant_crown_radius: 4.4,
        },
        DarkOak => TreeSpeciesSpec {
            species,
            log: block::DARK_OAK_LOG,
            leaves: block::DARK_OAK_LEAVES,
            min_trunk: 5,
            max_trunk: 7,
            crown_radius: 2.9,
            can_giant: true,
            giant_min: 12,
            giant_max: 17,
            giant_crown_radius: 4.8,
        },
        Poplar => TreeSpeciesSpec {
            species,
            log: block::POPLAR_LOG,
            leaves: block::POPLAR_LEAVES,
            min_trunk: 7,
            max_trunk: 11,
            crown_radius: 1.7,
            can_giant: true,
            giant_min: 15,
            giant_max: 21,
            giant_crown_radius: 2.8,
        },
        Birch => TreeSpeciesSpec {
            species,
            log: block::BIRCH_LOG,
            leaves: block::BIRCH_LEAVES,
            min_trunk: 5,
            max_trunk: 8,
            crown_radius: 2.2,
            can_giant: true,
            giant_min: 13,
            giant_max: 18,
            giant_crown_radius: 3.6,
        },
        Jungle => TreeSpeciesSpec {
            species,
            log: block::JUNGLE_LOG,
            leaves: block::JUNGLE_LEAVES,
            min_trunk: 8,
            max_trunk: 13,
            crown_radius: 3.3,
            can_giant: true,
            giant_min: 16,
            giant_max: 24,
            giant_crown_radius: 4.8,
        },
        Acacia => TreeSpeciesSpec {
            species,
            log: block::ACACIA_LOG,
            leaves: block::ACACIA_LEAVES,
            min_trunk: 5,
            max_trunk: 7,
            crown_radius: 3.2,
            can_giant: true,
            giant_min: 12,
            giant_max: 16,
            giant_crown_radius: 4.8,
        },
        Mangrove => TreeSpeciesSpec {
            species,
            log: block::MANGROVE_LOG,
            leaves: block::MANGROVE_LEAVES,
            min_trunk: 4,
            max_trunk: 6,
            crown_radius: 3.0,
            can_giant: false,
            giant_min: 0,
            giant_max: 0,
            giant_crown_radius: 0.0,
        },
        Spruce => TreeSpeciesSpec {
            species,
            log: block::SPRUCE_LOG,
            leaves: block::SPRUCE_LEAVES,
            min_trunk: 6,
            max_trunk: 10,
            crown_radius: 2.7,
            can_giant: true,
            giant_min: 16,
            giant_max: 24,
            giant_crown_radius: 4.2,
        },
        Pine => TreeSpeciesSpec {
            species,
            log: block::PINE_LOG,
            leaves: block::PINE_LEAVES,
            min_trunk: 7,
            max_trunk: 11,
            crown_radius: 2.5,
            can_giant: true,
            giant_min: 16,
            giant_max: 23,
            giant_crown_radius: 3.8,
        },
    }
}

#[inline]
pub fn pick_poplar_leaves(roll: f64) -> u8 {
    if roll >= 0.80 {
        block::POPLAR_LEAVES_AMBER
    } else if roll >= 0.45 {
        block::POPLAR_LEAVES_GOLD
    } else {
        block::POPLAR_LEAVES
    }
}

/// Non-uniform LOD chunk axis: step 1 within 12 chunks, step 2 within 28, step 4 beyond.
pub fn build_distant_axis(center_chunk: i32, view_dist: i32) -> Vec<i32> {
    let min_c = center_chunk - view_dist;
    let max_c = center_chunk + view_dist;
    let mut axis = Vec::new();
    for c in min_c..=max_c {
        let d = (c - center_chunk).abs();
        let step = if d <= 12 {
            1
        } else if d <= 28 {
            2
        } else {
            4
        };
        if c == min_c || c == max_c || step == 1 || c.rem_euclid(step) == 0 {
            axis.push(c);
        }
    }
    axis
}
