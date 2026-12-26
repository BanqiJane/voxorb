//! Shared chunk constants, distant LOD axis, and 9-species tree generation.

use crate::block_ids::{block, is_log_block, is_plant_block, TreeSpeciesId};
use crate::noise::hash2;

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

#[derive(Debug, Clone, Copy)]
pub struct TreeCell {
    pub dx: i32,
    pub y: i32,
    pub dz: i32,
    pub id: u8,
    pub ground_fill: bool,
}

/// Generates local tree cells for a normal or giant tree of `species`.
pub fn build_tree_cells(
    species: TreeSpeciesId,
    (root_x, ground_y, root_z): (i32, i32, i32),
    trunk_height: i32,
    seed: i32,
    giant: bool,
    leaves_override: Option<u8>,
) -> Vec<TreeCell> {
    let spec = tree_species_spec(species);
    let log = spec.log;
    let leaves = leaves_override.unwrap_or(spec.leaves);
    let top = ground_y + 1 + trunk_height;
    let mut cells = Vec::with_capacity(if giant { 320 } else { 96 });

    let mut push = |dx: i32, y: i32, dz: i32, id: u8, ground_fill: bool| {
        if (1..HEIGHT - 1).contains(&y) {
            cells.push(TreeCell {
                dx,
                y,
                dz,
                id,
                ground_fill,
            });
        }
    };

    if giant && spec.can_giant {
        for y in (ground_y - 2)..=ground_y {
            for ox in 0..=1 {
                for oz in 0..=1 {
                    push(ox, y, oz, log, true);
                }
            }
        }
        let trunk_top = match species {
            TreeSpeciesId::Oak => top - 1,
            TreeSpeciesId::Poplar | TreeSpeciesId::Spruce | TreeSpeciesId::Pine => top + 1,
            _ => top,
        };
        for y in (ground_y + 1)..=trunk_top {
            for ox in 0..=1 {
                for oz in 0..=1 {
                    push(ox, y, oz, log, false);
                }
            }
        }
        // 2x2 canopy discs
        let mut disc = |y: i32, r: i32, skip: f64, extra: i32, salt: i32| {
            for dx in -r..=(r + 1) {
                for dz in -r..=(r + 1) {
                    let dist_x = if dx < 0 {
                        -dx
                    } else if dx > 1 {
                        dx - 1
                    } else {
                        0
                    };
                    let dist_z = if dz < 0 {
                        -dz
                    } else if dz > 1 {
                        dz - 1
                    } else {
                        0
                    };
                    if dist_x + dist_z > r + extra {
                        continue;
                    }
                    if r >= 2
                        && dist_x == r
                        && dist_z == r
                        && (skip >= 1.0
                            || hash2(
                                root_x.wrapping_mul(salt).wrapping_add(dx),
                                root_z.wrapping_mul(salt).wrapping_add(dz),
                                seed.wrapping_add(y),
                            ) < skip)
                    {
                        continue;
                    }
                    push(dx, y, dz, leaves, false);
                }
            }
        };

        match species {
            TreeSpeciesId::Spruce => {
                let tip = top + 3;
                for y in (ground_y + 5)..=tip {
                    let ft = tip - y;
                    let r: i32 = match ft {
                        0 | 2 => 0,
                        1 | 3 | 5 => 1,
                        4 => 2,
                        6..=7 => 2 + (ft % 2),
                        8..=11 => {
                            if ft % 2 == 0 {
                                3
                            } else {
                                2
                            }
                        }
                        _ => match ft % 3 {
                            0 => 4,
                            1 => 3,
                            _ => 2,
                        },
                    };
                    disc(y, r, 0.55, 1, 7);
                }
            }
            TreeSpeciesId::Poplar => {
                let start = ground_y + 5;
                let end = top + 4;
                let span = (end - start).max(1) as f64;
                for y in start..=end {
                    let p = (y - start) as f64 / span;
                    let r = if p < 0.10 || p > 0.88 {
                        1
                    } else if p < 0.24 || p > 0.72 {
                        2
                    } else {
                        3
                    };
                    disc(
                        y,
                        r,
                        if r == 3 { 0.85 } else { 0.45 },
                        if r == 3 { 0 } else { 1 },
                        3,
                    );
                }
                disc(end + 1, 0, 0.0, 0, 3);
            }
            _ => {
                disc(top - 3, 4, 0.75, 1, 5);
                disc(top - 2, 4, 0.55, 2, 5);
                disc(top - 1, 4, 0.55, 2, 5);
                disc(top, 3, 0.45, 2, 5);
                disc(top + 1, 2, 0.5, 1, 5);
                disc(top + 2, 1, 0.4, 1, 5);
            }
        }
        return cells;
    }

    // Normal 1x1 tree
    match species {
        TreeSpeciesId::Mangrove => {
            let lift = 2;
            for &(rx, rz) in &[(-1, 0), (1, 0), (0, -1), (0, 1)] {
                push(rx, ground_y, rz, block::MANGROVE_ROOTS, true);
                push(rx, ground_y + 1, rz, block::MANGROVE_ROOTS, false);
                push(rx, ground_y + 2, rz, block::MANGROVE_ROOTS, false);
            }
            for y in (ground_y + lift)..=(top + 1) {
                push(0, y, 0, log, false);
            }
            for dy in -1..=2 {
                let r: i32 = if dy == 2 {
                    1
                } else if dy == 1 {
                    2
                } else {
                    3
                };
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() + dz.abs() > r + 1 {
                            continue;
                        }
                        if dx == 0 && dz == 0 && dy <= 0 {
                            continue;
                        }
                        push(dx, top + dy, dz, leaves, false);
                    }
                }
            }
        }
        TreeSpeciesId::Spruce | TreeSpeciesId::Pine => {
            for y in (ground_y + 1)..=top {
                push(0, y, 0, log, false);
            }
            let crown_start = if species == TreeSpeciesId::Spruce {
                ground_y + 3
            } else {
                top - 3
            };
            let tip = top + 2;
            for y in crown_start..=tip {
                let ft = tip - y;
                let r: i32 = match ft {
                    0 => 0,
                    1 => 1,
                    2 => {
                        if species == TreeSpeciesId::Spruce {
                            0
                        } else {
                            2
                        }
                    }
                    3 => 2,
                    _ => {
                        if ft % 2 == 0 {
                            2
                        } else {
                            3
                        }
                    }
                };
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() + dz.abs() > r + 1 {
                            continue;
                        }
                        if dx == 0 && dz == 0 && y <= top {
                            continue;
                        }
                        push(dx, y, dz, leaves, false);
                    }
                }
            }
        }
        TreeSpeciesId::Acacia => {
            let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
            let (lx, lz) = dirs[(hash2(root_x, root_z, seed ^ 0x5c21) * 4.0).floor() as usize % 4];
            let bend = ground_y + trunk_height / 2;
            let mut ox = 0;
            let mut oz = 0;
            for y in (ground_y + 1)..=top {
                if y >= bend {
                    ox = lx;
                    oz = lz;
                }
                if y >= bend + 2 {
                    ox = lx * 2;
                    oz = lz * 2;
                }
                push(ox, y, oz, log, false);
            }
            for (dy, r) in [(0, 3i32), (1, 2i32)] {
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() + dz.abs() > r + 1 {
                            continue;
                        }
                        push(ox + dx, top + dy, oz + dz, leaves, false);
                    }
                }
            }
        }
        TreeSpeciesId::Poplar => {
            for y in (ground_y + 1)..=top {
                push(0, y, 0, log, false);
            }
            for y in (ground_y + 3)..=(top + 2) {
                let r: i32 = if y == top + 2 {
                    0
                } else if y == ground_y + 3 || y == top + 1 {
                    1
                } else {
                    2
                };
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() + dz.abs() > r + 1 {
                            continue;
                        }
                        if dx == 0 && dz == 0 && y <= top {
                            continue;
                        }
                        push(dx, y, dz, leaves, false);
                    }
                }
            }
        }
        _ => {
            // Oak, Birch, DarkOak, Jungle
            for y in (ground_y + 1)..=top {
                push(0, y, 0, log, false);
            }
            let base_r: i32 =
                if species == TreeSpeciesId::Jungle || species == TreeSpeciesId::DarkOak {
                    3
                } else {
                    2
                };
            for dy in -2..=1 {
                let r: i32 = if dy == 1 {
                    1
                } else if dy == 0 {
                    base_r.min(2)
                } else {
                    base_r
                };
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx == 0 && dz == 0 && dy < 0 {
                            continue;
                        }
                        if dx.abs() == r
                            && dz.abs() == r
                            && (dy == 1
                                || hash2(
                                    root_x.wrapping_add(dx),
                                    root_z.wrapping_add(dz),
                                    seed.wrapping_add(top + dy),
                                ) < 0.45)
                        {
                            continue;
                        }
                        push(dx, top + dy, dz, leaves, false);
                    }
                }
            }
        }
    }
    cells
}

/// Writes a tree into a chunk buffer `data[y * 256 + lz * 16 + lx]`.
pub fn write_tree_to_chunk(
    data: &mut [u8],
    chunk_x0: i32,
    chunk_z0: i32,
    root_x: i32,
    root_z: i32,
    cells: &[TreeCell],
) {
    for c in cells {
        let lx = root_x + c.dx - chunk_x0;
        let lz = root_z + c.dz - chunk_z0;
        if !(0..CHUNK).contains(&lx) || !(0..CHUNK).contains(&lz) || !(1..HEIGHT - 1).contains(&c.y)
        {
            continue;
        }
        let idx = (c.y as usize) * 256 + (lz as usize) * 16 + (lx as usize);
        let cur = data[idx];
        if c.ground_fill {
            if cur == block::AIR
                || cur == block::WATER
                || cur == block::SNOW_LAYER
                || is_plant_block(cur)
            {
                data[idx] = c.id;
            }
        } else if is_log_block(c.id)
            || cur == block::AIR
            || cur == block::SNOW_LAYER
            || is_plant_block(cur)
        {
            data[idx] = c.id;
        }
    }
}
