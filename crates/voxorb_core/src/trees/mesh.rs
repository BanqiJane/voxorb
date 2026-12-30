//! Squared, tapering pieces with bark UVs aligned with each limb.
//! The falling tree uses the very same mesh, minus its soil-bound roots.
use super::{TreeKind, TreePart, DIRECTIONS};
use crate::block_ids::block;
use crate::eclipse::Vec3d as V;
use crate::noise::hash2;
use crate::surface_topology::surface_block;
use crate::textures::{block_tile_index, tile_uv, FaceRole};
use crate::world::{BlockPos, MeshBuffer, World};

const UP: V = V::new(0., 1., 0.);
fn xyz(p: V) -> [f32; 3] {
    [p.x as f32, p.y as f32, p.z as f32]
}

struct Bark<'a> {
    out: &'a mut MeshBuffer,
    light: [f32; 2],
    id: u8,
}

impl Bark<'_> {
    fn face(&mut self, corners: [V; 4], end: bool, width: f64) {
        let [a, b, c, _] = corners;
        let normal = (b - a).cross(c - a).normalize();
        let bark = match self.id {
            block::DARK_OAK_LOG => 1.45,
            block::SPRUCE_LOG | block::MANGROVE_LOG => 1.22,
            _ => 1.0,
        };
        let shade = bark * (0.87 + 0.15 * normal.y - 0.08 * normal.x.abs()) as f32;
        let role = if end { FaceRole::Top } else { FaceRole::Side };
        let [u, v, right, bottom] = tile_uv(block_tile_index(self.id, role));
        let right = if end {
            right
        } else {
            u + (right - u) * width.clamp(0.18, 1.0) as f32
        };
        let uv = [[u, bottom], [right, bottom], [u, v], [right, v]];
        self.out.light.extend([self.light; 4]);
        self.out.push_quad(
            corners.map(xyz),
            xyz(normal),
            uv,
            [[shade, shade, shade, 1.]; 4],
            false,
        );
    }

    fn segment(&mut self, start: V, end: V, from: f64, to: f64, caps: [bool; 2]) {
        let direction = (end - start).normalize();
        let axis = if direction.y > 0.99 { UP } else { direction };
        let side = if axis.y.abs() > 0.999 {
            V::new(1., 0., 0.)
        } else {
            axis.cross(UP).normalize()
        };
        let across = axis.cross(side);
        let ring = |point: V, r: f64| {
            [
                side + across,
                across - side,
                (side + across).scale(-1.),
                side - across,
            ]
            .map(|v| point + v.scale(r))
        };
        let (lo, hi) = (ring(start, from), ring(end, to));
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.face([lo[i], lo[j], hi[i], hi[j]], false, from + to);
        }
        if caps[0] {
            self.face([lo[1], lo[0], lo[2], lo[3]], true, 1.);
        }
        if caps[1] {
            self.face([hi[0], hi[1], hi[3], hi[2]], true, 1.);
        }
    }

    fn roots(&mut self, world: &World, center: V, radius: f64, outside: V, base: BlockPos) {
        let salt = base.0 ^ base.2.rotate_left(9);
        let mangrove = self.id == block::MANGROVE_LOG;
        let scale = (radius / 0.34).min(1.);
        for (i, (x, z)) in DIRECTIONS.into_iter().enumerate() {
            let dir = V::new(x as f64, 0., z as f64).normalize();
            let roll = hash2(i as i32, base.1, salt);
            if (outside.length_sq() > 0. && dir.dot(outside) < 0.4)
                || (i % 2 != 0 && roll < 0.46 && !mangrove)
            {
                continue;
            }
            let side = dir.cross(UP).scale(roll - 0.5);
            let start = center
                + dir.scale(radius * 0.65)
                + UP.scale(scale * if mangrove { 1.42 } else { 0.39 + roll * 0.34 });
            let knee = center
                + dir.scale(radius + scale * (0.21 + roll * 0.23))
                + UP.scale(if mangrove { 0.53 } else { 0.12 });
            // Follow the lower bank on a slope. At a cliff the root bends
            // back into the soil under the trunk instead of hanging in air.
            let settle = |point: V| {
                let (tx, tz) = (point.x.floor() as i32, point.z.floor() as i32);
                for depth in 1..=3 {
                    let below = world.get_block_raw(tx, base.1 - depth, tz);
                    if crate::blocks::block_def(below).solid || crate::block_ids::is_water(below) {
                        return point - UP.scale((depth - 1) as f64);
                    }
                }
                center + dir.scale(radius * 0.9) - UP.scale(0.22)
            };
            let tip = settle(
                center + dir.scale(radius + scale * (0.78 + roll * 0.65)) + side - UP.scale(0.10),
            );
            self.segment(start, knee, radius * 0.50, 0.14 * scale, [false, false]);
            self.segment(
                knee - dir.scale(0.08),
                tip,
                0.15 * scale,
                0.055 * scale,
                [false, true],
            );
            if scale >= 1. && roll > 0.52 && tip.y > center.y - 0.20 {
                self.segment(
                    knee,
                    settle(
                        knee + dir.scale(0.55)
                            - dir.cross(UP).scale(0.52)
                            - UP.scale(if mangrove { 0.67 } else { 0.24 }),
                    ),
                    0.10,
                    0.04,
                    [false, true],
                );
            }
        }
    }
}

impl World {
    pub(crate) fn mesh_wood(
        &self,
        out: &mut MeshBuffer,
        pos: BlockPos,
        id: u8,
        part: TreePart,
        falling: bool,
    ) {
        let (x, y, z) = pos;
        let p = surface_block(x, z, self.terrain.surface_size.unwrap_or_default());
        let kind = if p.flip_z {
            part.kind.mirrored()
        } else {
            part.kind
        };
        let mut light = [0.; 2];
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (sky, block) = self.get_light(x + dx, y, z + dz);
            light[0] = f32::max(light[0], sky as f32 / 15.);
            light[1] = f32::max(light[1], block as f32 / 15.);
        }
        let mut bark = Bark { out, light, id };
        let center = V::new(x as f64 + 0.5, y as f64, z as f64 + 0.5);
        match kind {
            TreeKind::Trunk { diameter, corner } => {
                let bottom = diameter as f64 / 32.;
                let above = self
                    .tree_part((x, y + 1, z))
                    .filter(|a| a.base == part.base);
                let top = match above.map(|a| a.kind) {
                    Some(TreeKind::Trunk { diameter, .. }) => diameter as f64 / 32.,
                    _ => bottom * 0.82,
                };
                // Taper each quarter towards the common center of a 2x2 trunk.
                let outside = V::new(corner[0] as f64, 0., corner[1] as f64);
                let start = center + outside.scale(bottom - 0.5);
                let end = center + UP + outside.scale(top - 0.5);
                let cut = y == part.base.1;
                let capped = !matches!(above.map(|a| a.kind), Some(TreeKind::Trunk { .. }));
                bark.segment(
                    start,
                    end,
                    bottom,
                    top,
                    [
                        cut && (falling || self.get_block_raw(x, y - 1, z) == block::AIR),
                        capped,
                    ],
                );
                if cut && !falling && diameter >= 8 {
                    bark.roots(self, start, bottom, outside, part.base);
                }
            }
            TreeKind::Branch {
                step: [dx, dy, dz],
                diameter,
            } => {
                let dir = V::new(dx as f64, dy as f64, dz as f64);
                let node = center + UP.scale(0.5);
                let r = diameter as f64 / 32.;
                let tangent = dir.normalize();
                let twig = self
                    .tree_part((x, y + 1, z))
                    .is_some_and(|a| a.base == part.base && a.kind == TreeKind::Leaf);
                bark.segment(
                    node - dir - tangent.scale(0.05),
                    node + tangent.scale(r * 0.75),
                    r * 1.15,
                    r * 0.80,
                    [false, !twig],
                );
                if twig {
                    bark.segment(
                        node - tangent.scale(0.04),
                        node + UP.scale(0.86) + tangent.scale(0.24),
                        r * 0.75,
                        r * 0.38,
                        [false, true],
                    );
                }
            }
            _ => {}
        }
    }
}
