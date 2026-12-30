//! Voxel swimmers face +Z. Each species shares its painted meshes, with one
//! transform per moving fluke, flipper or group of tentacles.
use super::{sculpt::Sculpt, MobRig, SIDES};
use bevy::prelude::*;
use std::collections::HashMap;
use voxorb_core::mobs::{mob_spec, FishSpecies, Mob, MobKind};

const INK: u32 = 0x152133;
const PEARL: u32 = 0xfff3d4;

#[derive(Clone, Copy)]
enum Joint {
    Body,
    Tail,
    HindLeg(f32),
    Fluke,
    Flipper(f32),
    Tentacles(f32),
}

#[derive(Default)]
pub(super) struct Model(Vec<(Handle<Mesh>, Vec3, Joint)>);

impl Model {
    pub fn spawn(
        &self,
        commands: &mut Commands,
        root: Entity,
        mat: &Handle<StandardMaterial>,
    ) -> MobRig {
        let parts = self
            .0
            .iter()
            .map(|(mesh, origin, _)| {
                let e = commands
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(mat.clone()),
                        Transform::from_translation(*origin),
                    ))
                    .id();
                commands.entity(root).add_child(e);
                (e, mat.clone())
            })
            .collect();
        MobRig {
            root,
            parts,
            farm: None,
            legs: vec![],
            wings: vec![],
            flashing: false,
            flap_phase: 0.,
        }
    }

    pub fn animate(&self, m: &Mob, rig: &MobRig, tf: &mut Query<&mut Transform>) {
        let phase = m.walk_phase;
        let wave = phase.sin();
        let fish = matches!(m.kind, MobKind::Fish(_) | MobKind::Tadpole);
        if let Ok(mut root) = tf.get_mut(rig.root) {
            let pitch = if m.on_ground {
                0.
            } else if m.kind == MobKind::Frog {
                (-m.vy * 0.055).clamp(-0.36, 0.36)
            } else {
                -m.vy * 0.18
            };
            root.rotation *= Quat::from_rotation_x(pitch)
                * Quat::from_rotation_y(if fish { wave * 0.095 } else { 0. })
                * Quat::from_rotation_z(if m.on_ground { 0. } else { wave * 0.045 });
        }
        for ((e, _), (_, _, joint)) in rig.parts.iter().zip(&self.0) {
            let Ok(mut part) = tf.get_mut(*e) else {
                continue;
            };
            part.rotation = match *joint {
                Joint::Body => continue,
                Joint::Tail => Quat::from_rotation_y(0.55 * (phase - 0.9).sin()),
                Joint::HindLeg(s) => {
                    let kick = if m.on_ground {
                        0.
                    } else {
                        (m.vy * 0.16).clamp(0., 1.) + 0.16 * (1. + wave)
                    };
                    Quat::from_rotation_x(kick * 0.94) * Quat::from_rotation_y(s * kick * 0.22)
                }
                Joint::Fluke => Quat::from_rotation_x(0.29 * wave),
                Joint::Flipper(s) => {
                    Quat::from_rotation_y(s * 0.29 * wave)
                        * Quat::from_rotation_z(s * (0.52 * phase.cos() - 0.14))
                }
                Joint::Tentacles(s) => {
                    Quat::from_rotation_y(s * (0.16 + 0.14 * wave))
                        * Quat::from_rotation_x(-0.22 + 0.24 * (phase + s).sin())
                }
            };
        }
    }
}

pub(super) fn models(meshes: &mut Assets<Mesh>) -> HashMap<MobKind, Model> {
    use MobKind::*;
    FishSpecies::ALL
        .into_iter()
        .map(Fish)
        .chain([SeaTurtle, Squid, Dolphin, Whale, Tadpole, Frog])
        .map(|kind| {
            let spec = mob_spec(kind);
            let mut model = Model::default();
            // Fish are drawn on a 1 m grid. Scale their fins and pivots with the body.
            let scale = match kind {
                Fish(_) => Vec3::new(spec.width, spec.height * 2., spec.width),
                Whale => Vec3::new(2.75, 2.45, 2.75),
                _ => Vec3::ONE,
            };
            let mut add = |art: Sculpt, origin: [f32; 3], joint| {
                model.0.push((
                    meshes.add(art.build().scaled_by(scale)),
                    Vec3::from_array(origin) * scale * 0.01,
                    joint,
                ));
            };
            let body = match kind {
                Fish(f) => fish(f, &mut add),
                Frog => frog(&mut add),
                Tadpole => tadpole(&mut add),
                Squid => squid(&mut add),
                SeaTurtle => turtle(&mut add),
                Dolphin | Whale => cetacean(kind == Whale, &mut add),
                _ => unreachable!(),
            };
            add(body, [0.; 3], Joint::Body);
            (kind, model)
        })
        .collect()
}

type Add<'a> = dyn FnMut(Sculpt, [f32; 3], Joint) + 'a;

fn eye(body: &mut Sculpt, [x, y, z]: [f32; 3], size: f32) {
    for s in SIDES {
        body.bevel([s * x, y, z], [3., size, size], 1., PEARL);
        body.block(
            [s * (x + 1.6), y, z + 0.4],
            [1., size * 0.74, size * 0.75],
            INK,
        );
        body.block(
            [s * (x + 2.2), y + size * 0.18, z + size * 0.21],
            [0.5, size * 0.23, size * 0.23],
            0xffffff,
        );
    }
}

fn fish(f: FishSpecies, add: &mut Add) -> Sculpt {
    use FishSpecies::*;
    let [r, g, b] = mob_spec(MobKind::Fish(f)).color;
    let main = u32::from_be_bytes([0, r, g, b]);
    let (fin, stripe, bands) = match f {
        Clownfish => (0xff8431, PEARL, 3),
        Tang => (0xffda38, 0x132359, 1),
        Discus => (0xff9136, 0xf67339, 5),
        Arowana => (0xe46523, 0xffdc72, 5),
        Perch => (0xf2783d, 0x385b3c, 4),
        Carp => (0x9e5324, 0xfbdd98, 2),
        Grayling => (0x7c4e9c, 0x334064, 4),
        Char => (0xe8593b, 0xf6c57f, 5),
        Mackerel => (0x2f6a86, 0x203d65, 6),
        SeaBass => (0x5c8576, 0x40595a, 3),
        Cod => (0x78654e, 0x614f40, 5),
        Herring => (0x597da9, 0xc3e5fb, 1),
    };
    let mut body = Sculpt::default();
    body.bevel([0., 24., 10.], [26., 32., 60.], 6., main);
    body.bevel([0., 24., 38.], [22., 25., 20.], 5., main);
    body.bevel([0., 23., -19.], [16., 19., 20.], 4., main);
    body.bevel(
        [0., 10., 12.],
        [19., 8., 48.],
        3.,
        if f == Char { fin } else { 0xf7dfb6 },
    );
    body.block([0., 20., 48.], [11., 3., 3.], fin);
    let dorsal = if f == Grayling { 15. } else { 9. };
    body.piece(
        [0., 39., 5.],
        [4., dorsal, 24.],
        1.,
        Quat::from_rotation_x(-0.32),
        fin,
    );
    for s in SIDES {
        for i in 0..bands {
            let z = 20. - i as f32 * 32. / (bands as f32 - 1.).max(1.);
            let (h, w) = match f {
                Clownfish => (29., 7.),
                Tang | Herring => (6., 44.),
                Char | Cod => (4., 4.),
                _ => (15., 3.),
            };
            let center = if bands == 1 { 6. } else { z };
            if f == Clownfish {
                body.block([13. * s, 24., center], [1.3, h + 1., w + 4.], INK);
            }
            body.block(
                [13.6 * s, if f == Clownfish { 24. } else { 29. }, center],
                [1.1, h, w],
                stripe,
            );
        }
        body.piece(
            [15. * s, 19., 9.],
            [6., 4., 18.],
            1.,
            Quat::from_rotation_y(-s * 0.45),
            fin,
        );
    }
    eye(&mut body, [11., 27., 35.], 8.);
    let mut tail = Sculpt::default();
    tail.bevel([0., 0., -6.], [9., 12., 15.], 2., main);
    for s in SIDES {
        tail.piece(
            [0., 7. * s, -15.],
            [5., 13., 17.],
            1.,
            Quat::from_rotation_x(0.58 * s),
            fin,
        );
        tail.block([0., 13. * s, -21.], [4., 6., 4.], stripe);
    }
    add(tail, [0., 23., -26.], Joint::Tail);
    body
}

fn tadpole(add: &mut Add) -> Sculpt {
    let mut body = Sculpt::default();
    body.bevel([0., 7., 7.], [15., 13., 18.], 4., 0x373039);
    body.bevel([0., 10., 7.], [13., 8., 14.], 3., 0x57493b);
    body.bevel([0., 3., 8.], [11., 4., 12.], 1.5, 0x958162);
    eye(&mut body, [6., 9., 11.], 4.5);
    let mut tail = Sculpt::default();
    tail.bevel([0., 0., -7.], [3., 9., 15.], 1., 0x98794c);
    tail.bevel([0., 0., -6.], [4., 5., 14.], 1., 0x453939);
    tail.bevel([0., 1., -15.], [2., 5., 7.], 0.8, 0x75573b);
    add(tail, [0., 7., 0.], Joint::Tail);
    body
}

fn frog(add: &mut Add) -> Sculpt {
    let mut body = Sculpt::default();
    let green = 0x77bc42;
    let moss = 0x468336;
    body.bevel([0., 14., -5.], [34., 24., 33.], 7., moss);
    body.bevel([0., 18., -4.], [31., 20., 30.], 6., green);
    body.bevel([0., 12., 10.], [34., 17., 26.], 5., 0xf2e7a1);
    body.bevel([0., 22., 12.], [39., 17., 26.], 5., green);
    body.block([0., 17., 25.], [26., 1.6, 1.], 0x344228);
    for s in SIDES {
        // Raised eyes, gold irises and a pair of nostrils above the smile.
        body.bevel([s * 12., 30., 13.], [14., 16., 15.], 4., moss);
        body.bevel([s * 12., 31., 16.], [12., 12., 12.], 3., 0xffcf50);
        body.bevel([s * 12., 31., 21.], [10., 7., 4.], 1.7, INK);
        body.block([s * 10., 33., 23.], [2.6, 2.5, 1.], 0xfffcdb);
        body.block([s * 6., 24., 25.], [2.5, 2., 1.2], moss);
        body.block([s * 15., 18., 24.], [4., 1.6, 1.5], 0x344228);
        body.block([s * 7., 28., -5.], [5., 1.6, 7.], moss);
        body.block([s * 4., 28., -12.], [4., 1.6, 3.], moss);
        body.bevel([s * 15., 9., 8.], [8., 15., 9.], 2., 0x90ca43);
        body.bevel([s * 16., 2., 12.], [11., 4., 12.], 1., 0xb2d857);
        for i in -1..=1 {
            body.block([s * 16. + i as f32 * 4., 1.5, 19.], [2., 3., 6.], 0xf5c74e);
        }
        let mut leg = Sculpt::default();
        leg.bevel([s * 3., -2., 2.], [15., 16., 22.], 4., moss);
        leg.bevel([s * 6., -8., -4.], [9., 9., 23.], 3., green);
        leg.bevel([s * 6., -11., -7.], [11., 4., 20.], 1., 0xb2d857);
        add(leg, [s * 15., 13., -9.], Joint::HindLeg(s));
    }
    body
}

fn turtle(add: &mut Add) -> Sculpt {
    let mut body = Sculpt::default();
    body.bevel([0., 17., -5.], [72., 25., 83.], 9., 0xd8bf6d);
    body.bevel([0., 25., -5.], [76., 24., 84.], 9., 0x284639);
    body.bevel([0., 34., -6.], [58., 17., 65.], 7., 0x32513e);
    for z in [-1., 0., 1.] {
        body.bevel([0., 42., z * 19. - 5.], [21., 7., 17.], 3., 0x8a973e);
        for s in SIDES {
            body.bevel([s * 22., 39., z * 19. - 5.], [19., 7., 16.], 3., 0x60873a);
        }
    }
    body.bevel([0., 22., 40.], [27., 24., 32.], 5., 0x72b354);
    body.bevel([0., 16., 51.], [22., 9., 13.], 3., 0xf2d886);
    eye(&mut body, [13., 26., 46.], 8.);
    for s in SIDES {
        body.piece(
            [s * 30., 12., -39.],
            [21., 8., 27.],
            3.,
            Quat::from_rotation_y(-s * 0.43),
            0x528247,
        );
        let mut flipper = Sculpt::default();
        flipper.bevel([s * 13., 0., -5.], [30., 9., 17.], 4., 0x73b958);
        flipper.bevel([s * 24., -1., -13.], [13., 7., 16.], 3., 0x438544);
        add(flipper, [28. * s, 16., 22.], Joint::Flipper(s));
    }
    body
}

fn squid(add: &mut Add) -> Sculpt {
    let mut body = Sculpt::default();
    body.bevel([0., 38., 20.], [51., 50., 80.], 10., 0x784387);
    body.bevel([0., 38., 55.], [37., 35., 28.], 8., 0xb66ba4);
    body.bevel([0., 34., -14.], [56., 41., 30.], 7., 0xa55d9e);
    eye(&mut body, [27., 37., -16.], 18.);
    for s in SIDES {
        body.piece(
            [s * 27., 40., 36.],
            [22., 6., 43.],
            2.,
            Quat::from_rotation_y(-s * 0.32),
            0xdb87ac,
        );
        let mut arms = Sculpt::default();
        for i in 0..4 {
            let length = 34. + (i % 2) as f32 * 11.;
            let y = i as f32 * 9. - 13.;
            let x = s * (3. + (i % 2) as f32 * 9.);
            arms.bevel([x, y, -length * 0.5], [7., 7., length], 2., 0x874293);
            arms.block([x, y, -length], [6., 6., 6.], 0xf4bbcd);
        }
        add(arms, [s * 6., 34., -24.], Joint::Tentacles(s));
    }
    body
}

fn cetacean(whale: bool, add: &mut Add) -> Sculpt {
    let (back, flank, belly) = if whale {
        (0x243f64, 0x41638a, 0xbadbe6)
    } else {
        (0x416e95, 0x64a4c4, 0xe1f8ed)
    };
    let mut body = Sculpt::default();
    let w = if whale { 77. } else { 52. };
    body.bevel([0., 47., 18.], [w, 59., 139.], 15., flank);
    body.bevel([0., 63., 21.], [w * 0.92, 37., 129.], 12., back);
    body.bevel([0., 29., 26.], [w * 0.84, 27., 137.], 9., belly);
    body.bevel([0., 46., -54.], [w * 0.63, 37., 54.], 11., back);
    if whale {
        body.bevel([0., 49., 85.], [74., 63., 70.], 16., back);
        body.bevel([0., 31., 86.], [72., 24., 72.], 9., belly);
        body.block([0., 41., 119.], [54., 3., 5.], INK);
        body.block([0., 81., 64.], [12., 2., 8.], INK);
        eye(&mut body, [37., 53., 79.], 7.);
    } else {
        body.bevel([0., 50., 79.], [47., 46., 47.], 12., flank);
        body.bevel([0., 41., 103.], [22., 14., 37.], 5., flank);
        body.bevel([0., 35., 105.], [20., 6., 35.], 2., belly);
        eye(&mut body, [23., 54., 85.], 9.);
    }
    body.piece(
        [0., 84., -8.],
        [8., 28., 23.],
        3.,
        Quat::from_rotation_x(-0.48),
        back,
    );
    let mut tail = Sculpt::default();
    tail.bevel([0., 0., -12.], [23., 17., 35.], 6., back);
    for s in SIDES {
        body.piece(
            [w * 0.55 * s, 27., 25.],
            [32., 10., 52.],
            4.,
            Quat::from_rotation_z(-s * 0.5) * Quat::from_rotation_y(-s * 0.5),
            back,
        );
        tail.piece(
            [s * 17., 0., -31.],
            [40., 8., 21.],
            3.,
            Quat::from_rotation_y(s * 0.42),
            flank,
        );
    }
    add(tail, [0., 46., -72.], Joint::Fluke);
    body
}
