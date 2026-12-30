//! Solid tool models. Dimensions are in centimetres, with the grip at the origin.
//! All cameras and dropped items share the same mesh handles.
use crate::voxel_render::to_bevy_mesh;
use bevy::{
    math::{vec2, vec3},
    prelude::*,
};
use std::collections::HashMap;
use voxorb_core::{
    block_ids::{block, item},
    blocks::{item_def, ItemDef, ToolKind},
    world::MeshBuffer,
};

#[derive(Resource)]
pub struct ToolModels {
    pub meshes: HashMap<u16, Handle<Mesh>>,
    pub material: Handle<StandardMaterial>,
}

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let models = (1..=voxorb_core::block_ids::MAX_ITEM_ID)
        .filter_map(item_def)
        .filter_map(|def| {
            let buf = model(def)?;
            Some((def.id, meshes.add(to_bevy_mesh(buf).unwrap())))
        })
        .collect();
    commands.insert_resource(ToolModels {
        meshes: models,
        material: materials.add(StandardMaterial {
            perceptual_roughness: 0.43,
            reflectance: 0.32,
            ..default()
        }),
    });
}

const BRASS: u32 = 0xf0b559;
const BRONZE: u32 = 0xb36734;
const STEEL: u32 = 0x394454;
const LEATHER: u32 = 0x512f30;
const ASH: u32 = 0xb56a37;
const TEAL: u32 = 0x188c8b;
const BAIL_HEIGHT_CM: f32 = 28.;
pub const BUCKET_GRIP: Vec3 = Vec3::new(0., BAIL_HEIGHT_CM * 0.01, 0.);

// The cutting edge, body and spine have distinct finishes even in ambient light.
struct Finish {
    edge: u32,
    body: u32,
    spine: u32,
}

fn finish(tier: u8) -> Finish {
    let (edge, body, spine) = match tier {
        1 => (0xffcf72, 0xd47e30, 0x864425),
        2 => (0xc4c5cd, 0x777895, 0x494b62),
        3 => (0xf4fcff, 0x99badb, 0x405778),
        _ => (0x76ffff, 0x00c9c5, 0x005879),
    };
    Finish { edge, body, spine }
}

// A ring is counter-clockwise when seen from the end of a sweep. Joining
// differently sized rings gives the head a real taper in both dimensions.
type Ring = [Vec3; 8];

fn ring(a: f32, b: f32, cut: f32) -> [Vec2; 8] {
    let (x, y) = (a * cut, b * cut);
    [
        vec2(a, -y),
        vec2(a, y),
        vec2(x, b),
        vec2(-x, b),
        vec2(-a, y),
        vec2(-a, -y),
        vec2(-x, -b),
        vec2(x, -b),
    ]
}

fn upright(y: f32, w: f32, d: f32) -> Ring {
    ring(w, d, 0.52).map(|p| vec3(p.x, y, -p.y))
}

fn across([x, y, h, d]: [f32; 4]) -> Ring {
    ring(h, d, 0.56).map(|p| vec3(x, y + p.x, p.y))
}

#[derive(Default)]
struct Model(MeshBuffer);

impl Model {
    fn face(&mut self, points: [Vec3; 4], rgb: u32, shade: f32) {
        let [a, b, c, _] = points;
        let normal = (b - a).cross(c - a).normalize();
        let color = Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8).to_linear();
        let tint = (color.to_vec3() * shade).extend(1.).to_array();
        self.0.push_quad(
            points.map(|p| (p * 0.01).to_array()),
            normal.to_array(),
            [[0.; 2]; 4],
            [tint; 4],
            false,
        );
    }

    fn join(&mut self, a: Ring, b: Ring, rgb: u32) {
        for i in 0..8 {
            let j = (i + 1) % 8;
            let shade = [0.75, 1.45, 1., 0.68, 0.54, 0.77, 1., 1.28][i];
            self.face([a[i], a[j], b[i], b[j]], rgb, shade);
        }
    }

    fn cap(&mut self, r: Ring, rgb: u32, start: bool) {
        // Span the thickness in strips so even a concave shovel section
        // closes cleanly without triangles crossing the hollow.
        for [a, b, c, d] in [[0, 1, 7, 2], [7, 2, 6, 3], [6, 3, 5, 4]] {
            let order = if start { [b, a, d, c] } else { [a, b, c, d] };
            self.face(order.map(|i| r[i]), rgb, 1.);
        }
    }

    fn solid(&mut self, a: Ring, b: Ring, rgb: u32) {
        self.join(a, b, rgb);
        self.cap(a, rgb, true);
        self.cap(b, rgb, false);
    }

    fn band(&mut self, from: f32, to: f32, r: f32, rgb: u32) {
        self.solid(upright(from, r, r), upright(to, r, r), rgb);
    }

    fn head(&mut self, start: [f32; 4], sections: &[([f32; 4], u32)]) {
        let mut prev = across(start);
        self.cap(prev, sections[0].1, true);
        for &(section, color) in sections {
            let next = across(section);
            self.join(prev, next, color);
            prev = next;
        }
        self.cap(prev, sections.last().unwrap().1, false);
    }

    // Raised socket and brass pin lock the cheeks of the head onto the shaft.
    fn socket(&mut self, y: f32, metal: &Finish) {
        let plate = |z| ring(2.85, 3.45, 0.68).map(|p| vec3(p.x, y + p.y, z));
        self.solid(plate(-3.35), plate(3.35), metal.spine);
        for (r, z, rgb) in [
            (1.95, 3.52, STEEL),
            (1.36, 3.82, BRASS),
            (0.65, 3.9, BRONZE),
        ] {
            let stud = |z| ring(r, r, 0.41).map(|p| vec3(p.x, y + p.y, z));
            self.solid(stud(-z), stud(z), rgb);
        }
    }

    fn handle(&mut self, neck: f32, metal: &Finish) {
        let base = upright(-10., 2.25, 2.25);
        let top = upright(neck, 1.92, 2.02);
        self.solid(base, top, ASH);
        self.band(-11., -9.4, 2.82, STEEL);
        self.band(-9.6, -8.6, 2.7, BRASS);
        self.band(-8.6, 9., 2.4, LEATHER);
        // Tilt each turn of the grip wrap so the seams run diagonally.
        for i in 0..7 {
            let y = -8. + i as f32 * 2.45;
            let wrap = |h| upright(h, 2.54, 2.54).map(|p| p + Vec3::Y * p.x * 0.23);
            self.solid(
                wrap(y),
                wrap(y + 2.05),
                if i % 2 == 0 { 0x85452e } else { 0x70382c },
            );
        }
        self.band(8.6, 9.8, 2.68, BRASS);
        if neck > 15. {
            // Tapered streaks follow the facets of the exposed wood.
            for i in [0, 2, 4, 6] {
                let surface = |y, t| {
                    let v = (y + 10.) / (neck + 10.);
                    base[i]
                        .lerp(top[i], v)
                        .lerp(base[i + 1].lerp(top[i + 1], v), t)
                        * vec3(1.008, 1., 1.008)
                };
                let end = neck - 5.;
                self.face(
                    [
                        surface(10., 0.15),
                        surface(10., 0.34),
                        surface(end - 2., 0.44),
                        surface(end - 2., 0.46),
                    ],
                    0x8a4727,
                    0.95,
                );
                self.face(
                    [
                        surface(13., 0.72),
                        surface(13., 0.74),
                        surface(end, 0.66),
                        surface(end, 0.81),
                    ],
                    0xf4a85d,
                    0.86,
                );
            }
            self.band(9.8, 10.55, 2.4, STEEL);
            self.band(neck - 5.4, neck - 4.5, 2.44, BRONZE);
            self.band(neck - 4.5, neck - 3.6, 2.44, BRASS);
            self.solid(
                upright(neck - 3.6, 2.35, 2.35),
                upright(neck, 2.82, 2.82),
                metal.spine,
            );
        }
    }
}

fn model(def: ItemDef) -> Option<MeshBuffer> {
    let mut m = Model::default();
    if item::is_tablet(def.id) {
        tablet(&mut m, def.id);
        return Some(m.0);
    }
    if def.bucket {
        bucket(&mut m, def);
        return Some(m.0);
    }
    let kind = def.tool?;
    let f = finish(def.tier);
    let neck = match kind {
        ToolKind::Sword => 11.,
        ToolKind::Shovel => 24.,
        _ => 31.,
    };
    m.handle(neck, &f);
    match kind {
        ToolKind::Pickaxe => {
            m.head(
                [-20., 25., 0.28, 0.28],
                &[
                    ([-15., 30., 1.8, 1.35], f.edge),
                    ([-9., 33.1, 2.65, 2.25], f.body),
                    ([-3., 34., 3., 2.92], f.body),
                    ([3., 34., 3., 2.92], f.spine),
                    ([10., 33., 2.65, 2.28], f.body),
                    ([15., 30.6, 1.95, 1.75], f.body),
                    ([18.6, 27., 0.48, 1.55], f.edge),
                ],
            );
        }
        ToolKind::Axe => {
            m.head(
                [-15., 31.2, 9.5, 0.28],
                &[
                    ([-13., 31.55, 9.25, 1.35], f.edge),
                    ([-8., 33.6, 6.65, 2.65], f.body),
                    ([-4., 34.5, 3.55, 2.76], f.body),
                    ([4.4, 34., 3., 2.92], f.spine),
                    ([6.2, 34., 3.2, 3.1], f.body),
                    ([6.8, 34., 2.7, 2.65], f.edge),
                ],
            );
        }
        ToolKind::Hoe => {
            m.head(
                [-16., 26., 0.36, 5.2],
                &[
                    ([-14., 29., 1.55, 4.8], f.edge),
                    ([-10., 33., 1.95, 3.2], f.body),
                    ([-7., 34., 2.16, 2.42], f.body),
                    ([3.6, 34., 2.55, 2.68], f.spine),
                    ([4.6, 34., 1.84, 2.1], f.body),
                ],
            );
        }
        ToolKind::Shovel => {
            // The trough narrows towards the edge, where both wings flatten.
            let scoop = |y, w, depth| {
                ring(w, 0.5, 0.17).map(|p| {
                    let rise = if p.x.abs() == w { depth } else { 0. };
                    vec3(p.x, y, rise - p.y)
                })
            };
            let heel = scoop(24., 6.65, 2.1);
            let shoulder = scoop(26., 8.25, 3.35);
            let blade = scoop(38., 7.72, 2.65);
            let bevel = scoop(42., 4.85, 1.5);
            let tip = scoop(45., 0.5, 0.05);
            m.cap(heel, f.spine, true);
            m.join(heel, shoulder, f.spine);
            m.join(shoulder, blade, f.body);
            m.join(blade, bevel, f.body);
            m.join(bevel, tip, f.edge);
            m.cap(tip, f.edge, false);
            for side in [-1., 1.] {
                // Fold a bright lip around the two raised edges.
                let lip = |r: Ring| {
                    let at = (r[0] + r[1]) * 0.5 * vec3(side, 1., 1.);
                    upright(0., 0.46, 0.36).map(|p| at + p)
                };
                m.solid(lip(heel), lip(shoulder), f.edge);
                m.join(lip(shoulder), lip(blade), f.edge);
                m.join(lip(blade), lip(bevel), f.edge);
                m.join(lip(bevel), lip(tip), f.edge);
                m.cap(lip(tip), f.edge, false);
            }
            m.solid(upright(23., 2.68, 2.66), upright(37., 0.42, 0.72), f.spine);
            m.band(23., 25., 2.83, f.body);
            let pin = |z| ring(0.78, 0.78, 0.42).map(|p| vec3(p.x, 27.6 + p.y, z));
            m.solid(pin(-2.25), pin(2.25), BRASS);
        }
        ToolKind::Sword => {
            m.head(
                [-10., 12.6, 0.94, 1.1],
                &[
                    ([-8., 12.4, 1.8, 1.94], BRASS),
                    ([-4., 11.2, 1.55, 2.08], STEEL),
                    ([4., 11.2, 1.55, 2.08], STEEL),
                    ([8., 12.4, 1.8, 1.94], STEEL),
                    ([10., 12.6, 0.94, 1.1], BRASS),
                ],
            );
            // A ridged blade with two narrow polished cutting edges.
            let blade = |y, w, d| ring(w, d, 0.17).map(|p| vec3(p.x, y, -p.y));
            let base = blade(12., 4.5, 1.45);
            let point = blade(43., 3.65, 1.04);
            let tip = blade(51., 0.12, 0.1);
            for (i, tone) in [
                f.edge, f.spine, f.body, f.body, f.edge, f.body, f.edge, f.spine,
            ]
            .into_iter()
            .enumerate()
            {
                let j = (i + 1) % 8;
                m.face([base[i], base[j], point[i], point[j]], tone, 1.);
            }
            m.join(point, tip, f.edge);
            m.cap(tip, f.edge, false);
            m.socket(11.4, &f);
            m.band(-12., -10.6, 2.38, f.body);
        }
    }
    if matches!(kind, ToolKind::Pickaxe | ToolKind::Axe | ToolKind::Hoe) {
        m.socket(34., &f);
        m.band(36.6, 37.88, 2.25, BRONZE);
        m.band(37.88, 38.5, 2., BRASS);
    }
    Some(m.0)
}

fn tablet(m: &mut Model, id: u16) {
    // The right-hand rubber grip sits at the origin. Face the glass toward +Z.
    let rim = |z, w, h| ring(w, h, 0.88).map(|p| vec3(p.x - 10., p.y + 8., z));
    m.solid(rim(-2., 16., 10.), rim(1., 16., 10.), 0x243348);
    m.solid(rim(1., 16., 10.), rim(1.6, 15.5, 9.5), 0x95b1bb);
    m.solid(rim(1.6, 15.5, 9.5), rim(1.8, 15., 9.), 0x111d2d);
    m.solid(upright(-2., 2.5, 2.6), upright(7., 2.5, 2.6), STEEL);
    let mut pixel = |x: f32, y: f32, w: f32, h: f32, z: f32, color| {
        let p = vec3(x, y, z);
        let dx = Vec3::X * w;
        let dy = Vec3::Y * h;
        m.face([p, p + dx, p + dy, p + dx + dy], color, 1.);
    };
    pixel(2., 11., 1.5, 3., 2., BRASS);
    pixel(2., 9., 1.5, 1., 2., TEAL);
    if id == item::WEATHER_FORECASTER {
        // Standby graphic on the dropped model. The held screen shows live weather.
        pixel(-23., 1., 24., 14., 1.9, 0x123d6a);
        pixel(-18., 8., 5., 5., 2., 0xffb734);
        pixel(-13., 6., 6., 5., 2., 0xb2dbff);
        pixel(-16., 5., 12., 3., 2.1, 0xe5f8ff);
        for x in [-15., -11., -7.] {
            pixel(x, 2., 1.5, 2., 2., 0x59d9ff);
        }
        return;
    }
    pixel(-23., 1., 24., 14., 1.9, 0x436484);
    pixel(-23., 1., 24., 5., 2., 0x21364e);
    for (i, h) in [11., 10., 10., 11., 12., 12., 11., 10., 9., 10., 10., 11.]
        .into_iter()
        .enumerate()
    {
        let x = -23. + i as f32 * 2.;
        pixel(x, h, 2., 15. - h, 2., 0x82dbee);
        pixel(x, h - 1., 2., 1., 2., 0x95db80);
    }
    for (x, y, w, h) in [
        (-21., 6., 6., 2.),
        (-16., 4., 2., 3.),
        (-14., 3., 6., 2.),
        (-8., 5., 2., 2.),
        (-6., 6., 4., 2.),
    ] {
        pixel(x, y, w, h, 2.1, 0x65f5de);
    }
    pixel(-14., 2., 6., 1., 2.1, 0xff812a);
}

fn bucket(m: &mut Model, def: ItemDef) {
    let wood = matches!(def.id, item::WOOD_BUCKET | item::WOOD_BUCKET_WATER);
    let f = finish(if wood { 1 } else { 3 });
    let bottom = upright(0., 8.2, 8.2);
    let rim = upright(18., 10.7, 10.7);
    let lip = upright(18., 9.6, 9.6);
    let inside = upright(1., 7.4, 7.4);
    m.cap(bottom, f.spine, true);
    m.join(bottom, rim, f.body);
    m.join(rim, lip, f.edge);
    m.join(lip, inside, f.spine);
    m.cap(inside, STEEL, false);
    for (y, r) in [(1., 8.83), (14.6, 10.78)] {
        m.join(upright(y, r, r), upright(y + 1.8, r, r), STEEL);
        m.join(
            upright(y + 1.8, r, r),
            upright(y + 2.2, r - 0.31, r - 0.31),
            BRASS,
        );
    }
    let grip = BAIL_HEIGHT_CM;
    for side in [-1., 1.] {
        let pin = |x| across([10.95 * side + x, 15.4, 1.35, 1.35]);
        m.solid(pin(-1.), pin(1.), BRASS);
        let bail = |x: f32, y| upright(y, 0.72, 0.72).map(|p| p + Vec3::X * (x * side));
        m.solid(bail(11., 15.), bail(9.5, grip - 2.), STEEL);
        m.solid(bail(9.5, grip - 2.), bail(6., grip), STEEL);
    }
    m.solid(
        across([-6.5, grip, 1.6, 1.6]),
        across([6.5, grip, 1.6, 1.6]),
        ASH,
    );
    if let Some(liquid) = def.bucket_liquid {
        let (base, glint) = if liquid == block::LAVA {
            (0xff6317, 0xffc635)
        } else {
            (0x0079e4, 0x68e2ff)
        };
        m.cap(upright(16.8, 9.55, 9.55), base, false);
        for (x, z) in [(-4., 2.), (1., 5.), (3., -4.)] {
            let patch = upright(16.89, 2.2, 0.55).map(|p| p + vec3(x, 0., z));
            m.cap(patch, glint, false);
        }
    }
}

/// A padded right glove. The fingers leave a shaft-sized opening through
/// the fist. The sleeve continues along +Z towards the camera.
pub fn glove(look: voxorb_core::appearance::Look) -> Mesh {
    let sleeve = if look.top == voxorb_core::appearance::Top::Sailor {
        look.skin
    } else {
        look.fabric
    };
    let pad_color = |brightness: u32| {
        let base = if look.gloves { look.leather } else { look.skin };
        [0, 8, 16]
            .into_iter()
            .map(|shift: u32| ((((base >> shift) & 255) * brightness / 100).min(255)) << shift)
            .sum()
    };
    let mut m = Model::default();
    let cuff = |z, r| {
        ring(r, r, 0.72).map(|p| vec3(p.x + 1.6 + 0.38 * (z - 6.), p.y - 1. - 0.65 * (z - 6.), z))
    };
    m.solid(cuff(7., 5.25), cuff(68., 7.46), sleeve);
    for (z, end, r, color) in [
        (5.4, 8.6, 5.65, look.pants),
        (8.6, 9.4, 5.68, look.trim),
        (9.4, 10.6, 5.53, look.pants),
        (10.6, 12., 5.66, look.trim),
        (15.5, 16., 5.82, look.pants),
        (16., 16.7, 5.85, look.trim),
    ] {
        m.solid(cuff(z, r), cuff(end, r), color);
    }
    let pad = |x, y, z, w, h| ring(w, h, 0.7).map(|p| vec3(p.x + x, p.y + y, z));
    m.solid(
        pad(3.6, 0., -4.6, 1.94, 5.4),
        pad(2., -0.35, 6.6, 4.88, 5.13),
        pad_color(66),
    );
    for i in 0..4 {
        let y = 3.9 - i as f32 * 2.6;
        let r = 1.31 - i as f32 * 0.05;
        let curl = [0.2, -0.1, 0., 0.5][i];
        // Knuckle pads stay visible when the wrist rolls over the bucket.
        m.solid(
            pad(4.9 - curl, y, -4.38, 1.25, r * 0.84),
            pad(5.76 - curl, y - 0.22, 1.32, 1.29, r * 0.78),
            pad_color(108),
        );
        m.solid(
            pad(-0.5, y, -5.4, 4.78, r),
            pad(-0.4, y, -1.9, 5., r),
            pad_color(100),
        );
        m.solid(
            pad(-4. + curl, y, -3.65, 1.7, r),
            pad(-3.65 + curl, y, 1.45, 1.6, r),
            pad_color(115),
        );
        m.solid(
            pad(-3.8 + curl, y, 1.25, 1.54, r * 0.95),
            pad(-2.02 + curl, y, 3.65, 1.33, r * 0.86),
            pad_color(86),
        );
    }
    // The thumb lies across the curled index finger on the camera side.
    m.solid(
        pad(-4.24, 2.24, 2.42, 1.88, 1.48),
        pad(-3.55, 3.24, 5.34, 2.16, 1.72),
        pad_color(124),
    );
    m.solid(
        pad(-2.75, 3.29, 3.48, 2., 1.72),
        pad(0.68, 1.9, 7.16, 2.9, 2.44),
        pad_color(112),
    );
    to_bevy_mesh(m.0).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_tool_has_depth_and_outward_facing_triangles() {
        for id in voxorb_core::catalog::search(2, "") {
            let mesh = model(item_def(id).unwrap()).unwrap();
            let positions: Vec<_> = mesh
                .positions
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect();
            let min = positions.iter().copied().reduce(Vec3::min).unwrap();
            let max = positions.iter().copied().reduce(Vec3::max).unwrap();
            assert!((max - min).min_element() > 0.045, "flat tool {id}");
            for tri in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| positions[i as usize]);
                let n = Vec3::from_array(mesh.normals[tri[0] as usize]);
                assert!(
                    n.is_normalized() && (b - a).cross(c - a).dot(n) > 0.,
                    "invalid face for {id}"
                );
            }
        }
    }
}
