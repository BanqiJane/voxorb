//! One tree plan for terrain generation, saplings, meshing and harvesting.
use crate::block_ids::{
    block, is_leaves_block, is_log_block, is_plant_block, is_tree_soil_block, TreeSpeciesId,
};
use crate::growth::TreeStage;
use crate::noise::{hash2_u32, hash3};
use crate::terrain_common::{tree_species_spec, CHUNK, HEIGHT};
use crate::world::BlockPos;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod felling;
mod mesh;
pub use felling::FelledTree;

pub(crate) const REACH: i32 = 6;

/// The root's biome determines the entire crown, including overhanging leaves
/// in other biomes. The block itself stays the same for harvesting and saves.
#[derive(Clone, Copy)]
pub(crate) struct Foliage {
    pub id: u8,
    rainforest: bool,
}

impl Foliage {
    pub fn new(id: u8, biome: &str) -> Self {
        Self {
            id,
            rainforest: id == block::JUNGLE_LEAVES && biome == "热带雨林",
        }
    }

    pub fn at(terrain: &crate::planets::PlanetTerrain, (x, _, z): BlockPos, id: u8) -> Self {
        if id == block::JUNGLE_LEAVES {
            Self::new(id, terrain.column_at(x, z).biome_name)
        } else {
            Self {
                id,
                rainforest: false,
            }
        }
    }

    pub fn slot(self, variation: u32) -> usize {
        use crate::leaf_textures::{leaf_slot_for_block, RAINFOREST_SLOT, RAINFOREST_VARIANTS};
        if self.rainforest {
            RAINFOREST_SLOT + variation as usize % RAINFOREST_VARIANTS
        } else {
            leaf_slot_for_block(self.id)
        }
    }

    pub fn width_scale(self, stage: TreeStage) -> f64 {
        if !self.rainforest {
            return 1.0;
        }
        match stage {
            TreeStage::Sapling | TreeStage::Young => 1.0,
            TreeStage::Branching => 1.5,
            // Giant boughs already approach the cross-chunk reach limit.
            TreeStage::Tall | TreeStage::Giant => 1.2,
            TreeStage::Mature => 1.36,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeKind {
    Root,
    Trunk { diameter: u8, corner: [i8; 2] },
    // A branch grows from its parent node to the current cell, in local chart coordinates.
    Branch { step: [i8; 3], diameter: u8 },
    Leaf,
}

impl TreeKind {
    /// Collision, the targeting ray and the selection outline share these
    /// conservative local bounds. A giant tapers towards its inner corner.
    pub(crate) fn bounds(self) -> Option<crate::shapes::ShapeBox> {
        use crate::shapes::ShapeBox;
        match self {
            Self::Trunk {
                diameter,
                corner: [x, z],
            } => {
                let r = diameter as f32 / 32.;
                let center = |s: i8| 0.5 + s as f32 * (r - 0.5);
                Some(ShapeBox::new(
                    center(x) - r,
                    0.,
                    center(z) - r,
                    center(x) + r,
                    1.,
                    center(z) + r,
                ))
            }
            Self::Branch { diameter, step } => {
                let r = (diameter as f32 / 28.).min(0.5);
                let [(x0, x1), (y0, y1), (z0, z1)] = step.map(|d| {
                    (
                        if d > 0 { 0. } else { 0.5 - r },
                        if d < 0 { 1. } else { 0.5 + r },
                    )
                });
                Some(ShapeBox::new(x0, y0, z0, x1, y1, z1))
            }
            _ => None,
        }
    }

    pub(crate) fn mirrored_x(self) -> Self {
        match self {
            Self::Trunk {
                diameter,
                corner: [x, z],
            } => Self::Trunk {
                diameter,
                corner: [-x, z],
            },
            Self::Branch {
                diameter,
                step: [x, y, z],
            } => Self::Branch {
                diameter,
                step: [-x, y, z],
            },
            _ => self,
        }
    }

    pub(crate) fn mirrored(self) -> Self {
        match self {
            Self::Trunk {
                diameter,
                corner: [x, z],
            } => Self::Trunk {
                diameter,
                corner: [x, z.saturating_neg()],
            },
            Self::Branch {
                step: [x, y, z],
                diameter,
            } => Self::Branch {
                step: [x, y, z.saturating_neg()],
                diameter,
            },
            _ => self,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreePart {
    /// Canonical coordinates of the first trunk cell, shared even across chunk seams.
    pub base: BlockPos,
    pub kind: TreeKind,
}

#[derive(Debug, Clone, Copy)]
pub struct TreeCell {
    pub dx: i32,
    pub y: i32,
    pub dz: i32,
    pub id: u8,
    pub kind: TreeKind,
}

/// Keep the sparse ownership map with the generated voxels through worker handoff.
/// Plain buffers (e.g. artificial test worlds) have no standing trees.
#[derive(Debug, Clone)]
pub struct GeneratedChunk {
    pub data: Vec<u8>,
    pub(crate) water_colors: Vec<crate::planets::WaterColor>,
    pub(crate) trees: HashMap<u16, TreePart>,
    pub(crate) wild: Vec<(BlockPos, crate::growth::GrowingTree)>,
}

impl From<Vec<u8>> for GeneratedChunk {
    fn from(data: Vec<u8>) -> Self {
        Self {
            data,
            water_colors: Vec::new(),
            trees: HashMap::new(),
            wild: Vec::new(),
        }
    }
}

impl std::ops::Deref for GeneratedChunk {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.data
    }
}

impl GeneratedChunk {
    pub(crate) fn write_tree(
        &mut self,
        origin: (i32, i32),
        local: (i32, i32),
        base: BlockPos,
        flipped: bool,
        cells: &[TreeCell],
    ) {
        for c in cells {
            let x = local.0 + c.dx - origin.0;
            let z = local.1 + if flipped { -c.dz } else { c.dz } - origin.1;
            if !(0..CHUNK).contains(&x) || !(0..CHUNK).contains(&z) {
                continue;
            }
            let i = (c.y * 256 + z * 16 + x) as usize;
            let cur = self.data[i];
            if c.kind == TreeKind::Root {
                if is_tree_soil_block(cur) && !crate::block_ids::is_water(self.data[i + 256]) {
                    self.data[i] = block::ROOTED_DIRT;
                }
                continue;
            }
            if matches!(cur, block::AIR | block::SNOW_LAYER)
                || is_plant_block(cur)
                || (is_log_block(c.id) && is_leaves_block(cur))
            {
                // Bridge a one- or two-block dip beneath a giant's footprint.
                // The terrain candidate has already checked all four heights.
                if c.y == base.1
                    && c.y >= 2
                    && matches!(c.kind, TreeKind::Trunk { corner, .. } if corner != [0, 0])
                {
                    for depth in 1..=2 {
                        let j = i - depth * 256;
                        if !matches!(self.data[j], block::AIR | block::SNOW_LAYER)
                            && !is_plant_block(self.data[j])
                        {
                            break;
                        }
                        self.data[j] = block::ROOTED_DIRT;
                    }
                }
                self.data[i] = c.id;
                let kind = if flipped { c.kind.mirrored() } else { c.kind };
                self.trees.insert(i as u16, TreePart { base, kind });
            }
        }
    }
}

const DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// Build the wood skeleton first. Overlapping tufts never replace a branch or
/// produce duplicate cells when a sapling grows. Diameter is in sixteenths.
pub fn build_tree_cells(
    species: TreeSpeciesId,
    root: BlockPos,
    height: i32,
    seed: i32,
    giant: bool,
    leaves_override: Option<u8>,
) -> Vec<TreeCell> {
    tree_at_stage(
        species,
        root,
        height,
        seed,
        giant,
        Foliage {
            id: leaves_override.unwrap_or_else(|| tree_species_spec(species).leaves),
            rainforest: false,
        },
        if giant {
            TreeStage::Giant
        } else {
            TreeStage::Mature
        },
    )
}

/// All stages use the same future height and seed so that branches and
/// foliage keep their orientation and color through the life of the tree.
pub(crate) fn tree_at_stage(
    species: TreeSpeciesId,
    (x, ground, z): BlockPos,
    adult_height: i32,
    seed: i32,
    giant: bool,
    foliage: Foliage,
    stage: TreeStage,
) -> Vec<TreeCell> {
    use TreeSpeciesId::*;
    let spec = tree_species_spec(species);
    let height = match stage {
        TreeStage::Sapling => return Vec::new(),
        TreeStage::Young => 1 + i32::from(giant),
        TreeStage::Branching if giant => adult_height * 2 / 5,
        TreeStage::Branching => (adult_height * 3 / 5).max(2),
        TreeStage::Tall => adult_height * 7 / 10,
        TreeStage::Mature | TreeStage::Giant => adult_height.max(1),
    };
    let giant = giant && spec.can_giant;
    let extra = i32::from(giant);
    let top = ground + height + 1;
    let salt = hash2_u32(x, z, seed) as i32;
    let roll = |n| hash2_u32(n, adult_height, salt) as i32 & 0x7fff;
    let mut cells = Vec::with_capacity(if giant { 480 } else { 128 });
    let mut used = HashSet::with_capacity(cells.capacity());
    let mut add = |dx: i32, y: i32, dz: i32, kind| {
        if (1..HEIGHT - 1).contains(&y)
            && dx.abs() <= REACH
            && dz.abs() <= REACH
            && used.insert((dx, y, dz))
        {
            let id = match kind {
                TreeKind::Root => block::ROOTED_DIRT,
                TreeKind::Leaf => foliage.id,
                _ => spec.log,
            };
            cells.push(TreeCell {
                dx,
                y,
                dz,
                id,
                kind,
            });
        }
    };
    // Taproots and lateral roots stay behind when the tree is felled.
    let (girth, taper, depth) = match stage {
        TreeStage::Young => (5, 1, 0),
        TreeStage::Branching => (8 + extra, 3, 1),
        TreeStage::Tall => (12, 4, 2),
        _ if giant => (16, 6, 3),
        _ => {
            let maturity = (height - spec.min_trunk) * 4 / (spec.max_trunk - spec.min_trunk);
            (
                11 + maturity + i32::from(matches!(species, DarkOak | Oak | Jungle)),
                6,
                1,
            )
        }
    };
    for dx in 0..=extra {
        for dz in 0..=extra {
            for dy in 0..=depth {
                add(dx, ground - dy, dz, TreeKind::Root);
            }
            for y in ground + 1..=top {
                let reduction = (y - ground - 1) * taper / height;
                let diameter = (girth - reduction).max(4) as u8;
                add(
                    dx,
                    y,
                    dz,
                    TreeKind::Trunk {
                        diameter,
                        corner: [(2 * dx - extra) as i8, (2 * dz - extra) as i8],
                    },
                );
            }
        }
    }
    if matches!(stage, TreeStage::Young | TreeStage::Branching) {
        // A small terminal tuft gives way to lateral boughs. Leave the
        // bottom layer accessible even on the shortest oak.
        for dx in 0..=extra {
            for dz in 0..=extra {
                add(dx, top + 1, dz, TreeKind::Leaf);
            }
        }
        if stage == TreeStage::Branching {
            let count = 3 + 2 * extra;
            for i in 0..count {
                let (dx, dz) = DIRECTIONS[((roll(1) + 3 * i) % 8) as usize];
                let bx = dx + extra * dx.max(0);
                let bz = dz + extra * dz.max(0);
                let y = (top - 1 - (i % 2) * (height / 4)).max(ground + 3);
                add(
                    bx,
                    y,
                    bz,
                    TreeKind::Branch {
                        step: [dx as i8, 1, dz as i8],
                        diameter: 4,
                    },
                );
                add(bx, y + 1, bz, TreeKind::Leaf);
                if foliage.rainforest {
                    for (ox, oz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        add(bx + ox, y + 1, bz + oz, TreeKind::Leaf);
                    }
                }
                if height >= 3 {
                    add(bx, y + 2, bz, TreeKind::Leaf);
                    if !matches!(species, Poplar | Spruce | Pine) {
                        add(bx.signum(), top + 1, 0, TreeKind::Leaf);
                        add(0, top + 1, bz.signum(), TreeKind::Leaf);
                    }
                }
                if giant {
                    add(bx + dx, y + 1, bz + dz, TreeKind::Leaf);
                }
            }
        }
        return cells;
    }
    for (i, (dx, dz)) in DIRECTIONS.into_iter().enumerate() {
        if i % 2 == 1 && !giant && roll(20 + i as i32) % 3 != 0 {
            continue;
        }
        let length = 1 + extra + roll(30 + i as i32) % 2;
        for n in 1..=length {
            // Keep the turf over the spreading roots.
            let drop = (n + 1) / 2;
            add(
                dx.max(0) * extra + dx * n,
                ground - drop,
                dz.max(0) * extra + dz * n,
                TreeKind::Root,
            );
        }
    }

    // A tuft is a rough ellipsoid at a branch tip. Different silhouettes use
    // the same spiral of limbs but different attachment heights and spreads.
    let mut tufts = Vec::new();
    let needle = matches!(species, Spruce | Pine);
    let column = species == Poplar;
    let flat = species == Acacia;
    let count = match species {
        Spruce => height + 2,
        Pine => height / 2 + 3,
        Poplar => height,
        _ => 4 + i32::from(girth >= 14) + extra * 3 + roll(0) % 2,
    };
    let start = match species {
        Spruce | Poplar => ground + 3 + extra * 2,
        _ => ground + (height * 3 / 5).max(3),
    };
    let spread = if stage == TreeStage::Tall {
        spec.giant_crown_radius * 0.75
    } else if giant {
        spec.giant_crown_radius
    } else {
        spec.crown_radius
    };
    let first = roll(1) % 8;
    for i in 0..count {
        let index = (first + i * 3) % 8;
        let (dx, dz) = DIRECTIONS[index as usize];
        let diagonal = dx != 0 && dz != 0;
        let level = start + (top - start - 1) * i / count;
        let y = if flat {
            start + (level - start) / 2
        } else {
            level
        };
        let fraction = i as f64 / count as f64;
        let reach = if column {
            spread * 0.48
        } else if needle {
            spread * (0.9 - 0.60 * fraction)
        } else {
            spread * if giant { 0.78 } else { 0.92 }
        };
        let length = ((reach + (roll(45 + i) % 3 - 1) as f64 * 0.31)
            * if diagonal { 0.72 } else { 1.0 })
        .round()
        .max(1.0) as i32;
        let mut bx = if dx == 0 {
            extra * (roll(63 + i) % 2)
        } else {
            dx.max(0) * extra
        };
        let mut bz = if dz == 0 {
            extra * (roll(86 + i) % 2)
        } else {
            dz.max(0) * extra
        };
        let mut by = y;
        let bend = if roll(107 + i) % 2 == 0 { 1 } else { -1 };
        for n in 1..=length {
            let (sx, sz) = if n >= 3 && !needle {
                DIRECTIONS[(index + bend).rem_euclid(8) as usize]
            } else {
                (dx, dz)
            };
            let rise = if needle {
                0
            } else {
                i32::from(column || n == length || (n > 1 && n % 2 == 0))
            };
            bx += sx;
            bz += sz;
            by += rise;
            let diameter = (girth * 3 / 4 + extra - n * 2 - i32::from(needle) * 3).max(3) as u8;
            add(
                bx,
                by,
                bz,
                TreeKind::Branch {
                    step: [sx as i8, rise as i8, sz as i8],
                    diameter,
                },
            );
            // Secondary forks reach out from the elbows of the larger limbs.
            if n == length - 1 && !needle && !column && (giant || roll(130 + i) % 2 == 0) {
                let (fx, fz) = DIRECTIONS[(index - 2 * bend).rem_euclid(8) as usize];
                add(
                    bx + fx,
                    by + 1,
                    bz + fz,
                    TreeKind::Branch {
                        step: [fx as i8, 1, fz as i8],
                        diameter: diameter.saturating_sub(3).max(3),
                    },
                );
                tufts.push((bx + fx, by + 2, bz + fz, 1.3, 1.1));
            }
        }
        let (r, h) = if needle {
            (1.28 + 0.35 * extra as f64, 0.95)
        } else if column {
            (1.1 + 0.3 * extra as f64, 1.85)
        } else if flat {
            (1.85 + 0.45 * extra as f64, 0.94)
        } else {
            (1.70 + 0.35 * extra as f64, 1.46 + 0.4 * extra as f64)
        };
        tufts.push((bx, by + 1, bz, r, h));
    }
    for dx in 0..=extra {
        for dz in 0..=extra {
            if needle || column {
                for y in start + 1..=top + 1 {
                    let progress = (top + 1 - y) as f64 / (top + 1 - start) as f64;
                    let r = if column {
                        1.25 + 0.50 * extra as f64
                    } else {
                        0.55 + progress
                            * (spread - 0.35)
                            * if (top - y) % 2 == 0 { 1.0 } else { 0.69 }
                    };
                    tufts.push((dx, y, dz, r, 0.75));
                }
                add(dx, top + 2, dz, TreeKind::Leaf);
            } else {
                tufts.push((
                    dx,
                    top,
                    dz,
                    spread * 0.68,
                    if flat {
                        1.15
                    } else {
                        2.0 + 0.55 * extra as f64
                    },
                ));
            }
        }
    }
    let width = foliage.width_scale(stage);
    let thickness = if foliage.rainforest { 1.22 } else { 1.0 };
    for (cx, cy, cz, r, h) in tufts {
        let (r, h) = (r * width, h * thickness);
        let radius = r.ceil() as i32;
        let half = h.ceil() as i32;
        for dy in -half..=half {
            for dz in -radius..=radius {
                for dx in -radius..=radius {
                    let q = (dx * dx + dz * dz) as f64 / (r * r) + (dy as f64 / h).powi(2);
                    if q < 0.77
                        || (q < 1.28 && q < 0.77 + 0.51 * hash3(cx + dx, cy + dy, cz + dz, salt))
                    {
                        add(cx + dx, cy + dy, cz + dz, TreeKind::Leaf);
                    }
                }
            }
        }
    }
    cells
}
