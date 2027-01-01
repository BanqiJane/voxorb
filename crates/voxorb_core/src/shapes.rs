//! Non-full block shapes, meta bit layout, double chest pairing, and AABB collision.

use crate::block_ids::{block, is_log_block};
use crate::blocks::{block_def, ShapeKind};

/// 0=North(0,-1), 1=East(+1,0), 2=South(0,+1), 3=West(-1,0)
pub const FACING_DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

// Zero stays compatible with standing torches in existing saves. Wall
// torches store the outward normal of the clicked face in the low bits.
const WALL_TORCH: u8 = 4;

pub(crate) fn torch_meta(nx: i32, ny: i32, nz: i32) -> Option<u8> {
    match (nx, ny, nz) {
        (0, 1, 0) => Some(0),
        (_, 0, _) => FACING_DIRS
            .iter()
            .position(|&dir| dir == (nx, nz))
            .map(|face| WALL_TORCH | face as u8),
        _ => None,
    }
}

pub(crate) fn torch_wall_dir(meta: u8) -> Option<(i32, i32)> {
    (meta & WALL_TORCH != 0).then(|| FACING_DIRS[(meta & 3) as usize])
}

#[derive(Debug, Clone, Copy)]
pub struct ShapeBox {
    pub x0: f32,
    pub y0: f32,
    pub z0: f32,
    pub x1: f32,
    pub y1: f32,
    pub z1: f32,
    /// Bitmask of face indices (0:-X, 1:+X, 2:-Y, 3:+Y, 4:-Z, 5:+Z) to skip rendering.
    pub skip_mask: u8,
}

impl ShapeBox {
    pub const fn new(x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32) -> Self {
        Self {
            x0,
            y0,
            z0,
            x1,
            y1,
            z1,
            skip_mask: 0,
        }
    }

    pub(crate) fn intersects_ray(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> bool {
        let mut near = 0.0_f32;
        let mut far = max_dist;
        for (i, (min, max)) in [(self.x0, self.x1), (self.y0, self.y1), (self.z0, self.z1)]
            .into_iter()
            .enumerate()
        {
            if dir[i].abs() < 1e-8 {
                if !(min..=max).contains(&origin[i]) {
                    return false;
                }
            } else {
                let a = (min - origin[i]) / dir[i];
                let b = (max - origin[i]) / dir[i];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        near <= far
    }

    pub const fn with_skip(mut self, face_idx: u8) -> Self {
        self.skip_mask |= 1 << face_idx;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChestPair {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub dx: i32,
    pub dz: i32,
    pub facing: u8,
}

/// Trait abstracting block + meta queries for shapes and collision.
pub trait BlockAccess {
    fn get_block(&self, x: i32, y: i32, z: i32) -> u8;
    fn get_meta(&self, x: i32, y: i32, z: i32) -> u8;
    fn wood_bounds(&self, _x: i32, _y: i32, _z: i32) -> Option<ShapeBox> {
        None
    }
    fn surface_size(&self) -> Option<i32> {
        None
    }
}

#[inline]
pub fn snow_layer_count(meta: u8) -> u8 {
    ((meta & 7) + 1).min(8)
}

/// Feet sink into the uppermost layer.
pub(crate) fn snow_collision_height(meta: u8) -> f32 {
    (snow_layer_count(meta) - 1) as f32 / 8.0
}

#[inline]
pub fn rot_xz(x: f32, z: f32, rot: u8) -> (f32, f32) {
    match rot & 3 {
        0 => (x, z),
        1 => (1.0 - z, x),
        2 => (1.0 - x, 1.0 - z),
        _ => (z, 1.0 - x),
    }
}

pub fn rot_box(b: ShapeBox, rot: u8) -> ShapeBox {
    let corners = [
        rot_xz(b.x0, b.z0, rot),
        rot_xz(b.x1, b.z0, rot),
        rot_xz(b.x0, b.z1, rot),
        rot_xz(b.x1, b.z1, rot),
    ];
    let mut x0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut z0 = f32::INFINITY;
    let mut z1 = f32::NEG_INFINITY;
    for (x, z) in corners {
        x0 = x0.min(x);
        x1 = x1.max(x);
        z0 = z0.min(z);
        z1 = z1.max(z);
    }
    ShapeBox {
        x0,
        y0: b.y0,
        z0,
        x1,
        y1: b.y1,
        z1,
        skip_mask: b.skip_mask,
    }
}

pub fn mirror_block_facing(id: u8, meta: u8) -> u8 {
    let directional = matches!(
        block_def(id).shape,
        Some(
            ShapeKind::FenceGate
                | ShapeKind::Door
                | ShapeKind::Trapdoor
                | ShapeKind::Stairs
                | ShapeKind::Chest
                | ShapeKind::Barrel
                | ShapeKind::Sign,
        )
    );
    if directional || (id == block::TORCH && torch_wall_dir(meta).is_some()) {
        (meta & !3) | (2u8.wrapping_sub(meta) & 3)
    } else {
        meta
    }
}

pub fn can_connect<W: BlockAccess + ?Sized>(world: &W, x: i32, y: i32, z: i32) -> bool {
    let id = world.get_block(x, y, z);
    if id == block::AIR || id == block::WATER {
        return false;
    }
    let def = block_def(id);
    def.solid
        || matches!(
            def.shape,
            Some(ShapeKind::Fence | ShapeKind::FenceGate | ShapeKind::Door | ShapeKind::Bars)
        )
}

pub fn get_chest_pair<W: BlockAccess + ?Sized>(
    world: &W,
    wx: i32,
    wy: i32,
    wz: i32,
) -> Option<ChestPair> {
    if world.get_block(wx, wy, wz) != block::CHEST {
        return None;
    }
    let facing = world.get_meta(wx, wy, wz) & 3;
    let front = FACING_DIRS[facing as usize];
    let rx = -front.1;
    let rz = front.0;

    let same_at = |x: i32, z: i32| {
        world.get_block(x, wy, z) == block::CHEST && (world.get_meta(x, wy, z) & 3) == facing
    };
    let neg = same_at(wx - rx, wz - rz);
    let pos = same_at(wx + rx, wz + rz);
    if neg == pos {
        return None;
    }
    let sign = if pos { 1 } else { -1 };
    let px = wx + rx * sign;
    let pz = wz + rz * sign;
    if same_at(px + rx * sign, pz + rz * sign) {
        return None;
    }
    Some(ChestPair {
        x: px,
        y: wy,
        z: pz,
        dx: rx * sign,
        dz: rz * sign,
        facing,
    })
}

pub fn get_shape_boxes<W: BlockAccess + ?Sized>(
    id: u8,
    meta: u8,
    world: Option<&W>,
    wx: i32,
    wy: i32,
    wz: i32,
) -> Vec<ShapeBox> {
    let Some(shape) = block_def(id).shape else {
        return vec![ShapeBox::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)];
    };
    let rot = meta & 3;
    let open = (meta & 4) != 0;
    let top = (meta & 8) != 0;

    match shape {
        ShapeKind::Slab => {
            if top {
                vec![ShapeBox::new(0.0, 0.5, 0.0, 1.0, 1.0, 1.0)]
            } else {
                vec![ShapeBox::new(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)]
            }
        }
        ShapeKind::Stairs => vec![
            ShapeBox::new(0.0, 0.0, 0.0, 1.0, 0.5, 1.0),
            rot_box(
                ShapeBox::new(0.0, 0.5, 0.0, 1.0, 1.0, 0.5).with_skip(2),
                rot,
            ),
        ],
        ShapeKind::Fence => {
            let mut boxes = vec![ShapeBox::new(
                6.0 / 16.0,
                0.0,
                6.0 / 16.0,
                10.0 / 16.0,
                1.5,
                10.0 / 16.0,
            )];
            if let Some(w) = world {
                let arms: [(i32, i32, f32, f32, f32, f32); 4] = [
                    (0, -1, 6.0 / 16.0, 10.0 / 16.0, 0.0, 6.0 / 16.0),
                    (1, 0, 10.0 / 16.0, 1.0, 6.0 / 16.0, 10.0 / 16.0),
                    (0, 1, 6.0 / 16.0, 10.0 / 16.0, 10.0 / 16.0, 1.0),
                    (-1, 0, 0.0, 6.0 / 16.0, 6.0 / 16.0, 10.0 / 16.0),
                ];
                for (dx, dz, x0, x1, z0, z1) in arms {
                    if can_connect(w, wx + dx, wy, wz + dz) {
                        boxes.push(ShapeBox::new(x0, 6.0 / 16.0, z0, x1, 9.0 / 16.0, z1));
                        boxes.push(ShapeBox::new(x0, 12.0 / 16.0, z0, x1, 15.0 / 16.0, z1));
                    }
                }
            }
            boxes
        }
        ShapeKind::FenceGate => {
            if open {
                vec![rot_box(
                    ShapeBox::new(0.0, 0.0, 0.0, 2.0 / 16.0, 1.5, 1.0),
                    rot,
                )]
            } else {
                let raw = [
                    ShapeBox::new(0.0, 0.0, 6.0 / 16.0, 2.0 / 16.0, 1.5, 10.0 / 16.0),
                    ShapeBox::new(14.0 / 16.0, 0.0, 6.0 / 16.0, 1.0, 1.5, 10.0 / 16.0),
                    ShapeBox::new(
                        2.0 / 16.0,
                        2.0 / 16.0,
                        6.0 / 16.0,
                        14.0 / 16.0,
                        5.0 / 16.0,
                        10.0 / 16.0,
                    ),
                    ShapeBox::new(
                        2.0 / 16.0,
                        12.0 / 16.0,
                        6.0 / 16.0,
                        14.0 / 16.0,
                        15.0 / 16.0,
                        10.0 / 16.0,
                    ),
                    ShapeBox::new(
                        3.0 / 16.0,
                        5.0 / 16.0,
                        6.5 / 16.0,
                        5.0 / 16.0,
                        12.0 / 16.0,
                        9.5 / 16.0,
                    ),
                    ShapeBox::new(
                        7.0 / 16.0,
                        5.0 / 16.0,
                        6.5 / 16.0,
                        9.0 / 16.0,
                        12.0 / 16.0,
                        9.5 / 16.0,
                    ),
                    ShapeBox::new(
                        11.0 / 16.0,
                        5.0 / 16.0,
                        6.5 / 16.0,
                        13.0 / 16.0,
                        12.0 / 16.0,
                        9.5 / 16.0,
                    ),
                ];
                raw.into_iter().map(|b| rot_box(b, rot)).collect()
            }
        }
        ShapeKind::Door => {
            let b = if open {
                ShapeBox::new(0.0, 0.0, 0.0, 3.0 / 16.0, 1.0, 1.0)
            } else {
                ShapeBox::new(0.0, 0.0, 0.0, 1.0, 1.0, 3.0 / 16.0)
            };
            vec![rot_box(b, rot)]
        }
        ShapeKind::Trapdoor => {
            if open {
                vec![rot_box(
                    ShapeBox::new(0.0, 0.0, 0.0, 1.0, 1.0, 3.0 / 16.0),
                    rot,
                )]
            } else if top {
                vec![ShapeBox::new(0.0, 13.0 / 16.0, 0.0, 1.0, 1.0, 1.0)]
            } else {
                vec![ShapeBox::new(0.0, 0.0, 0.0, 1.0, 3.0 / 16.0, 1.0)]
            }
        }
        ShapeKind::Chest => {
            let mut b = ShapeBox::new(
                1.0 / 16.0,
                0.0,
                1.0 / 16.0,
                15.0 / 16.0,
                14.0 / 16.0,
                15.0 / 16.0,
            );
            if let Some(w) = world {
                if let Some(pair) = get_chest_pair(w, wx, wy, wz) {
                    if pair.dx == 1 {
                        b.x1 = 1.0;
                        b = b.with_skip(1);
                    } else if pair.dx == -1 {
                        b.x0 = 0.0;
                        b = b.with_skip(0);
                    } else if pair.dz == 1 {
                        b.z1 = 1.0;
                        b = b.with_skip(5);
                    } else if pair.dz == -1 {
                        b.z0 = 0.0;
                        b = b.with_skip(4);
                    }
                }
            }
            vec![b]
        }
        ShapeKind::Barrel => vec![ShapeBox::new(
            1.0 / 16.0,
            0.0,
            1.0 / 16.0,
            15.0 / 16.0,
            1.0,
            15.0 / 16.0,
        )],
        ShapeKind::Bars => {
            let mut boxes = vec![ShapeBox::new(
                7.0 / 16.0,
                0.0,
                7.0 / 16.0,
                9.0 / 16.0,
                1.0,
                9.0 / 16.0,
            )];
            if let Some(w) = world {
                let arms: [(i32, i32, f32, f32, f32, f32); 4] = [
                    (0, -1, 7.0 / 16.0, 9.0 / 16.0, 0.0, 7.0 / 16.0),
                    (1, 0, 9.0 / 16.0, 1.0, 7.0 / 16.0, 9.0 / 16.0),
                    (0, 1, 7.0 / 16.0, 9.0 / 16.0, 9.0 / 16.0, 1.0),
                    (-1, 0, 0.0, 7.0 / 16.0, 7.0 / 16.0, 9.0 / 16.0),
                ];
                for (dx, dz, x0, x1, z0, z1) in arms {
                    if can_connect(w, wx + dx, wy, wz + dz) {
                        boxes.push(ShapeBox::new(x0, 4.0 / 16.0, z0, x1, 6.0 / 16.0, z1));
                        boxes.push(ShapeBox::new(x0, 10.0 / 16.0, z0, x1, 12.0 / 16.0, z1));
                    }
                }
            }
            boxes
        }
        ShapeKind::Sign => vec![
            ShapeBox::new(
                7.0 / 16.0,
                0.0,
                7.0 / 16.0,
                9.0 / 16.0,
                7.0 / 16.0,
                9.0 / 16.0,
            ),
            rot_box(
                ShapeBox::new(
                    1.0 / 16.0,
                    7.0 / 16.0,
                    7.0 / 16.0,
                    15.0 / 16.0,
                    15.0 / 16.0,
                    9.0 / 16.0,
                ),
                rot,
            ),
        ],
        ShapeKind::SnowLayer => {
            let h = snow_layer_count(meta) as f32 / 8.0;
            vec![ShapeBox::new(0.0, 0.0, 0.0, 1.0, h, 1.0)]
        }
    }
}

pub fn get_collision_boxes<W: BlockAccess + ?Sized>(
    id: u8,
    meta: u8,
    world: Option<&W>,
    wx: i32,
    wy: i32,
    wz: i32,
) -> Vec<ShapeBox> {
    let def = block_def(id);
    if !def.solid {
        return Vec::new();
    }
    // BlockAccess returns the metadata in the caller's chart.
    match def.shape {
        None => vec![ShapeBox::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)],
        Some(ShapeKind::Door | ShapeKind::Trapdoor) if (meta & 4) != 0 => Vec::new(),
        Some(ShapeKind::Sign) => Vec::new(),
        Some(ShapeKind::SnowLayer) => {
            let height = snow_collision_height(meta);
            if height == 0.0 {
                Vec::new()
            } else {
                vec![ShapeBox::new(0.0, 0.0, 0.0, 1.0, height, 1.0)]
            }
        }
        Some(ShapeKind::Fence) => {
            let mut out = vec![ShapeBox::new(
                6.0 / 16.0,
                0.0,
                6.0 / 16.0,
                10.0 / 16.0,
                1.5,
                10.0 / 16.0,
            )];
            if let Some(w) = world {
                let arms: [(i32, i32, f32, f32, f32, f32); 4] = [
                    (0, -1, 6.0 / 16.0, 10.0 / 16.0, 0.0, 6.0 / 16.0),
                    (1, 0, 10.0 / 16.0, 1.0, 6.0 / 16.0, 10.0 / 16.0),
                    (0, 1, 6.0 / 16.0, 10.0 / 16.0, 10.0 / 16.0, 1.0),
                    (-1, 0, 0.0, 6.0 / 16.0, 6.0 / 16.0, 10.0 / 16.0),
                ];
                for (dx, dz, x0, x1, z0, z1) in arms {
                    if can_connect(w, wx + dx, wy, wz + dz) {
                        out.push(ShapeBox::new(x0, 0.0, z0, x1, 1.5, z1));
                    }
                }
            }
            out
        }
        Some(_) => get_shape_boxes(id, meta, world, wx, wy, wz),
    }
}

pub fn aabb_blocked<W: BlockAccess + ?Sized>(
    world: &W,
    min_x: f32,
    min_y: f32,
    min_z: f32,
    max_x: f32,
    max_y: f32,
    max_z: f32,
) -> bool {
    let eps = 1e-6_f32;
    let x0 = min_x.floor() as i32;
    let x1 = (max_x - eps).floor() as i32;
    let y0 = ((min_y.floor() as i32) - 1).max(0);
    let y1 = (max_y - eps).floor() as i32;
    let z0 = min_z.floor() as i32;
    let z1 = (max_z - eps).floor() as i32;

    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                let id = world.get_block(x, y, z);
                if id == block::AIR {
                    continue;
                }
                let def = block_def(id);
                if !def.solid {
                    continue;
                }
                let intersects = |b: ShapeBox| {
                    max_x > x as f32 + b.x0 + eps
                        && min_x < x as f32 + b.x1 - eps
                        && max_y > y as f32 + b.y0 + eps
                        && min_y < y as f32 + b.y1 - eps
                        && max_z > z as f32 + b.z0 + eps
                        && min_z < z as f32 + b.z1 - eps
                };
                if def.shape.is_none() {
                    let wood = if is_log_block(id) {
                        world.wood_bounds(x, y, z)
                    } else {
                        None
                    };
                    if intersects(wood.unwrap_or(ShapeBox::new(0., 0., 0., 1., 1., 1.))) {
                        return true;
                    }
                } else {
                    let meta = world.get_meta(x, y, z);
                    if get_collision_boxes(id, meta, Some(world), x, y, z)
                        .into_iter()
                        .any(intersects)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}
