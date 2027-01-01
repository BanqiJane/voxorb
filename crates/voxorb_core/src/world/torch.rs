use super::{block, block_def, tile_uv, BlockAccess, BlockPos, ChunkKey, MeshBuffer, World, CHUNK};
use crate::eclipse::Vec3d;
use crate::shapes::{rot_box, rot_xz, torch_wall_dir, ShapeBox, FACING_DIRS};

// Model a north-facing torch first, with the wall at z = 1.
const LIFT: f32 = 0.20;
const LEAN: f32 = 0.26;
const RADIUS: f32 = 0.10;

impl World {
    pub(crate) fn check_wall_torches(&mut self, (x, y, z): BlockPos) {
        for (dx, dz) in FACING_DIRS {
            let (tx, tz) = (x + dx, z + dz);
            if self.get_block_raw(tx, y, tz) == block::TORCH
                && torch_wall_dir(self.get_meta(tx, y, tz)) == Some((dx, dz))
            {
                self.check_stack((tx, y, tz));
            }
        }
    }

    // Either the torch or its wall can load first. Check saved torches only
    // after both chunks have their edits and tree geometry.
    pub(super) fn recheck_torches(&mut self, key: ChunkKey, mut torches: Vec<BlockPos>) {
        for (dx, dz) in FACING_DIRS {
            let neighbor = self.chunk_key(key.0 + dx, key.1 + dz);
            let Some(edits) = self.edits.get(&neighbor) else {
                continue;
            };
            if !self.chunks.contains_key(&neighbor) {
                continue;
            }
            for (&(lx, y, lz), &id) in edits {
                if id != block::TORCH {
                    continue;
                }
                let x = neighbor.0 * CHUNK + lx as i32;
                let z = neighbor.1 * CHUNK + lz as i32;
                let Some((nx, nz)) = torch_wall_dir(self.get_meta(x, y as i32, z)) else {
                    continue;
                };
                let (sx, sz) = self.canonical_xz(x - nx, z - nz);
                if Self::chunk_of(sx, sz).0 == key {
                    torches.push((x, y as i32, z));
                }
            }
        }
        for pos in torches {
            self.check_stack(pos);
        }
    }

    /// Ray tests and the selection outline use the same local bounds.
    pub fn selection_bounds(&self, (x, y, z): BlockPos, id: u8) -> Option<ShapeBox> {
        if id != block::TORCH {
            return self.wood_bounds(x, y, z);
        }
        let meta = self.get_meta(x, y, z);
        let h = block_def(id).cross_height;
        let lo = 0.5 - RADIUS;
        let hi = 0.5 + RADIUS;
        Some(if torch_wall_dir(meta).is_some() {
            rot_box(
                ShapeBox::new(lo, LIFT, 1. - LEAN - RADIUS, hi, LIFT + h, 1.),
                meta,
            )
        } else {
            ShapeBox::new(lo, 0., lo, hi, h, hi)
        })
    }
}

impl MeshBuffer {
    pub(super) fn torch(&mut self, (x, y, z): BlockPos, meta: u8, light: [f32; 2]) {
        let wall = torch_wall_dir(meta).is_some();
        let h = block_def(block::TORCH).cross_height;
        let lift = if wall { LIFT } else { 0. };
        let tip = if wall { 1. - LEAN } else { 0.5 };
        let head = lift + h * 0.5;
        let point = |u, v, w| {
            let (u, w) = rot_xz(0.5 + u, w, meta);
            Vec3d::new(u as f64, v as f64, w as f64)
        };
        let mut quad = |[a, b, c, d]: [Vec3d; 4], uv, shade| {
            let n = (b - a).cross(c - a).normalize();
            let points = [a, b, c, d].map(|p| {
                [
                    x as f32 + p.x as f32,
                    y as f32 + p.y as f32,
                    z as f32 + p.z as f32,
                ]
            });
            self.light.extend([light; 4]);
            self.push_quad(
                points,
                [n.x as f32, n.y as f32, n.z as f32],
                uv,
                [[shade, shade, shade, 1.]; 4],
                false,
            );
        };

        // The lower half of the sprite has a two-texel handle. Give it a
        // square cross section and cut the foot flush against the support.
        let [u0, v0, u1, v1] = tile_uv(block::TORCH);
        let middle = (v0 + v1) * 0.5;
        let uv = |margin: f32, bottom, top| {
            let pad = (u1 - u0) * margin / 16.;
            let (l, r) = (u0 + pad, u1 - pad);
            [[l, bottom], [r, bottom], [l, top], [r, top]]
        };
        let r = RADIUS * 0.5;
        let corners = [(-r, -r), (-r, r), (r, r), (r, -r)];
        let foot = corners.map(|(u, w)| {
            if wall {
                point(u, lift + (w + r) * 1.3, 1.)
            } else {
                point(u, 0., tip + w)
            }
        });
        let top = corners.map(|(u, w)| point(u, head, tip + w));
        for i in 0..4 {
            let j = (i + 1) % 4;
            quad([foot[i], foot[j], top[i], top[j]], uv(7., v1, middle), 0.85);
        }
        quad(
            [top[0], top[1], top[3], top[2]],
            uv(7., middle, v0 + (v1 - v0) * 0.35),
            1.,
        );

        // The flame rises vertically even when the stick leans away from a wall.
        for sign in [-1., 1.] {
            let edge = |u, v| point(u, v, tip + sign * u);
            quad(
                [
                    edge(-RADIUS, head),
                    edge(RADIUS, head),
                    edge(-RADIUS, lift + h),
                    edge(RADIUS, lift + h),
                ],
                uv(6., middle, v0),
                1.,
            );
        }
    }
}
