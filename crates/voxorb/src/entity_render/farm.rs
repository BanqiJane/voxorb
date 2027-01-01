//! Farm animals face +Z. Each species shares meshes across the herd and boat passengers.
use super::{sculpt::Sculpt, MobRig};
use bevy::prelude::*;
use std::collections::HashMap;
use voxorb_core::mobs::{Mob, MobKind};

const INK: u32 = 0x241a24;
const CREAM: u32 = 0xfff5da;
const SIDES: [f32; 2] = [-1., 1.];

#[derive(Default)]
struct Parts {
    body: Sculpt,
    head: Sculpt,
    leg: Sculpt,
    tail: Sculpt,
    wing: Sculpt,
    neck: [f32; 3],
    hip: [f32; 3],
    rump: [f32; 3],
}

pub(super) struct Model {
    body: Handle<Mesh>,
    shorn_body: Option<Handle<Mesh>>,
    head: Handle<Mesh>,
    leg: Handle<Mesh>,
    tail: Handle<Mesh>,
    wing: Option<Handle<Mesh>>,
    neck: Vec3,
    hip: Vec3,
    rump: Vec3,
}

pub(super) fn models(meshes: &mut Assets<Mesh>) -> HashMap<(MobKind, bool), Model> {
    [
        (MobKind::Cow, false, cow(false)),
        (MobKind::Cow, true, cow(true)),
        (MobKind::Sheep, false, sheep()),
        (MobKind::Pig, false, pig()),
        (MobKind::Chicken, false, chicken(false)),
        (MobKind::Chicken, true, chicken(true)),
    ]
    .into_iter()
    .map(|(kind, juvenile, p)| {
        (
            (kind, juvenile),
            Model {
                body: meshes.add(p.body.build()),
                shorn_body: (kind == MobKind::Sheep).then(|| {
                    let mut body = Sculpt::default();
                    body.bevel([0., 67., -4.], [57., 54., 91.], 8., 0xdcb097);
                    body.bevel([0., 74., 27.], [54., 49., 37.], 7., 0xe3bda3);
                    body.bevel([0., 71., -38.], [56., 47., 25.], 7., 0xd5a38c);
                    meshes.add(body.build())
                }),
                head: meshes.add(p.head.build()),
                leg: meshes.add(p.leg.build()),
                tail: meshes.add(p.tail.build()),
                wing: (kind == MobKind::Chicken).then(|| meshes.add(p.wing.build())),
                neck: Vec3::from_array(p.neck) * 0.01,
                hip: Vec3::from_array(p.hip) * 0.01,
                rump: Vec3::from_array(p.rump) * 0.01,
            },
        )
    })
    .collect()
}

impl Model {
    pub fn spawn(
        &self,
        commands: &mut Commands,
        root: Entity,
        mat: &Handle<StandardMaterial>,
        shorn: bool,
        juvenile: bool,
    ) -> MobRig {
        let mut parts = Vec::new();
        let mut part = |mesh: &Handle<Mesh>, pos| {
            let entity = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(pos),
                ))
                .id();
            commands.entity(root).add_child(entity);
            parts.push((entity, mat.clone()));
            entity
        };
        let body = if shorn {
            self.shorn_body.as_ref().unwrap_or(&self.body)
        } else {
            &self.body
        };
        part(body, Vec3::ZERO);
        let head = part(&self.head, self.neck);
        let tail = part(&self.tail, self.rump);
        let mut legs = Vec::new();
        let mut wings = Vec::new();
        for side in SIDES {
            if let Some(wing) = &self.wing {
                wings.push((part(wing, Vec3::new(side * 0.173, 0.45, -0.03)), side));
                legs.push(part(&self.leg, self.hip * Vec3::new(side, 1., 1.)));
            } else {
                for end in SIDES {
                    legs.push(part(&self.leg, self.hip * Vec3::new(side, 1., end)));
                }
            }
        }
        if juvenile {
            commands
                .entity(head)
                .insert(Transform::from_translation(self.neck).with_scale(Vec3::splat(1.16)));
        }
        MobRig {
            root,
            legs,
            wings,
            parts,
            flashing: false,
            flap_phase: 0.,
            farm: Some(Joints {
                head,
                tail,
                neck: self.neck,
                dip: 0.,
            }),
        }
    }
}

pub(super) struct Joints {
    head: Entity,
    tail: Entity,
    neck: Vec3,
    dip: f32,
}

impl Joints {
    pub fn animate(&mut self, m: &Mob, time: f64, dt: f32, tf: &mut Query<&mut Transform>) {
        let Ok([mut head, mut tail]) = tf.get_many_mut([self.head, self.tail]) else {
            return;
        };
        let t = (time % 10000.) as f32 + (m.id % 97) as f32 * 2.31;
        let (rate, drop, tilt, wag) = match m.kind {
            MobKind::Cow => (0.82, 0.30, 1.05, 0.44),
            MobKind::Sheep => (1.02, 0.26, 1.16, 0.28),
            MobKind::Pig => (1.52, 0.10, 0.79, 0.65),
            _ => (4.8, 0.15, 1.21, 0.24),
        };
        let stride = (m.vx.hypot(m.vz) * 0.65).min(1.);
        let graze = if m.on_ground && m.flee_timer <= 0. && !m.breeding.paired() && !m.is_newborn()
        {
            let idle = ((t * rate).sin() * 2.4 - 0.85).clamp(0., 1.) * (1. - stride);
            idle.max(m.bite_pose())
        } else {
            0.
        };
        self.dip += (graze - self.dip) * (1. - (-dt * (7. + rate)).exp());
        let nod = 0.075 * (2. * m.walk_phase).cos() * stride;
        head.translation = self.neck - Vec3::Y * (self.dip * drop + nod * 0.16);
        head.rotation = Quat::from_rotation_y(0.19 * (t * 1.18).sin() * (1. - stride))
            * Quat::from_rotation_x(self.dip * tilt + 0.04 * (t * 3.1).sin() + nod);
        tail.rotation = Quat::from_rotation_z(wag * (t * 3.3).sin())
            * Quat::from_rotation_y(0.24 * (t * 4.8).cos());
    }
}

fn eyes(head: &mut Sculpt, x: f32, y: f32, z: f32, scale: f32) {
    for s in SIDES {
        head.block([s * x, y, z], [6. * scale, 7. * scale, 1.4], INK);
        head.block(
            [s * x - 1.2 * scale, y + 1.6 * scale, z + 0.8],
            [2.1 * scale, 2.1 * scale, 0.6],
            0xfffdf3,
        );
    }
}

fn cow(calf: bool) -> Parts {
    let mut p = Parts {
        neck: [0., 91., 43.],
        hip: [23., 53., 36.],
        rump: [0., 94., -59.],
        ..default()
    };
    let dark = 0x433032;
    let hide = 0x563e37;
    let b = &mut p.body;
    b.bevel([0., 75., -5.], [73., 68., 114.], 9., CREAM);
    // Asymmetric saddle and flank markings wrap up over the spine.
    b.bevel([0., 78., -43.], [74.4, 64., 35.], 8., dark);
    b.bevel([0., 82., 37.], [74., 55., 29.], 8., hide);
    for s in SIDES {
        b.block([36.8 * s, 78. + s * 7., -22.], [1.5, 29., 23.], dark);
        b.block([36.8 * s, 84. - s * 7., 17.], [1.7, 18., 21.], hide);
        b.block([36.8 * s, 60., -28.], [1.6, 12., 19.], dark);
        b.block([36.8 * s, 62., -5.], [1.4, 11., 10.], dark);
    }
    b.block([-10., 109., -23.], [30., 1.6, 26.], dark);
    if !calf {
        b.bevel([0., 42., -25.], [32., 14., 33.], 5., 0xe99f92);
    }
    let h = &mut p.head;
    h.bevel([0., 1., 7.], [44., 42., 37.], 5., hide);
    h.bevel([0., 7., 26.], [49., 45., 44.], 5., dark);
    h.block([0., 18., 48.], [16., 18., 1.5], CREAM);
    h.block([1., 5., 48.], [10., 14., 1.6], CREAM);
    h.bevel([0., 28., 39.], [19., 8., 18.], 2., CREAM);
    h.bevel([0., -6., 49.], [42., 21., 20.], 4., 0xf4b2a0);
    h.block([0., -11., 59.], [12., 1.7, 1.], 0x995555);
    for s in SIDES {
        h.bevel([s * 11., -4., 59.], [6., 4., 2.], 0.7, 0x653836);
        h.piece(
            [s * 30., 16., 24.],
            [19., 11., 9.],
            2.,
            Quat::from_rotation_z(-s * 0.30),
            hide,
        );
        h.piece(
            [s * 31., 16., 28.5],
            [12., 6., 1.],
            0.,
            Quat::from_rotation_z(-s * 0.30),
            0xe19785,
        );
        if calf {
            continue;
        }
        h.piece(
            [s * 22., 29., 21.],
            [14., 8., 9.],
            1.6,
            Quat::from_rotation_z(s * 0.42),
            0xe7c58b,
        );
        h.piece(
            [s * 28., 35., 21.],
            [6., 11., 7.],
            1.3,
            Quat::from_rotation_z(-s * 0.24),
            CREAM,
        );
    }
    eyes(h, 14.5, 11., 48.4, 1.);
    p.leg.bevel([0., -13., 0.], [21., 34., 23.], 3., hide);
    p.leg.bevel([0., -35., 0.], [16., 23., 17.], 2., CREAM);
    p.leg.bevel([0., -48., 1.], [18., 10., 21.], 2., INK);
    p.tail.piece(
        [0., -19., -5.],
        [5., 42., 5.],
        1.,
        Quat::from_rotation_x(0.18),
        CREAM,
    );
    p.tail.bevel([0., -44., -9.], [10., 17., 10.], 2., dark);
    p
}

fn sheep() -> Parts {
    let mut p = Parts {
        neck: [0., 78., 35.],
        hip: [20., 45., 29.],
        rump: [0., 81., -49.],
        ..default()
    };
    let wool = 0xfff8e6;
    let shade = 0xe5d7bf;
    let face = 0x624744;
    let b = &mut p.body;
    b.bevel([0., 70., -4.], [68., 68., 94.], 9., shade);
    // Staggered locks catch the light along the sides, back and haunches.
    for i in -1..=1 {
        let z = i as f32 * 29. - 4.;
        for s in SIDES {
            b.bevel(
                [s * 26., 57., z],
                [24., 35., 33.],
                6.,
                if i == 0 { 0xf6ecd6 } else { CREAM },
            );
            let middle = i == 0;
            b.bevel(
                [
                    s * if middle { 26. } else { 23. },
                    if middle { 87. } else { 83. },
                    z + 1.,
                ],
                [30., 37., 35.],
                8.,
                if middle { wool } else { 0xffefd2 },
            );
        }
        b.bevel(
            [0., 94., z],
            [39., if i == 0 { 38. } else { 29. }, 35.],
            8.,
            wool,
        );
    }
    p.tail.bevel([0., -5., -5.], [20., 24., 17.], 5., wool);
    let h = &mut p.head;
    h.bevel([0., 3., 9.], [49., 49., 35.], 8., CREAM);
    h.bevel([0., 3., 26.], [41., 42., 36.], 5., face);
    h.bevel([0., -7., 42.], [26., 16., 13.], 3., 0x916857);
    h.bevel([0., -4., 49.], [8., 5., 2.], 0.8, 0x37232a);
    h.block([0., -8., 49.], [2., 5., 1.], INK);
    for s in SIDES {
        h.piece(
            [s * 28., 7., 29.],
            [21., 10., 8.],
            2.,
            Quat::from_rotation_z(-s * 0.41),
            face,
        );
        h.piece(
            [s * 29., 7., 33.],
            [14., 5., 1.],
            0.,
            Quat::from_rotation_z(-s * 0.41),
            0xe59c89,
        );
        h.bevel([s * 15., 23., 33.], [19., 16., 27.], 4., wool);
        h.bevel([s * 21., 14., 15.], [15., 21., 24.], 4., wool);
    }
    h.bevel([0., 25., 32.], [23., 21., 32.], 5., wool);
    h.bevel([2., 17., 44.], [14., 11., 11.], 3., CREAM);
    eyes(h, 12., 6., 44.4, 0.92);
    p.leg.bevel([0., -6., 0.], [19., 24., 20.], 4., shade);
    p.leg.bevel([0., -26., 0.], [13., 25., 14.], 1.5, face);
    p.leg.bevel([0., -40., 1.], [15., 10., 17.], 1.5, INK);
    p
}

fn pig() -> Parts {
    let mut p = Parts {
        neck: [0., 55., 32.],
        hip: [19., 34., 28.],
        rump: [0., 62., -48.],
        ..default()
    };
    let pink = 0xf69a99;
    let rose = 0xd96670;
    p.body.bevel([0., 53., -4.], [67., 55., 93.], 9., pink);
    let h = &mut p.head;
    h.bevel([0., 2., 22.], [52., 44., 43.], 6., 0xffaaa4);
    h.bevel([0., -4., 46.], [27., 15., 13.], 2., rose);
    for s in SIDES {
        h.block([s * 6., -4., 52.5], [4., 6., 1.], 0x803d4b);
        h.piece(
            [s * 18., 24., 24.],
            [14., 16., 7.],
            2.,
            Quat::from_rotation_z(-s * 0.28),
            pink,
        );
        h.piece(
            [s * 18., 24., 27.5],
            [8., 10., 1.],
            0.,
            Quat::from_rotation_z(-s * 0.28),
            rose,
        );
        h.block([s * 17., -2., 43.5], [6., 3., 1.], 0xef7a7d);
    }
    eyes(h, 15., 6., 43.8, 0.88);
    p.leg.bevel([0., -12., 0.], [18., 29., 19.], 2., pink);
    p.leg.bevel([0., -30., 1.], [17., 8., 19.], 1.5, 0x693941);
    for (pos, size) in [
        ([0., 0., -5.], [4., 4., 11.]),
        ([0., 4., -10.], [4., 12., 4.]),
        ([4., 9., -10.], [11., 4., 4.]),
        ([9., 6., -10.], [4., 8., 4.]),
    ] {
        p.tail.block(pos, size, rose);
    }
    p
}

fn chicken(chick: bool) -> Parts {
    let mut p = Parts {
        neck: [0., 41., 13.],
        hip: [8., 21., -2.],
        rump: [0., 40., -19.],
        ..default()
    };
    let plumage = if chick { 0xffd460 } else { 0xfff3d0 };
    let down = if chick { 0xffe58a } else { 0xfffcf0 };
    let gold = 0xf5a129;
    let comb = 0xe13d35;
    p.body.bevel([0., 34., -2.], [35., 32., 43.], 5., plumage);
    p.wing.bevel([0., -9., 0.], [9., 19., 31.], 3., down);
    p.wing.block([0., -14., -8.], [9.4, 4., 10.], 0xebc898);
    if chick {
        p.tail.bevel([0., 3., -4.], [14., 11., 10.], 3., down);
    } else {
        p.tail.piece(
            [0., 6., -6.],
            [15., 21., 9.],
            2.,
            Quat::from_rotation_x(-0.65),
            0xb57e4f,
        );
        p.tail.piece(
            [0., 2., -8.],
            [18., 15., 8.],
            2.,
            Quat::from_rotation_x(-1.),
            0xddaa71,
        );
    }
    let h = &mut p.head;
    h.bevel([0., 10., 9.], [25., 27., 23.], 3., down);
    h.bevel([0., 7., 24.], [13., 6., 10.], 1., gold);
    h.bevel([0., 2.5, 23.], [10., 3., 8.], 0.6, 0xd5741a);
    if !chick {
        h.bevel([0., -2., 19.], [7., 10., 5.], 1., comb);
        for (z, height) in [(3., 7.), (9., 10.), (15., 8.)] {
            h.bevel([0., 22. + height * 0.5, z], [6., height, 6.], 1., comb);
        }
    }
    eyes(h, 7.5, 13., 20.6, 0.65);
    p.leg.block([0., -10., 0.], [4., 20., 5.], gold);
    p.leg.bevel([0., -19.5, 2.], [9., 3., 11.], 0.7, gold);
    p
}
