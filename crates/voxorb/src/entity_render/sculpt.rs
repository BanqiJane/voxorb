//! Painted voxel pieces, batched into one vertex-colored mesh per moving part.
//! Artists' units are centimetres. Only the joint transforms use world units.
use bevy::prelude::*;
use voxorb_core::world::MeshBuffer;

#[derive(Default)]
pub(super) struct Sculpt(MeshBuffer);

impl Sculpt {
    pub fn build(self) -> Mesh {
        crate::voxel_render::to_bevy_mesh(self.0).expect("empty body part")
    }

    pub fn block(&mut self, pos: [f32; 3], size: [f32; 3], rgb: u32) {
        self.piece(pos, size, 0., Quat::IDENTITY, rgb);
    }

    pub fn bevel(&mut self, pos: [f32; 3], size: [f32; 3], cut: f32, rgb: u32) {
        self.piece(pos, size, cut, Quat::IDENTITY, rgb);
    }

    pub fn piece(&mut self, pos: [f32; 3], size: [f32; 3], cut: f32, rot: Quat, rgb: u32) {
        let center = Vec3::from_array(pos);
        let half = Vec3::from_array(size) * 0.5;
        let cut = cut.min(half.min_element() * 0.95);
        let inner = half - Vec3::splat(cut);
        let color = Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8).to_linear();
        let mut face = |mut points: [Vec3; 4], normal: Vec3| {
            let [a, b, c, _] = points;
            if (b - a).cross(c - a).dot(normal) < 0. {
                points.swap(1, 2);
            }
            let normal = rot * normal.normalize();
            let tint = (color.to_vec3() * (0.94 + 0.1 * normal.y))
                .extend(1.)
                .to_array();
            self.0.push_quad(
                points.map(|v| ((center + rot * v) * 0.01).to_array()),
                normal.to_array(),
                [[0.; 2]; 4],
                [tint; 4],
                false,
            );
        };
        for [x, y, z] in [
            [Vec3::X, Vec3::Y, Vec3::Z],
            [Vec3::Y, Vec3::Z, Vec3::X],
            [Vec3::Z, Vec3::X, Vec3::Y],
        ] {
            for sign in [-1., 1.] {
                let n = x * sign;
                let base = n * half;
                let (u, v) = (y * inner, z * inner);
                face([base - u - v, base + u - v, base - u + v, base + u + v], n);
                if cut > 0. {
                    for side in [-y, y] {
                        let mid = (n + side) * inner;
                        let (a, b) = (mid + cut * n, mid + cut * side);
                        face([a - v, b - v, a + v, b + v], n + side);
                    }
                }
            }
        }
        if cut > 0. {
            for x in [Vec3::X, Vec3::NEG_X] {
                for y in [Vec3::Y, Vec3::NEG_Y] {
                    for z in [Vec3::Z, Vec3::NEG_Z] {
                        let n = x + y + z;
                        let p = n * inner;
                        face([p + x * cut, p + y * cut, p + z * cut, p + z * cut], n);
                    }
                }
            }
        }
    }
}
