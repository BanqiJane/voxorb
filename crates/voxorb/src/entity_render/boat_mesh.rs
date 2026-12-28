//! Oak clinker dinghy. All fixed fittings share a single vertex-coloured mesh.
use crate::rowing::{BLADE_TIP, GRIP, LOCK_Y, LOCK_Z, SEAT, SIDES};
use bevy::{math::vec3, prelude::*};
use voxorb_core::{
    boats::{BOAT_W, HULL, PASSENGER_Z},
    world::MeshBuffer,
};

const WALNUT: u32 = 0x59331f;
const OAK: u32 = 0xb8753d;
const HONEY: u32 = 0xd99e5c;
const GOLD: u32 = 0xe4ae56;
const TEAL: u32 = 0x1d5257;
const CREAM: u32 = 0xf6daa0;

#[derive(Default)]
struct Timber(MeshBuffer);

impl Timber {
    // The two pairs of vertices are the corresponding edges at adjacent stations.
    fn face(&mut self, mut p: [Vec3; 4], outward: Vec3, rgb: u32) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
        if n.dot(outward) < 0. {
            p.swap(0, 1);
            p.swap(2, 3);
            n = -n;
        }
        let tint = Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8).to_linear();
        self.0.push_quad(
            p.map(|p| p.to_array()),
            n.to_array(),
            [[0.; 2]; 4],
            [tint.to_f32_array(); 4],
            false,
        );
    }

    fn block(&mut self, center: Vec3, size: Vec3, color: u32) {
        for (axis, u, v) in [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
        ] {
            let (u, v) = (u * size * 0.5, v * size * 0.5);
            for side in SIDES {
                let c = center + axis * size * (0.5 * side);
                self.face(
                    [c - u - v, c + u - v, c - u + v, c + u + v],
                    axis * side,
                    color,
                );
            }
        }
    }

    fn finish(self) -> Mesh {
        crate::voxel_render::to_bevy_mesh(self.0).unwrap()
    }
}

// The keel is shorter than the sheer line. Rake both stems and lift the ends
// of the floor so that the bottom does not form a square corner at the water.
fn section((z, w, rail): (f32, f32, f32), side: f32, t: f32) -> Vec3 {
    let end = ((z.abs() - 0.85) / 0.9).max(0.).powi(2);
    let bottom = vec3(
        w * 0.55 * side,
        -0.325 + end * 0.16,
        z - z.signum() * end * 0.21,
    );
    let top = vec3(w * side, rail, z);
    bottom.lerp(top, t) + Vec3::X * (side * w * t * (1. - t) * 0.47)
}

fn hull_buffer() -> Timber {
    let mut b = Timber::default();
    for pair in HULL.windows(2) {
        let (a, c) = (pair[0], pair[1]);
        for side in SIDES {
            let out = Vec3::X * side;
            // The narrow dark edges separate strakes even when shadows are disabled.
            for (lo, hi, color) in [
                (0., 0.30, WALNUT),
                (0.30, 0.325, 0x493024),
                (0.325, 0.51, 0x9c582e),
                (0.51, 0.535, WALNUT),
                (0.535, 0.71, OAK),
                (0.71, 0.735, WALNUT),
                (0.735, 0.84, 0xce8b48),
                (0.84, 0.88, CREAM),
                (0.88, 1., TEAL),
            ] {
                let plank = |s| [section(s, side, lo), section(s, side, hi)];
                let ([p, q], [r, s]) = (plank(a), plank(c));
                b.face([p, q, r, s], out, color);
            }
            let inner = |s: (f32, f32, f32), t| section(s, side, t) - out * (s.1 * 0.12);
            for (lo, hi, color) in [
                (0., 0.46, 0x754127),
                (0.46, 0.7, 0x986039),
                (0.7, 1., 0xb47b46),
            ] {
                b.face(
                    [inner(a, lo), inner(a, hi), inner(c, lo), inner(c, hi)],
                    -out,
                    color,
                );
            }
            // Raised cap rail with a pale bevel on the inside edge.
            let rim = |s: (f32, f32, f32)| {
                let p = section(s, side, 1.);
                let w = s.1.min(0.115);
                [
                    p + out * 0.02,
                    p + out * 0.02 + Vec3::Y * 0.041,
                    p - out * w * 0.70 + Vec3::Y * 0.041,
                    p - out * w + Vec3::Y * 0.027,
                    p - out * w,
                ]
            };
            let (ra, rc) = (rim(a), rim(c));
            for (i, (n, color)) in [
                (out, WALNUT),
                (Vec3::Y, 0x834724),
                (Vec3::Y, HONEY),
                (-out, WALNUT),
                (Vec3::NEG_Y, WALNUT),
            ]
            .into_iter()
            .enumerate()
            {
                let j = (i + 1) % 5;
                b.face([ra[i], ra[j], rc[i], rc[j]], n, color);
            }
        }
        let edge = |s| section(s, 1., 0.);
        let span = |s, x| edge(s) * vec3(x, 1., 1.);
        b.face(
            [span(a, -1.), span(a, 1.), span(c, -1.), span(c, 1.)],
            Vec3::NEG_Y,
            WALNUT,
        );
        let floor = |s, x| section(s, 1., 0.32) * vec3(x, 1., 1.);
        for i in 0..7 {
            let x = i as f32 * 2. / 7. - 1.;
            let end = x + 2. / 7.;
            let color = [0xb27139, 0xc5864b, 0xb97b44][i % 3];
            for (l, r, col) in [(x, end - 0.022, color), (end - 0.022, end, WALNUT)] {
                b.face(
                    [floor(a, l), floor(a, r), floor(c, l), floor(c, r)],
                    Vec3::Y,
                    col,
                );
            }
        }
    }
    // A solid transom aft, a narrow stem forward.
    for s in [HULL[0], HULL[HULL.len() - 1]] {
        let out = Vec3::Z * s.0.signum();
        for (lo, hi, col) in [
            (0., 0.32, WALNUT),
            (0.32, 0.56, 0x9c582e),
            (0.56, 0.84, OAK),
            (0.84, 0.88, CREAM),
            (0.88, 1., TEAL),
        ] {
            let face = [
                section(s, -1., lo),
                section(s, 1., lo),
                section(s, -1., hi),
                section(s, 1., hi),
            ];
            b.face(face, out, col);
            b.face(face.map(|p| p - out * 0.042), -out, OAK);
        }
        b.block(
            vec3(0., s.2 + 0.016, s.0),
            vec3(2. * s.1 + 0.04, 0.063, 0.11),
            WALNUT,
        );
    }
    // Short foredeck and aft corner braces follow the rise of the rail.
    for pair in HULL[..3].windows(2).chain(HULL[7..].windows(2)) {
        let edge = |s, x| section(s, x, 1.) - Vec3::Y * 0.014;
        for (l, r, col) in [
            (-1., -0.36, OAK),
            (-0.36, -0.33, WALNUT),
            (-0.33, 0.33, HONEY),
            (0.33, 0.36, WALNUT),
            (0.36, 1., OAK),
        ] {
            let a = edge(pair[0], l);
            let c = edge(pair[1], l);
            let p = [a, edge(pair[0], r), c, edge(pair[1], r)];
            b.face(p, Vec3::Y, col);
        }
    }
    for (z, w) in [(-1.18, 0.89), (1.36, 1.035)] {
        let y = if z < 0. { 0.246 } else { 0.236 };
        b.block(vec3(0., y, z), vec3(w, 0.085, 0.04), WALNUT);
    }
    // Split oak thwarts with cross supports, plugs and a brass rowlock on each side.
    for (z, w) in [(SEAT.z, 1.215), (PASSENGER_Z, 1.107)] {
        for side in SIDES {
            b.block(
                vec3(side * (w * 0.5 - 0.10), -0.045, z),
                vec3(0.075, 0.24, 0.29),
                WALNUT,
            );
            let z = z + side * 0.082;
            b.block(
                vec3(0., 0.057, z),
                vec3(w, 0.08, 0.155),
                if side > 0. { 0xcd884b } else { HONEY },
            );
            for x in SIDES {
                b.block(
                    vec3(x * (w * 0.5 - 0.10), 0.099, z),
                    vec3(0.027, 0.008, 0.027),
                    WALNUT,
                );
            }
        }
    }
    for side in SIDES {
        let x = side * BOAT_W * 0.5;
        b.block(vec3(x, 0.243, LOCK_Z), vec3(0.11, 0.069, 0.18), 0x493729);
        b.block(
            vec3(x, LOCK_Y - 0.05, LOCK_Z),
            vec3(0.071, 0.055, 0.073),
            GOLD,
        );
        for end in SIDES {
            b.block(
                vec3(x, LOCK_Y, LOCK_Z + end * 0.066),
                vec3(0.049, 0.112, 0.031),
                GOLD,
            );
        }
    }
    // Bow cleat and two turns of mooring line.
    b.block(vec3(0., 0.40, -1.51), vec3(0.077, 0.104, 0.066), WALNUT);
    b.block(vec3(0., 0.45, -1.51), vec3(0.257, 0.041, 0.06), GOLD);
    for r in [0.086, 0.12] {
        for i in 0..16 {
            let point = |i: i32, r| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 16.).sin_cos();
                vec3(s * r, 0.335 - 0.265 * c * r, -1.324 + c * r)
            };
            b.face(
                [
                    point(i, r),
                    point(i, r + 0.027),
                    point(i + 1, r),
                    point(i + 1, r + 0.027),
                ],
                Vec3::Y,
                if i % 2 == 0 { CREAM } else { 0xd9ae70 },
            );
        }
    }
    b
}

pub fn hull() -> Mesh {
    hull_buffer().finish()
}

pub fn oar(side: f32) -> Mesh {
    let mut b = Timber::default();
    // Octagonal cross-sections flatten out into a broad, tapered blade.
    let section = |(x, h, d): (f32, f32, f32)| {
        [
            (1., 0.58),
            (0.74, 1.),
            (-0.74, 1.),
            (-1., 0.58),
            (-1., -0.58),
            (-0.74, -1.),
            (0.74, -1.),
            (1., -0.58),
        ]
        .map(|(y, z)| vec3(x * side, h * y, d * z))
    };
    let mut last = section((-GRIP - 0.115, 0.035, 0.035));
    let cap = |b: &mut Timber, r: [Vec3; 8], n| {
        for i in 0..3 {
            b.face([r[i], r[i + 1], r[7 - i], r[6 - i]], n, WALNUT);
        }
    };
    cap(&mut b, last, -side * Vec3::X);
    for (x, h, d, col) in [
        (-GRIP - 0.09, 0.043, 0.043, WALNUT),
        (-GRIP + 0.095, 0.04, 0.04, 0x854524),
        (-GRIP + 0.12, 0.032, 0.032, GOLD),
        (-0.075, 0.036, 0.036, HONEY),
        (0.075, 0.036, 0.036, WALNUT),
        (0.79, 0.029, 0.029, OAK),
        (0.93, 0.102, 0.025, HONEY),
        (1.23, 0.119, 0.021, HONEY),
        (1.26, 0.119, 0.021, CREAM),
        (1.33, 0.116, 0.02, TEAL),
        (BLADE_TIP, 0.082, 0.017, WALNUT),
    ] {
        let next = section((x, h, d));
        for i in 0..8 {
            let j = (i + 1) % 8;
            let n = (last[i] + last[j]) * vec3(0., 1., 1.);
            b.face([last[i], last[j], next[i], next[j]], n, col);
        }
        last = next;
    }
    cap(&mut b, last, side * Vec3::X);
    b.finish()
}
