use super::{outfit, sculpt::Sculpt, RenderLayers, SEAT, SIDES, UPPER_ARM};
use bevy::prelude::*;
use voxorb_core::{
    appearance::*,
    boats::PASSENGER_Z,
    player::{Stance, SwimMode, FAST_SWIM_SPEED, SPRINT_SPEED, SWIM_SPEED, WALK_SPEED},
};

pub(super) struct ArmRig {
    pub shoulder: Entity,
    pub elbow: Entity,
}

pub(super) struct PlayerRig {
    pub look: Look,
    pub root: Entity,
    pub head: Entity,
    pub arms: [ArmRig; 2],
    pub held: Option<(Entity, u16)>,
    chest: Entity,
    legs: [(Entity, Entity); 2],
    phase: f32,
    stride: f32,
    airborne: f32,
    impact: f32,
    swim: f32,
    dive: f32,
}

pub(super) fn companion() -> Look {
    Look {
        skin: 0xb77951,
        hair_color: 0x3b2a1a,
        hat: Hat::Straw,
        top: Top::Sailor,
        accessory: Accessory::Scarf,
        fabric: 0x263d59,
        trim: 0xbd3d2d,
        gloves: false,
        freckles: false,
        ..default()
    }
}

pub(super) fn spawn_player_rig(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    look: Look,
    layer: RenderLayers,
    passenger: bool,
) -> PlayerRig {
    let root = if passenger {
        commands.spawn((
            Transform::from_xyz(0., SEAT.y, PASSENGER_Z),
            Visibility::Inherited,
        ))
    } else {
        commands.spawn((Transform::IDENTITY, Visibility::Hidden))
    }
    .id();
    // Fit the upper garments in mesh space so the held tool and arm lengths stay unchanged.
    let width = outfit::upper_width(look);
    let fit = |shape: Sculpt| shape.build().scaled_by(Vec3::new(width, 1., 1.));
    let mut part = |parent, mesh: Mesh, pose| {
        let id = commands
            .spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                pose,
                layer.clone(),
            ))
            .id();
        commands.entity(parent).add_child(id);
        id
    };
    let chest = part(root, fit(outfit::chest(look)), Transform::IDENTITY);
    let head = part(
        chest,
        outfit::head(look).build(),
        Transform::from_xyz(0., 1.35, 0.),
    );
    let arms = SIDES.map(|s| {
        let mut upper = Transform::from_xyz(s * 0.3375 * width, 1.35, 0.);
        let mut lower = Transform::from_xyz(0., -UPPER_ARM, 0.);
        if passenger {
            upper.rotation = Quat::from_rotation_z(-s * 0.19) * Quat::from_rotation_x(0.31);
            lower.rotation = Quat::from_rotation_x(0.34);
        }
        let shoulder = part(chest, fit(outfit::sleeve(look)), upper);
        let elbow = part(shoulder, outfit::forearm(look), lower);
        ArmRig { shoulder, elbow }
    });
    let legs = SIDES.map(|s| {
        let mut upper = Transform::from_xyz(s * 0.1125, 0.695, 0.);
        let mut lower = Transform::from_xyz(0., -0.34, 0.);
        if passenger {
            upper.rotation = Quat::from_rotation_x(1.29);
            lower.rotation = Quat::from_rotation_x(-0.64);
        }
        let thigh = part(root, outfit::thigh(look, s).build(), upper);
        let knee = part(thigh, outfit::shin(look).build(), lower);
        (thigh, knee)
    });
    PlayerRig {
        look,
        root,
        chest,
        head,
        arms,
        legs,
        phase: 0.,
        stride: 0.,
        airborne: 0.,
        impact: 0.,
        swim: 0.,
        dive: 0.,
        held: None,
    }
}

#[derive(Default)]
pub(super) struct Motion {
    pub time: f32,
    pub velocity: Vec3,
    pub pitch: f32,
    pub crouch: f32,
    pub prone: f32,
    pub flying: bool,
    pub jumping: bool,
    pub swimming: Option<SwimMode>,
    pub swing: f32,
    pub armed: bool,
}

pub(crate) fn swim_stroke_rate(speed: f32, dive: f32) -> f32 {
    2.6 + 3.3 * speed.min(FAST_SWIM_SPEED) / SWIM_SPEED - 0.9 * dive
}

impl PlayerRig {
    pub fn seated(&mut self, tf: &mut Query<&mut Transform>) {
        if let Ok(mut t) = tf.get_mut(self.chest) {
            *t = Transform::IDENTITY;
        }
        for (hip, knee) in self.legs {
            if let Ok([mut thigh, mut shin]) = tf.get_many_mut([hip, knee]) {
                thigh.translation.y = 0.695;
                thigh.translation.z = 0.;
                thigh.rotation = Quat::from_rotation_x(1.37);
                shin.rotation = Quat::from_rotation_x(-0.64);
            }
        }
        self.stride = 0.;
        self.airborne = 0.;
        self.impact = 0.;
        self.swim = 0.;
        self.dive = 0.;
    }

    pub fn animate(&mut self, tf: &mut Query<&mut Transform>, motion: Motion, dt: f32) {
        let Motion {
            time,
            velocity: v,
            pitch,
            crouch,
            prone,
            flying,
            jumping,
            swimming,
            swing,
            armed,
        } = motion;
        let speed = v.x.hypot(v.z);
        let walk = if jumping || flying || swimming.is_some() {
            0.
        } else {
            let pace = 5_f32
                .lerp(Stance::Crouching.speed(), crouch)
                .lerp(Stance::Prone.speed(), prone);
            (speed / pace).min(1.)
        };
        let blend = 1. - (-14. * dt).exp();
        self.stride += (walk - self.stride) * blend;
        let air = if jumping { 1. } else { 0. };
        self.impact = (self.impact - dt * 4.6).max(0.);
        if self.airborne > 0.65 && !jumping && swimming.is_none() && !flying {
            self.impact = 1.;
        }
        self.airborne += (air - self.airborne) * blend;
        let bend = (self.impact * std::f32::consts::PI).sin();
        let stride = self.stride;
        let run = walk * ((speed - WALK_SPEED) / (SPRINT_SPEED - WALK_SPEED)).clamp(0., 1.);
        let air = self.airborne;
        let drift = if flying { 1. } else { 0. };
        self.swim += (f32::from(swimming.is_some()) - self.swim) * blend;
        self.dive += (f32::from(swimming == Some(SwimMode::Dive)) - self.dive) * blend;
        let (swim, dive) = (self.swim, self.dive);
        let swim_speed = v.length();
        let effort = (swim_speed / SWIM_SPEED).min(1.);
        let rate = (3. + 1.65 * speed)
            .min(13. + 2. * run)
            .lerp(swim_stroke_rate(swim_speed, dive), swim);
        self.phase = (self.phase + dt * rate) % std::f32::consts::TAU;
        let (step, lift) = self.phase.sin_cos();
        let forward = (-v.z / speed.max(0.01)).clamp(-1., 1.);
        let lateral = (v.x / speed.max(0.01)).clamp(-1., 1.);
        let breath = (time * 2.6).sin();
        // Surface crawl alternates arms. Below the surface both hands sweep
        // out together, followed by a frog kick and an extended glide.
        let pull = 0.5 - 0.5 * lift;
        let kick = ((self.phase - 1.2).sin() * 0.5 + 0.5).powi(2);
        let water_lean = (-0.64 - effort * 0.43).lerp(-1.48 + 0.33 * pitch + 0.09 * v.y, dive);
        let strike = (swing * std::f32::consts::PI).sin().max(0.);
        let windup = -(swing * std::f32::consts::TAU).sin() * strike;
        let lean =
            -(0.14 + 0.13 * run) * forward * stride - 0.32 * drift - 0.14 * bend - 0.13 * strike;
        let lean = (lean - 0.54 * crouch)
            .lerp(-1.42 + 0.028 * breath, prone)
            .lerp(water_lean, swim);
        let turn = -0.14 * step * stride + (0.38 - 0.2 * prone) * strike;
        let hips_back = (0.23 * crouch).lerp(-0.60 * lean.sin(), swim);
        let rise = swim * (0.86 - 0.68 * lean.cos() + 0.025 * step);
        if let Ok(mut chest) = tf.get_mut(self.chest) {
            let pivot = Vec3::Y * 0.695;
            chest.rotation = Quat::from_euler(
                EulerRot::YXZ,
                turn,
                lean,
                -0.10 * lateral * stride + 0.025 * step * stride + swim * (1. - dive) * 0.22 * lift,
            );
            chest.translation = pivot - chest.rotation * pivot
                + Vec3::new(0.024 * step * stride, 0.009 * breath + rise, hips_back);
        }
        if let Ok(mut head) = tf.get_mut(self.head) {
            let look = (pitch - lean * 0.8).clamp(-0.94, 1.);
            head.rotation = Quat::from_rotation_y(-turn)
                * Quat::from_rotation_x(
                    look.lerp(1.4 + pitch.clamp(-0.45, 0.35), prone)
                        .lerp((-lean + pitch * 0.52).clamp(-0.65, 1.42), swim)
                        + 0.018 * breath,
                );
        }
        let mut floor = f32::INFINITY;
        for ((arm, (hip, knee)), s) in self.arms.iter().zip(self.legs).zip(SIDES) {
            let gait = s * step * stride;
            let recovery = (s * lift).max(0.) * stride;
            let tuck = (0.78 + 0.40 * run) * recovery
                + air * (0.67 + s * 0.28)
                + 0.78 * bend
                + 0.23 * drift;
            if let Ok([mut thigh, mut shin]) = tf.get_many_mut([hip, knee]) {
                let side_step = 0.23 * (gait * lateral + stride * lateral.abs());
                thigh.rotation = Quat::from_rotation_z(s * (side_step + 0.045 * air))
                    * Quat::from_rotation_x(
                        (0.65 + 0.17 * run) * gait * forward + 0.51 * tuck + air * s * 0.30
                            - 0.28 * drift,
                    );
                shin.rotation = Quat::from_rotation_x(-tuck);
                if crouch > 0. {
                    // Keep the shin nearly vertical over the planted boot.
                    let squat = Quat::from_rotation_z(s * (0.09 + side_step))
                        * Quat::from_rotation_x(1.46 + 0.16 * gait * forward + 0.14 * recovery);
                    thigh.rotation = thigh.rotation.slerp(squat, crouch);
                    shin.rotation = shin
                        .rotation
                        .slerp(Quat::from_rotation_x(-1.65 - 0.38 * recovery), crouch);
                }
                if prone > 0. {
                    // Pull one knee out to the side as the opposite arm reaches forward.
                    let fold = (gait * forward + s * lateral * stride).max(0.);
                    let crawl = Quat::from_rotation_y(s * (0.13 + 0.76 * fold))
                        * Quat::from_rotation_x(-1.45);
                    let spread = (prone * std::f32::consts::PI).sin();
                    thigh.rotation =
                        Quat::from_rotation_z(s * spread) * thigh.rotation.slerp(crawl, prone);
                    shin.rotation = shin.rotation.slerp(
                        Quat::from_rotation_y(-s * 1.05 * fold)
                            * Quat::from_rotation_x(-0.25 - 0.28 * recovery),
                        prone,
                    );
                }
                if swim > 0.001 {
                    let flutter = s * (2. * self.phase).sin() * (0.14 + 0.21 * effort);
                    let flex = (0.24 - 0.4 * flutter).lerp(0.08 + 1.14 * kick, dive);
                    let sweep = (0.10 + 0.48 * kick * dive) * s;
                    let leg = Quat::from_rotation_y(sweep)
                        * Quat::from_rotation_x(lean + flutter * (1. - dive) + 0.56 * flex);
                    thigh.rotation = thigh.rotation.slerp(leg, swim);
                    shin.rotation = shin.rotation.slerp(Quat::from_rotation_x(-flex), swim);
                }
                // Project the sole onto world Y, including the toe and heel when tilted.
                let up = (thigh.rotation * shin.rotation).inverse() * Vec3::Y;
                let sole =
                    up.dot(Vec3::new(0., -0.355, -0.035)) - up.x.abs() * 0.105 - up.z.abs() * 0.15;
                floor = floor.min(0.695 + (thigh.rotation * shin.translation).y + sole);
            }
            if let Ok([mut upper, mut lower]) = tf.get_many_mut([arm.shoulder, arm.elbow]) {
                let right = s > 0.;
                let grip = right && armed;
                let punch = if right { strike } else { 0. };
                let reach = if grip { 0.55 } else { 0. };
                let arc = -(0.59 + 0.19 * run)
                    * gait
                    * forward
                    * (1. - punch)
                    * if grip { 0.35 } else { 1. };
                let elbow = stride * (0.38 + 0.17 * s * step + 0.66 * run) + 0.14 * air;
                let spread = 0.08 + 0.022 * breath + 0.42 * air + 0.74 * drift;
                upper.rotation = Quat::from_rotation_z(s * (spread - 0.18 * punch))
                    * Quat::from_rotation_x(
                        reach + arc - 0.36 * elbow
                            + 0.21 * air
                            + 0.34 * drift
                            + punch * (1.20 - reach + pitch * 0.55)
                            + if right { windup * 0.45 } else { -0.24 * strike },
                    );
                lower.rotation = Quat::from_rotation_x(
                    elbow * (1. - punch) + if right { 0.45 * windup.max(0.) } else { 0. },
                );
                if crouch > 0. {
                    upper.rotation *= Quat::from_rotation_x(crouch * (0.56 - 0.35 * punch));
                    lower.rotation *= Quat::from_rotation_x(crouch * 0.28);
                }
                if prone > 0. {
                    // Brace on the elbows. Keep the forearms roughly parallel to the ground.
                    let pull = -gait * forward + s * lateral * stride;
                    let shoulder = Quat::from_rotation_x(1.42)
                        * Quat::from_rotation_y(-s * (0.68 - 0.52 * pull - 0.36 * punch))
                        * Quat::from_rotation_x(0.96 + 0.22 * recovery + 0.45 * punch);
                    let forearm = Quat::from_rotation_x(1.42)
                        * Quat::from_rotation_y(s * (0.48 - 0.25 * punch - 0.30 * pull))
                        * Quat::from_rotation_x(1.62 + 0.3 * windup + 0.28 * punch);
                    upper.rotation = upper.rotation.slerp(shoulder, prone);
                    lower.rotation = lower.rotation.slerp(shoulder.inverse() * forearm, prone);
                }
                if swim > 0.001 {
                    let reach = (1.56 + 1.35 * step * s).lerp(2.95 - 1.98 * pull, dive);
                    let spread = (0.48 + 0.33 * s * lift).lerp(0.13 + 1.04 * step.max(0.), dive);
                    let fold = (0.29 + 0.77 * (s * lift).max(0.))
                        .lerp(0.09 + 1.27 * (-step).max(0.), dive);
                    let stroke = Quat::from_rotation_y(-s * spread)
                        * Quat::from_rotation_x(reach + punch * 0.5);
                    upper.rotation = upper.rotation.slerp(stroke, swim);
                    lower.rotation = lower
                        .rotation
                        .slerp(Quat::from_rotation_x(fold * (1. - punch)), swim);
                }
            }
        }
        if let Ok([mut chest, mut left, mut right]) =
            tf.get_many_mut([self.chest, self.legs[0].0, self.legs[1].0])
        {
            let standing = floor.clamp(-0.08, 0.12) * (1. - air) * (1. - swim) * (1. - drift);
            let adjust = standing
                .lerp(floor.clamp(0., 0.36), crouch)
                .lerp(0.50, prone)
                * (1. - swim);
            chest.translation.y -= adjust;
            left.translation.y = 0.695 + rise - adjust;
            right.translation.y = 0.695 + rise - adjust;
            left.translation.z = hips_back;
            right.translation.z = hips_back;
        }
    }
}
