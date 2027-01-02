//! One stroke clock for the mounted boat's oars and the rider's hands.
use bevy::prelude::*;
use std::f32::consts::TAU;
use voxorb_core::{
    boats::{BOAT_SPEED, BOAT_W, ROWER_Z},
    player::MoveInput,
};

pub const SIDES: [f32; 2] = [-1., 1.];
pub const SEAT: Vec3 = Vec3::new(0., -0.49, ROWER_Z);
pub const CAMERA_DISTANCE: f64 = 5.0;
pub const GRIP: f32 = 0.36;
pub const LOCK_Z: f32 = SEAT.z - 0.08;
pub const LOCK_Y: f32 = 0.34;
pub const BLADE_TIP: f32 = 1.37;
pub const UPPER_ARM: f32 = 0.325;

#[derive(Default)]
pub struct Rowing {
    phase: f32,
    drive: [f32; 2],
}

impl Rowing {
    /// Returns true once per stroke, when the blades enter the water.
    pub fn update(&mut self, input: MoveInput, speed: f32, dt: f32) -> bool {
        let previous = self.phase;
        // Opposite strokes pivot in place. While travelling, ease off the inside oar.
        for (drive, side) in self.drive.iter_mut().zip(SIDES) {
            let target = (input.forward - side * input.strafe * 0.8).clamp(-1., 1.);
            *drive += (target - *drive).clamp(-5. * dt, 5. * dt);
        }
        if self.drive == [0.; 2] {
            self.phase = 0.;
        } else {
            let rate = 0.72 + 0.42 * (speed.abs() / BOAT_SPEED).min(1.);
            self.phase = (self.phase + dt * TAU * rate) % TAU;
        }
        previous < TAU * 0.5 && self.phase >= TAU * 0.5
    }

    pub fn oars(&self) -> [Transform; 2] {
        // From the parked position, recover above the water before the first pull.
        let (lift, swing) = self.phase.sin_cos();
        std::array::from_fn(|i| {
            let side = SIDES[i];
            let drive = self.drive[i];
            // The bow faces -Z. Sweep the submerged blade aft, then lift on recovery.
            let sweep = 0.96 * (1. - drive.abs()) + 0.70 * swing * drive;
            let angle = 0.10 + drive.abs() * (0.23 - 0.315 * lift);
            Transform::from_xyz(side * BOAT_W * 0.5, LOCK_Y, LOCK_Z).with_rotation(
                Quat::from_rotation_y(-side * sweep) * Quat::from_rotation_z(-side * angle),
            )
        })
    }
}

/// Solve two equal links from shoulder to grip, bending the elbow aft and out.
pub fn arm_rotations(side: f32, shoulder: Vec3, oar: Transform) -> (Quat, Quat) {
    let grip = oar.transform_point(Vec3::X * (-side * GRIP));
    let half = (grip - SEAT - shoulder) * 0.5;
    let bend = Vec3::new(side * 0.5, 0., 1.).reject_from(half).normalize();
    let offset = bend * (UPPER_ARM.powi(2) - half.length_squared()).max(0.).sqrt();
    let upper = Quat::from_rotation_arc(Vec3::NEG_Y, (half + offset).normalize());
    let lower = Quat::from_rotation_arc(Vec3::NEG_Y, upper.inverse() * (half - offset).normalize());
    (upper, lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submerged_strokes_reverse_and_steer_then_settle_on_release() {
        for (forward, strafe, directions) in [
            (1., 0., [1., 1.]),
            (-1., 0., [-1., -1.]),
            (0., 1., [1., -1.]),
            (0., -1., [-1., 1.]),
        ] {
            let input = MoveInput {
                forward,
                strafe,
                ..default()
            };
            let mut rowing = Rowing::default();
            let idle = rowing.oars();
            let tips = |rowing: &Rowing| {
                let oars = rowing.oars();
                [0, 1].map(|i| oars[i].transform_point(Vec3::X * SIDES[i] * BLADE_TIP))
            };
            let mut wet = [false; 2];
            for _ in 0..120 {
                let last = tips(&rowing);
                rowing.update(input, forward * BOAT_SPEED, 1. / 60.);
                let next = tips(&rowing);
                for i in 0..2 {
                    // Hull origin is 0.22 above the water.
                    if last[i].y < -0.22 && next[i].y < -0.22 {
                        assert!((next[i].z - last[i].z) * directions[i] > 0.);
                        wet[i] = true;
                    }
                }
            }
            assert_eq!(wet, [true; 2]);
            for _ in 0..15 {
                rowing.update(MoveInput::default(), 0., 1. / 60.);
            }
            assert_eq!(rowing.oars(), idle);
        }
    }
}
