use super::{block, tile_uv, MeshBuffer};
use crate::textures::{LOTUS_CENTER, LOTUS_PETAL, LOTUS_RHIZOME};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

impl MeshBuffer {
    /// The stalk uses the ordinary crossed plant quads. Build the other parts
    /// around its centre, with the outer petals spreading wider than the inner ones.
    pub(super) fn lotus(&mut self, id: u8, [x, y, z]: [f32; 3], light: [f32; 2]) {
        let rotation = ((x as i32 ^ (z as i32).rotate_left(1)) & 3) as f32 * FRAC_PI_2;
        let mut quad = |tile, angle: f32, points: [[f32; 3]; 4], shade| {
            let (s, c) = angle.sin_cos();
            let points =
                points.map(|[u, h, v]| [x + 0.5 + u * c - v * s, y + h, z + 0.5 + u * s + v * c]);
            let [a, b, c, d] = tile_uv(tile);
            self.light.extend([light; 4]);
            self.push_quad(
                points,
                [0., 1., 0.],
                [[a, d], [c, d], [a, b], [c, b]],
                [[shade, shade, shade, 1.]; 4],
                false,
            );
        };
        if id == block::LOTUS_ROOT {
            let angle = rotation + FRAC_PI_4;
            quad(
                LOTUS_RHIZOME,
                angle,
                [
                    [-0.48, 0., 0.],
                    [0.48, 0., 0.],
                    [-0.48, 0.19, 0.],
                    [0.48, 0.19, 0.],
                ],
                0.72,
            );
            quad(
                LOTUS_RHIZOME,
                angle,
                [
                    [-0.48, 0.13, 0.10],
                    [0.48, 0.13, 0.10],
                    [-0.48, 0.13, -0.10],
                    [0.48, 0.13, -0.10],
                ],
                0.92,
            );
            return;
        }
        quad(
            block::LOTUS_LEAF,
            rotation,
            [
                [-0.5, 0., 0.5],
                [0.5, 0., 0.5],
                [-0.5, 0., -0.5],
                [0.5, 0., -0.5],
            ],
            0.85,
        );
        if id == block::LOTUS_FLOWER {
            for i in 0..8 {
                let angle = rotation + i as f32 * FRAC_PI_4;
                for (offset, w, r, h, shade) in [
                    (0., 0.146, 0.36, 0.44, 0.60),
                    (FRAC_PI_4 * 0.5, 0.105, 0.225, 0.485, 0.88),
                ] {
                    quad(
                        LOTUS_PETAL,
                        angle + offset,
                        [[-w, 0.30, 0.], [w, 0.30, 0.], [-w, h, -r], [w, h, -r]],
                        shade,
                    );
                }
            }
            quad(
                LOTUS_CENTER,
                rotation,
                [
                    [-0.112, 0.442, 0.112],
                    [0.112, 0.442, 0.112],
                    [-0.112, 0.442, -0.112],
                    [0.112, 0.442, -0.112],
                ],
                0.78,
            );
        }
    }
}
