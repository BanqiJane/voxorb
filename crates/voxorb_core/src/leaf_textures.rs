//! Better Leaves style procedural pixel-art leaf atlas:
//! - 16x16 organic cutout leaf cube tiles with 4-tier shading in top-left 128x128 quadrant
//! - 32x32 fluffy crossed leaf fronds (Frond A in top-right 128x128, Frond B in bottom-left 128x128)
//! - Packed into a 256x256 RGBA8 atlas with top-left origin (`v = 0` top, `v = 1` bottom).

use crate::block_ids::block;
use crate::textures::{ATLAS_TILES_X, ATLAS_WIDTH, TILE_PX};

pub const LEAF_COLS: usize = 4;
pub const LEAF_CELL: usize = 32;
pub const LEAF_INNER: usize = 16;
pub const LEAF_FROND_SIZE: usize = 32;
pub const LEAF_ATLAS_SIZE: usize = 256;

/// Effective pixel rows in each 32x32 crossed frond (16px = 1 block).
pub const LEAF_FROND_TOP_PX: usize = 4; // top buffer -> y + 1.3125
pub const LEAF_FROND_FLOOR_PX: usize = 25; // floor-clipped bottom -> y + 0.0
pub const LEAF_FROND_AIR_PX: usize = 28; // hanging bottom -> y - 0.1875

#[derive(Debug, Clone, Copy)]
pub struct FrondUv {
    pub u0: f32,
    pub u1: f32,
    pub v_top: f32,
    pub v_bot_air: f32,
    pub v_bot_floor: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeafStyle {
    Oak,
    Broad,
    Rainforest,
    Birch,
    Acacia,
    Spruce,
    Pine,
}

#[derive(Debug, Clone, Copy)]
struct LeafRecipe {
    block_id: u8,
    slot: usize,
    style: LeafStyle,
    seed: u32,
    deep: [u8; 3],
    mid: [u8; 3],
    base: [u8; 3],
    bright: [u8; 3],
}

const LEAF_RECIPES: [LeafRecipe; 11] = [
    LeafRecipe {
        block_id: block::LEAVES,
        slot: 0,
        style: LeafStyle::Oak,
        seed: 10911,
        deep: [44, 66, 22],
        mid: [70, 98, 34],
        base: [98, 132, 46],
        bright: [138, 172, 62],
    },
    LeafRecipe {
        block_id: block::JUNGLE_LEAVES,
        slot: 1,
        style: LeafStyle::Broad,
        seed: 62111,
        deep: [32, 74, 24],
        mid: [52, 112, 36],
        base: [78, 146, 48],
        bright: [118, 182, 66],
    },
    LeafRecipe {
        block_id: block::ACACIA_LEAVES,
        slot: 2,
        style: LeafStyle::Acacia,
        seed: 62211,
        deep: [74, 84, 30],
        mid: [104, 118, 44],
        base: [134, 148, 58],
        bright: [168, 180, 78],
    },
    LeafRecipe {
        block_id: block::MANGROVE_LEAVES,
        slot: 3,
        style: LeafStyle::Broad,
        seed: 62311,
        deep: [30, 64, 34],
        mid: [50, 96, 52],
        base: [76, 128, 70],
        bright: [108, 160, 94],
    },
    LeafRecipe {
        block_id: block::DARK_OAK_LEAVES,
        slot: 4,
        style: LeafStyle::Oak,
        seed: 62411,
        deep: [26, 48, 20],
        mid: [44, 76, 30],
        base: [64, 102, 42],
        bright: [92, 134, 58],
    },
    LeafRecipe {
        block_id: block::POPLAR_LEAVES,
        slot: 5,
        style: LeafStyle::Oak,
        seed: 62511,
        deep: [64, 96, 28],
        mid: [98, 138, 42],
        base: [134, 174, 58],
        bright: [174, 208, 82],
    },
    LeafRecipe {
        block_id: block::POPLAR_LEAVES_GOLD,
        slot: 6,
        style: LeafStyle::Oak,
        seed: 63911,
        deep: [142, 98, 24],
        mid: [186, 140, 38],
        base: [220, 178, 56],
        bright: [248, 218, 94],
    },
    LeafRecipe {
        block_id: block::POPLAR_LEAVES_AMBER,
        slot: 7,
        style: LeafStyle::Oak,
        seed: 64011,
        deep: [122, 54, 22],
        mid: [168, 86, 34],
        base: [208, 122, 46],
        bright: [242, 166, 76],
    },
    LeafRecipe {
        block_id: block::BIRCH_LEAVES,
        slot: 8,
        style: LeafStyle::Birch,
        seed: 62611,
        deep: [54, 88, 38],
        mid: [82, 124, 56],
        base: [112, 156, 76],
        bright: [148, 190, 102],
    },
    LeafRecipe {
        block_id: block::SPRUCE_LEAVES,
        slot: 9,
        style: LeafStyle::Spruce,
        seed: 62711,
        deep: [24, 52, 40],
        mid: [40, 78, 58],
        base: [60, 106, 78],
        bright: [88, 138, 102],
    },
    LeafRecipe {
        block_id: block::PINE_LEAVES,
        slot: 10,
        style: LeafStyle::Pine,
        seed: 62811,
        deep: [28, 58, 32],
        mid: [46, 88, 48],
        base: [68, 118, 66],
        bright: [98, 150, 88],
    },
];

// Large leaves show repeats easily. Use spare atlas slots for alternate
// patterns without adding new blocks to the inventory or the main atlas.
pub(crate) const RAINFOREST_SLOT: usize = LEAF_RECIPES.len();
pub(crate) const RAINFOREST_VARIANTS: usize = 4;

pub fn leaf_slot_for_block(id: u8) -> usize {
    match id {
        block::LEAVES => 0,
        block::JUNGLE_LEAVES => 1,
        block::ACACIA_LEAVES => 2,
        block::MANGROVE_LEAVES => 3,
        block::DARK_OAK_LEAVES => 4,
        block::POPLAR_LEAVES => 5,
        block::POPLAR_LEAVES_GOLD => 6,
        block::POPLAR_LEAVES_AMBER => 7,
        block::BIRCH_LEAVES => 8,
        block::SPRUCE_LEAVES => 9,
        block::PINE_LEAVES => 10,
        _ => 0,
    }
}

/// Returns `[u0, v0, u1, v1]` for the 16x16 cube face tile in top-left UV space (`v0` = top, `v1` = bottom).
pub fn leaf_cube_uv(slot: usize) -> [f32; 4] {
    let s = slot.min(15);
    let col = s % LEAF_COLS;
    let row = s / LEAF_COLS;
    let x0 = (col * LEAF_CELL) as f32;
    let y0 = (row * LEAF_CELL) as f32;
    let sz = LEAF_ATLAS_SIZE as f32;
    let inset = 0.15 / sz;
    [
        x0 / sz + inset,
        y0 / sz + inset,
        (x0 + LEAF_INNER as f32) / sz - inset,
        (y0 + LEAF_INNER as f32) / sz - inset,
    ]
}

/// Returns UV coordinates for a 32x32 crossed leaf frond (`variant_b == false` -> Frond A, `true` -> Frond B)
/// in top-left UV space (`v_top < v_bot`).
pub fn leaf_frond_uv(slot: usize, variant_b: bool) -> FrondUv {
    let s = slot.min(15);
    let col = s % LEAF_COLS;
    let row = s / LEAF_COLS;
    let (ox, oy) = if variant_b { (0, 128) } else { (128, 0) };
    let x0 = (ox + col * LEAF_FROND_SIZE) as f32;
    let y0 = (oy + row * LEAF_FROND_SIZE) as f32;
    let sz = LEAF_ATLAS_SIZE as f32;
    let inset = 0.15 / sz;
    FrondUv {
        u0: x0 / sz + inset,
        u1: (x0 + LEAF_FROND_SIZE as f32) / sz - inset,
        v_top: (y0 + LEAF_FROND_TOP_PX as f32) / sz + inset,
        v_bot_air: (y0 + LEAF_FROND_AIR_PX as f32) / sz - inset,
        v_bot_floor: (y0 + LEAF_FROND_FLOOR_PX as f32) / sz - inset,
    }
}

struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    fn new(seed: u32) -> Self {
        Self { a: seed }
    }

    fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6d2b_79f5);
        let mut t = (self.a ^ (self.a >> 15)).wrapping_mul(1 | self.a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

fn clamp_byte(v: f64) -> u8 {
    v.clamp(0.0, 255.0) as u8
}

fn stamps_for(style: LeafStyle) -> &'static [&'static [(i32, i32, i32)]] {
    match style {
        LeafStyle::Oak => &[
            &[
                (0, -1, 1),
                (-1, 0, 1),
                (0, 0, 0),
                (1, 0, 0),
                (0, 1, -1),
                (1, 1, -1),
            ],
            &[
                (-1, -1, 1),
                (0, -1, 0),
                (-1, 0, 0),
                (0, 0, 0),
                (1, 0, -1),
                (0, 1, -1),
            ],
            &[
                (0, -1, 1),
                (1, -1, 1),
                (-1, 0, 0),
                (0, 0, 0),
                (1, 0, -1),
                (-1, 1, -1),
                (0, 1, -1),
            ],
            &[(-1, -1, 1), (0, -1, 1), (0, 0, 0), (1, 0, 0), (1, 1, -1)],
        ],
        LeafStyle::Broad => &[
            &[
                (-1, -1, 1),
                (0, -1, 1),
                (-1, 0, 0),
                (0, 0, 0),
                (1, 0, 0),
                (0, 1, -1),
                (1, 1, -1),
            ],
            &[
                (0, -1, 1),
                (1, -1, 1),
                (-1, 0, 0),
                (0, 0, 0),
                (1, 0, 0),
                (-1, 1, -1),
                (0, 1, -1),
            ],
            &[
                (-1, 0, 1),
                (0, -1, 1),
                (0, 0, 0),
                (1, 0, 0),
                (0, 1, -1),
                (1, 1, -1),
            ],
        ],
        LeafStyle::Rainforest => &[
            &[
                (-2, -1, 1),
                (-1, -1, 1),
                (0, -1, 0),
                (-2, 0, 0),
                (-1, 0, 0),
                (0, 0, 1),
                (1, 0, 0),
                (-1, 1, -1),
                (0, 1, -1),
                (1, 1, 0),
                (2, 1, -1),
                (1, 2, -1),
            ],
            &[
                (0, -2, 1),
                (1, -2, 1),
                (-1, -1, 0),
                (0, -1, 1),
                (1, -1, 0),
                (-1, 0, 0),
                (0, 0, 1),
                (1, 0, -1),
                (-2, 1, -1),
                (-1, 1, 0),
                (0, 1, -1),
                (-2, 2, -1),
            ],
        ],
        LeafStyle::Birch => &[
            &[(0, -1, 1), (-1, 0, 0), (0, 0, 0), (1, 0, -1), (0, 1, -1)],
            &[(-1, -1, 1), (0, -1, 0), (0, 0, 0), (1, 0, -1)],
            &[(0, -1, 1), (1, -1, 0), (-1, 0, 0), (0, 0, -1), (1, 0, -1)],
        ],
        LeafStyle::Acacia => &[
            &[
                (-1, 0, 1),
                (0, 0, 0),
                (1, 0, 0),
                (2, 0, -1),
                (0, -1, 1),
                (1, 1, -1),
            ],
            &[(-1, -1, 1), (0, -1, 1), (-1, 0, 0), (0, 0, 0), (1, 0, -1)],
            &[(-2, 0, 1), (-1, 0, 0), (0, 0, 0), (1, 0, -1), (-1, 1, -1)],
        ],
        LeafStyle::Spruce => &[
            &[
                (0, -1, 1),
                (-1, 0, 0),
                (0, 0, 0),
                (1, 0, 0),
                (-1, 1, -1),
                (1, 1, -1),
            ],
            &[(0, -1, 1), (0, 0, 0), (-1, 1, 0), (0, 1, -1), (1, 1, -1)],
            &[(-1, -1, 1), (0, -1, 1), (0, 0, 0), (1, 0, -1), (0, 1, -1)],
        ],
        LeafStyle::Pine => &[
            &[
                (0, -1, 1),
                (-1, 0, 1),
                (0, 0, 0),
                (1, 0, 0),
                (-1, 1, -1),
                (0, 1, -1),
                (1, 1, -1),
            ],
            &[
                (-1, -1, 1),
                (1, -1, 1),
                (0, 0, 0),
                (-1, 1, -1),
                (0, 1, -1),
                (1, 1, -1),
            ],
            &[(0, -1, 1), (-1, 0, 0), (0, 0, 0), (1, 0, -1), (0, 1, -1)],
        ],
    }
}

fn tone_color(recipe: &LeafRecipe, level: i32, jitter: f64) -> [u8; 3] {
    let palette = [recipe.deep, recipe.mid, recipe.base, recipe.bright];
    let c = palette[level.clamp(0, 3) as usize];
    [
        clamp_byte(c[0] as f64 + jitter),
        clamp_byte(c[1] as f64 + jitter),
        clamp_byte(c[2] as f64 + jitter * 0.65),
    ]
}

struct PixelGrid {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
    alpha: Vec<u8>,
}

impl PixelGrid {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            rgb: vec![0; w * h * 3],
            alpha: vec![0; w * h],
        }
    }

    fn set(&mut self, x: i32, y: i32, c: [u8; 3], a: u8) {
        if x < 0 || x >= self.w as i32 || y < 0 || y >= self.h as i32 {
            return;
        }
        let i = y as usize * self.w + x as usize;
        self.rgb[i * 3] = c[0];
        self.rgb[i * 3 + 1] = c[1];
        self.rgb[i * 3 + 2] = c[2];
        self.alpha[i] = a;
    }
}

fn stamp_leaf(
    grid: &mut PixelGrid,
    (cx, cy): (i32, i32),
    stamp: &[(i32, i32, i32)],
    recipe: &LeafRecipe,
    base_level: i32,
    rng: &mut Mulberry32,
    wrap: bool,
) {
    let flip_x = if rng.next_f64() < 0.5 { -1 } else { 1 };
    let flip_y = if rng.next_f64() < 0.35 { -1 } else { 1 };
    for &(dx, dy, tone_off) in stamp {
        let mut px = cx + dx * flip_x;
        let mut py = cy + dy * flip_y;
        if wrap {
            px = px.rem_euclid(grid.w as i32);
            py = py.rem_euclid(grid.h as i32);
        } else if px < 0 || px >= grid.w as i32 || py < 0 || py >= grid.h as i32 {
            continue;
        }
        let jitter = (rng.next_f64() - 0.5) * 10.0;
        let rgb = tone_color(recipe, base_level + tone_off, jitter);
        grid.set(px, py, rgb, 255);
    }
}

fn render_cube_leaf_tile(recipe: &LeafRecipe) -> PixelGrid {
    let s = LEAF_INNER;
    let mut grid = PixelGrid::new(s, s);
    let mut rng = Mulberry32::new(recipe.seed);
    let stamps = stamps_for(recipe.style);
    let is_conifer = matches!(recipe.style, LeafStyle::Spruce | LeafStyle::Pine);
    let is_acacia = recipe.style == LeafStyle::Acacia;

    let layers = [
        (
            4usize,
            if is_conifer {
                0.16
            } else if is_acacia {
                0.34
            } else {
                0.28
            },
            1i32,
        ),
        (
            4usize,
            if is_conifer {
                0.24
            } else if is_acacia {
                0.40
            } else {
                0.34
            },
            2i32,
        ),
        (3usize, if is_conifer { 0.30 } else { 0.32 }, 2i32),
    ];

    for (li, &(grid_n, skip, base_level)) in layers.iter().enumerate() {
        let step = s as f64 / grid_n as f64;
        for gy in 0..grid_n {
            for gx in 0..grid_n {
                if rng.next_f64() < skip {
                    continue;
                }
                let cx = (((gx as f64 + rng.next_f64()) * step).floor() as usize) % s;
                let cy = (((gy as f64 + rng.next_f64()) * step).floor() as usize) % s;
                let stamp = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
                let level = base_level
                    + if li == 2 && rng.next_f64() < 0.45 {
                        1
                    } else {
                        0
                    };
                stamp_leaf(
                    &mut grid,
                    (cx as i32, cy as i32),
                    stamp,
                    recipe,
                    level,
                    &mut rng,
                    true,
                );
            }
        }
    }

    let mut opaque = grid.alpha.iter().filter(|&&a| a != 0).count();
    let (target_min, target_max) = match recipe.style {
        LeafStyle::Rainforest => (0.76, 0.84),
        LeafStyle::Spruce | LeafStyle::Pine => (0.64, 0.78),
        LeafStyle::Acacia => (0.50, 0.62),
        _ => (0.56, 0.68),
    };

    let mut guard = 0;
    while (opaque as f64 / (s * s) as f64) > target_max && guard < 40 {
        guard += 1;
        let hx = (rng.next_f64() * s as f64) as usize & 15;
        let hy = (rng.next_f64() * s as f64) as usize & 15;
        let offsets = [(0usize, 0usize), (1, 0), (0, 1)];
        let count = if rng.next_f64() < 0.55 { 2 } else { 3 };
        for &(ox, oy) in offsets.iter().take(count) {
            let px = (hx + ox) & 15;
            let py = (hy + oy) & 15;
            let idx = py * s + px;
            if grid.alpha[idx] != 0 {
                grid.alpha[idx] = 0;
                opaque -= 1;
            }
        }
    }

    guard = 0;
    while (opaque as f64 / (s * s) as f64) < target_min && guard < 24 {
        guard += 1;
        let cx = (rng.next_f64() * s as f64) as i32;
        let cy = (rng.next_f64() * s as f64) as i32;
        let stamp = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
        stamp_leaf(&mut grid, (cx, cy), stamp, recipe, 2, &mut rng, true);
        opaque = grid.alpha.iter().filter(|&&a| a != 0).count();
    }

    // Subtle edge light/shadow bevel next to cutout holes
    let orig_alpha = grid.alpha.clone();
    for y in 0..s {
        for x in 0..s {
            let i = y * s + x;
            if orig_alpha[i] == 0 {
                continue;
            }
            let up_empty = orig_alpha[((y + s - 1) & 15) * s + x] == 0;
            let down_empty = orig_alpha[((y + 1) & 15) * s + x] == 0;
            if up_empty && !down_empty {
                grid.rgb[i * 3] = clamp_byte(grid.rgb[i * 3] as f64 + 10.0);
                grid.rgb[i * 3 + 1] = clamp_byte(grid.rgb[i * 3 + 1] as f64 + 12.0);
                grid.rgb[i * 3 + 2] = clamp_byte(grid.rgb[i * 3 + 2] as f64 + 5.0);
            } else if down_empty && !up_empty {
                grid.rgb[i * 3] = clamp_byte(grid.rgb[i * 3] as f64 - 10.0);
                grid.rgb[i * 3 + 1] = clamp_byte(grid.rgb[i * 3 + 1] as f64 - 12.0);
                grid.rgb[i * 3 + 2] = clamp_byte(grid.rgb[i * 3 + 2] as f64 - 6.0);
            }
        }
    }

    grid
}

fn render_frond_tile(recipe: &LeafRecipe, variant_seed: u32) -> PixelGrid {
    let s = LEAF_FROND_SIZE;
    let mut grid = PixelGrid::new(s, s);
    let mut rng = Mulberry32::new(recipe.seed ^ variant_seed);
    let stamps = stamps_for(recipe.style);
    let is_conifer = matches!(recipe.style, LeafStyle::Spruce | LeafStyle::Pine);
    let is_acacia = recipe.style == LeafStyle::Acacia;

    let y_top = LEAF_FROND_TOP_PX as i32;
    let y_bot = (LEAF_FROND_AIR_PX - 1) as i32;

    let stamp_clamped = |grid: &mut PixelGrid,
                         rng: &mut Mulberry32,
                         cx: i32,
                         cy: i32,
                         stamp: &[(i32, i32, i32)],
                         base_level: i32| {
        let flip_x = if rng.next_f64() < 0.5 { -1 } else { 1 };
        let flip_y = if rng.next_f64() < 0.4 { -1 } else { 1 };
        for &(dx, dy, tone_off) in stamp {
            let px = cx + dx * flip_x;
            let py = cy + dy * flip_y;
            if px < 1 || px > (s as i32 - 2) || py < y_top || py > y_bot {
                continue;
            }
            let h_norm = (py - y_top) as f64 / (y_bot - y_top) as f64;
            let height_bias = if h_norm < 0.30 {
                1
            } else if h_norm > 0.72 {
                -1
            } else {
                0
            };
            let jitter = (rng.next_f64() - 0.5) * 10.0;
            let rgb = tone_color(recipe, base_level + tone_off + height_bias, jitter);
            grid.set(px, py, rgb, 255);
        }
    };

    // 1) Side protruding leaf clusters
    for &ry in &[8i32, 12, 16, 20, 23] {
        for side in 0..2 {
            if rng.next_f64() < if is_acacia { 0.25 } else { 0.14 } {
                continue;
            }
            let reach = 2 + (rng.next_f64() * 4.0) as i32;
            let cx = if side == 0 {
                reach
            } else {
                s as i32 - 1 - reach
            };
            let cy = ry + ((rng.next_f64() * 3.0) as i32 - 1);
            let st1 = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
            let lvl = if rng.next_f64() < 0.45 { 2 } else { 1 };
            stamp_clamped(&mut grid, &mut rng, cx, cy, st1, lvl);
            let in_x = if side == 0 { cx + 3 } else { cx - 3 };
            let dy = if rng.next_f64() < 0.5 { 0 } else { 1 };
            let st2 = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
            stamp_clamped(&mut grid, &mut rng, in_x, cy + dy, st2, 1);
        }
    }

    // 2) Top canopy tips
    for &tx in &[5i32, 9, 13, 18, 22, 26] {
        if rng.next_f64() < 0.16 {
            continue;
        }
        let cx = tx + ((rng.next_f64() * 3.0) as i32 - 1);
        let cy = y_top + 1 + (rng.next_f64() * 4.0) as i32;
        let st1 = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
        stamp_clamped(&mut grid, &mut rng, cx, cy, st1, 2);
        let dx = if rng.next_f64() < 0.5 { -1 } else { 1 };
        let st2 = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
        stamp_clamped(&mut grid, &mut rng, cx + dx, cy + 3, st2, 1);
    }

    // 3) Bottom hanging leaves
    for &bx in &[6i32, 11, 16, 21, 25] {
        if rng.next_f64() < 0.22 {
            continue;
        }
        let cx = bx + ((rng.next_f64() * 3.0) as i32 - 1);
        let cy = y_bot - 1 - (rng.next_f64() * 3.0) as i32;
        let st = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
        stamp_clamped(&mut grid, &mut rng, cx, cy, st, 1);
    }

    // 4) Central lacy foliage
    let inner_skip = if recipe.style == LeafStyle::Rainforest {
        0.20
    } else if is_conifer {
        0.30
    } else if is_acacia {
        0.48
    } else {
        0.40
    };
    for gy in 0..4 {
        for gx in 0..5 {
            if rng.next_f64() < inner_skip {
                continue;
            }
            let cx = 6 + ((gx as f64 + rng.next_f64()) * 4.0).floor() as i32;
            let cy = 9 + ((gy as f64 + rng.next_f64()) * 3.8).floor() as i32;
            let st = stamps[(rng.next_f64() * stamps.len() as f64) as usize % stamps.len()];
            let lvl = if rng.next_f64() < 0.5 { 2 } else { 1 };
            stamp_clamped(&mut grid, &mut rng, cx, cy, st, lvl);
        }
    }

    // 5) Outer leaf tips
    for _ in 0..10 {
        let angle = rng.next_f64() * std::f64::consts::TAU;
        let rx = 11.0 + rng.next_f64() * 3.5;
        let ry = 8.5 + rng.next_f64() * 2.8;
        let px = (15.5 + angle.cos() * rx).round() as i32;
        let py = (15.5 + angle.sin() * ry).round() as i32;
        if px < 1 || px > (s as i32 - 2) || py < y_top || py > y_bot {
            continue;
        }
        let rgb = tone_color(
            recipe,
            if py < 14 { 3 } else { 2 },
            (rng.next_f64() - 0.5) * 10.0,
        );
        grid.set(px, py, rgb, 255);
        if rng.next_f64() < 0.65 && px < (s as i32 - 2) {
            let rgb2 = tone_color(
                recipe,
                if py < 14 { 2 } else { 1 },
                (rng.next_f64() - 0.5) * 10.0,
            );
            grid.set(px + 1, py, rgb2, 255);
        }
    }

    // 6) Remove isolated single-pixel specks
    let snap = grid.alpha.clone();
    for y in LEAF_FROND_TOP_PX..LEAF_FROND_AIR_PX {
        for x in 1..(s - 1) {
            let idx = y * s + x;
            if snap[idx] == 0 {
                continue;
            }
            let nb = (snap[idx - 1] != 0) as u8
                + (snap[idx + 1] != 0) as u8
                + (snap[idx - s] != 0) as u8
                + (snap[idx + s] != 0) as u8;
            if nb == 0 {
                grid.alpha[idx] = 0;
            }
        }
    }

    grid
}

fn blit_grid(dst: &mut [u8], dst_w: usize, grid: &PixelGrid, dst_x: usize, dst_y: usize) {
    for y in 0..grid.h {
        for x in 0..grid.w {
            let si = y * grid.w + x;
            let di = ((dst_y + y) * dst_w + (dst_x + x)) * 4;
            dst[di] = grid.rgb[si * 3];
            dst[di + 1] = grid.rgb[si * 3 + 1];
            dst[di + 2] = grid.rgb[si * 3 + 2];
            dst[di + 3] = grid.alpha[si];
        }
    }
}

/// Builds the 256x256 RGBA8 Better Leaves pixel-art atlas (cube faces + Frond A + Frond B).
pub fn build_leaf_atlas() -> Vec<u8> {
    let mut pixels = vec![0u8; LEAF_ATLAS_SIZE * LEAF_ATLAS_SIZE * 4];
    let jungle = LEAF_RECIPES[leaf_slot_for_block(block::JUNGLE_LEAVES)];
    let rainforest = (0..RAINFOREST_VARIANTS).map(|i| LeafRecipe {
        slot: RAINFOREST_SLOT + i,
        style: LeafStyle::Rainforest,
        seed: jungle.seed + i as u32 * 137,
        base: [66, 136, 46],
        bright: [104, 170, 64],
        ..jungle
    });
    for recipe in LEAF_RECIPES.into_iter().chain(rainforest) {
        let col = recipe.slot % LEAF_COLS;
        let row = recipe.slot / LEAF_COLS;

        let cube = render_cube_leaf_tile(&recipe);
        blit_grid(
            &mut pixels,
            LEAF_ATLAS_SIZE,
            &cube,
            col * LEAF_CELL,
            row * LEAF_CELL,
        );

        let frond_a = render_frond_tile(&recipe, 0x9e37_79b9);
        blit_grid(
            &mut pixels,
            LEAF_ATLAS_SIZE,
            &frond_a,
            128 + col * LEAF_FROND_SIZE,
            row * LEAF_FROND_SIZE,
        );

        let frond_b = render_frond_tile(&recipe, 0x517c_c1b7);
        blit_grid(
            &mut pixels,
            LEAF_ATLAS_SIZE,
            &frond_b,
            col * LEAF_FROND_SIZE,
            128 + row * LEAF_FROND_SIZE,
        );
    }
    pixels
}

/// Blits the 16x16 Better Leaves cube tiles 1:1 into the main 256x256 procedural block atlas
/// so UI/drops/fallback stay visually identical to the dedicated leaf atlas.
pub fn copy_leaf_cubes_into_main_atlas(main_pixels: &mut [u8], leaf_pixels: &[u8]) {
    for recipe in &LEAF_RECIPES {
        let lcol = recipe.slot % LEAF_COLS;
        let lrow = recipe.slot / LEAF_COLS;
        let sx0 = lcol * LEAF_CELL;
        let sy0 = lrow * LEAF_CELL;

        let mcol = (recipe.block_id as usize) % ATLAS_TILES_X;
        let mrow = (recipe.block_id as usize) / ATLAS_TILES_X;
        let dx0 = mcol * TILE_PX;
        let dy0 = mrow * TILE_PX;

        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let si = ((sy0 + y) * LEAF_ATLAS_SIZE + (sx0 + x)) * 4;
                let di = ((dy0 + y) * ATLAS_WIDTH + (dx0 + x)) * 4;
                main_pixels[di..di + 4].copy_from_slice(&leaf_pixels[si..si + 4]);
            }
        }
    }
}
