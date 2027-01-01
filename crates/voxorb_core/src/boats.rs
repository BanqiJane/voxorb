//! Oak boat entity simulation: placement, water buoyancy, rowing, and saving.

use crate::block_ids::block;
use crate::blocks::block_def;
use crate::mobs::{mob_spec, Breeding, Mob, MobKind, MobManager, MobSpec, JUVENILE_GROWTH_SECONDS};
use crate::player::{raycast_block, MoveInput, PlayerState, Stance};
use crate::shapes::{aabb_blocked, BlockAccess};
use crate::water::fluid_top_height;
use crate::world::World;
use serde::{Deserialize, Serialize};

pub const BOAT_W: f32 = 1.44;
pub const BOAT_L: f32 = 3.5;
pub const BOAT_SPEED: f32 = 4.6;
pub const ROWER_Z: f32 = -0.14;
pub const ROWER_EYE_Z: f32 = ROWER_Z - 0.16;
pub const PASSENGER_Z: f32 = 1.02;
pub const BOARDING_RANGE: f32 = 4.;

// Longitudinal position, half beam, and rail height relative to the hull origin.
// Both the mesh and the interaction footprint follow this profile, bow first.
pub const HULL: [(f32, f32, f32); 9] = [
    (-BOAT_L * 0.5, 0.065, 0.48),
    (-1.52, 0.295, 0.39),
    (-1.18, 0.51, 0.30),
    (-0.78, 0.65, 0.245),
    (-0.32, BOAT_W * 0.5, 0.225),
    (0.32, BOAT_W * 0.5, 0.225),
    (0.88, 0.68, 0.245),
    (1.36, 0.595, 0.29),
    (BOAT_L * 0.5, 0.465, 0.36),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Passenger {
    Companion,
    Animal {
        kind: MobKind,
        hp: i32,
        egg_timer: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        juvenile_age: Option<f32>,
        #[serde(default)]
        kept: bool,
        #[serde(default)]
        breeding: Breeding,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wool_ready_at: Option<f64>,
    },
}

impl Passenger {
    pub fn name(self) -> &'static str {
        match self {
            Self::Companion => "船伴阿澜",
            Self::Animal {
                kind, juvenile_age, ..
            } => kind.stage_spec(juvenile_age.is_some()).name,
        }
    }

    pub fn update(&mut self, now: f64, dt: f32) {
        if let Self::Animal {
            kind,
            hp,
            juvenile_age,
            breeding,
            wool_ready_at,
            ..
        } = self
        {
            breeding.tick(dt);
            if wool_ready_at.is_some_and(|end| now >= end) {
                *wool_ready_at = None;
            }
            if let Some(age) = juvenile_age {
                *age += dt;
                if *age >= JUVENILE_GROWTH_SECONDS {
                    *hp += mob_spec(*kind).hp - kind.stage_spec(true).hp;
                    *juvenile_age = None;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Boat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    #[serde(default)]
    pub speed: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passenger: Option<Passenger>,
}

impl Boat {
    pub fn invite(&mut self) -> bool {
        if self.passenger.is_some() {
            return false;
        }
        self.passenger = Some(Passenger::Companion);
        true
    }

    pub fn boarding_distance(&self, world: &World, m: &Mob) -> Option<f32> {
        let spec = m.spec();
        if self.passenger.is_some() || m.hp <= 0 || spec.hostile || m.kind.is_aquatic() {
            return None;
        }
        let origin = [self.x, self.y + 0.95, self.z];
        let delta = [
            m.x - self.x,
            m.y + spec.height * 0.5 - origin[1],
            m.z - self.z,
        ];
        let d = delta[0].hypot(delta[1]).hypot(delta[2]);
        if d > BOARDING_RANGE
            || (d > 0.01 && raycast_block(world, origin, delta.map(|v| v / d), d).is_some())
        {
            return None;
        }
        Some(d)
    }

    // Transfer ownership from the roaming population to the persistent rear seat.
    // A passenger must not run AI, despawn, or be duplicated on a world reload.
    pub fn board_animal(&mut self, world: &World, mobs: &mut MobManager, id: u64) -> bool {
        let Some(i) = mobs
            .mobs
            .iter()
            .position(|m| m.id == id && self.boarding_distance(world, m).is_some())
        else {
            return false;
        };
        let mut m = mobs.mobs.swap_remove(i);
        m.breeding.cancel();
        self.passenger = Some(Passenger::Animal {
            kind: m.kind,
            hp: m.hp,
            egg_timer: m.egg_timer,
            juvenile_age: m.juvenile_age,
            kept: m.kept,
            breeding: m.breeding,
            wool_ready_at: m.wool_ready_at,
        });
        true
    }

    // Prefer a clear landing on shore. In open water use the surface alongside.
    fn landing(&self, world: &World, spec: MobSpec) -> Option<(f32, f32, f32)> {
        let hw = spec.width * 0.5;
        let level = self.y.floor() as i32;
        let mut water = None;
        for radius in [1.55, 2.45, 3.25] {
            for i in 0..12 {
                let offset = i as f32 * std::f32::consts::TAU / 12.;
                // The innermost ring intersects the bow and stern.
                if radius < BOAT_L * 0.5 + hw && (radius * offset.cos()).abs() < BOAT_W * 0.5 + hw {
                    continue;
                }
                let (sin, cos) = (self.yaw + offset).sin_cos();
                let x = self.x + radius * cos;
                let z = self.z - radius * sin;
                let (bx, bz) = (x.floor() as i32, z.floor() as i32);
                let Some(by) = (level - 1..=level + 1)
                    .rev()
                    .find(|&by| world.get_block(bx, by, bz) != block::AIR)
                else {
                    continue;
                };
                let y = by as f32 + 1.;
                if world.get_block(bx, by + 1, bz) != block::AIR
                    || aabb_blocked(world, x - hw, y, z - hw, x + hw, y + spec.height, z + hw)
                {
                    continue;
                }
                let id = world.get_block(bx, by, bz);
                if block_def(id).solid {
                    return Some((x, y, z));
                }
                if crate::block_ids::is_water(id) && water.is_none() {
                    water = Some((x, y, z));
                }
            }
        }
        water
    }

    pub fn disembark(&mut self, world: &World, mobs: &mut MobManager) -> bool {
        let Some(passenger) = self.passenger else {
            return false;
        };
        if let Passenger::Animal {
            kind,
            hp,
            egg_timer,
            juvenile_age,
            kept,
            breeding,
            wool_ready_at,
        } = passenger
        {
            let Some((x, y, z)) = self.landing(world, kind.stage_spec(juvenile_age.is_some()))
            else {
                return false;
            };
            mobs.spawn_mob(kind, x, y, z);
            let m = mobs.mobs.last_mut().unwrap();
            m.hp = hp;
            m.juvenile_age = juvenile_age;
            m.kept = kept;
            m.breeding = breeding;
            m.egg_timer = egg_timer;
            m.wool_ready_at = wool_ready_at;
        }
        self.passenger = None;
        true
    }

    /// Test the ray in boat space, including the raised ends and the empty cockpit.
    pub fn hit_distance(&self, eye: [f32; 3], dir: [f32; 3], reach: f32) -> Option<f32> {
        if (eye[0] - self.x).abs().max((eye[2] - self.z).abs()) > reach + BOAT_L {
            return None;
        }
        let (sin, cos) = self.yaw.sin_cos();
        for i in 0..=(reach * 16.) as i32 {
            let t = i as f32 / 16.;
            let y = eye[1] - self.y + dir[1] * t;
            if !(-0.1..=0.8).contains(&y) {
                continue;
            }
            let dx = eye[0] - self.x + dir[0] * t;
            let dz = eye[2] - self.z + dir[2] * t;
            let x = (dx * cos - dz * sin).abs();
            let z = dx * sin + dz * cos;
            if let Some(pair) = HULL
                .windows(2)
                .find(|pair| (pair[0].0..=pair[1].0).contains(&z))
            {
                let [(a, w, h), (b, v, k)] = [pair[0], pair[1]];
                let f = (z - a) / (b - a);
                if x <= w + (v - w) * f + 0.04 && y <= 0.30 + h + (k - h) * f {
                    return Some(t);
                }
            }
        }
        None
    }

    fn obstructions(world: &World, x: f32, y: f32, z: f32, yaw: f32) -> usize {
        let (sin, cos) = yaw.sin_cos();
        let mut count = 0;
        for (along, beam, rail) in HULL {
            for across in [-beam, 0., beam] {
                let bx = (x + across * cos + along * sin).floor() as i32;
                let bz = (z - across * sin + along * cos).floor() as i32;
                if ((y - 0.04).floor() as i32..=(y + rail + 0.26).floor() as i32)
                    .any(|by| block_def(world.get_block(bx, by, bz)).solid)
                {
                    count += 1;
                }
            }
        }
        count
    }

    pub fn fits(&self, world: &World) -> bool {
        Self::obstructions(world, self.x, self.y, self.z, self.yaw) == 0
    }

    pub fn water_surface_at(world: &World, x: f32, y: f32, z: f32) -> Option<f32> {
        let bx = x.floor() as i32;
        let bz = z.floor() as i32;
        let by0 = y.floor() as i32;
        for by in (by0 - 1..=by0 + 1).rev() {
            if crate::block_ids::is_water(world.get_block(bx, by, bz)) {
                let above = crate::block_ids::is_water(world.get_block(bx, by + 1, bz));
                let h = fluid_top_height(block::WATER, world.get_meta(bx, by, bz), above);
                return Some(by as f32 + h);
            }
        }
        None
    }

    pub fn update_ridden(
        &mut self,
        world: &World,
        player: &mut PlayerState,
        input: MoveInput,
        dt: f32,
    ) {
        // Old saves can have a smaller hull parked beside a bank. Let it back out.
        let can_move = |x, y, z, yaw| {
            let next = Self::obstructions(world, x, y, z, yaw);
            next == 0 || next <= Self::obstructions(world, self.x, self.y, self.z, self.yaw)
        };
        let yaw = self.yaw - input.strafe * 1.9 * dt;
        let yaw = if yaw == self.yaw || can_move(self.x, self.y, self.z, yaw) {
            yaw
        } else {
            self.yaw
        };
        let target_speed = input.forward * BOAT_SPEED;
        let a = 1.0 - (-5.0 * dt).exp();
        self.speed += (target_speed - self.speed) * a;

        let nx = self.x - yaw.sin() * self.speed * dt;
        let nz = self.z - yaw.cos() * self.speed * dt;
        if let Some(surf) = Self::water_surface_at(world, nx, self.y, nz) {
            let above = world.get_block(nx.floor() as i32, surf.ceil() as i32, nz.floor() as i32);
            let clear = above == block::AIR || crate::block_ids::is_floating_plant(above);
            if (surf - self.y).abs() <= 1.05 && clear && can_move(nx, surf, nz, yaw) {
                self.x = nx;
                self.y = surf;
                self.z = nz;
            } else {
                self.speed *= 0.25;
            }
        } else {
            self.speed *= 0.25;
        }
        self.yaw = yaw;
        self.seat_rider(player);
        player.air = (player.air + 4. * dt).min(player.air_max);
        player.drown_tick = 0.;
    }

    pub fn seat_rider(&self, player: &mut PlayerState) {
        player.restore_stance(Stance::Standing);
        // Put the eye and interaction rays just forward of the seated shoulders.
        player.x = self.x + self.yaw.sin() * ROWER_EYE_Z;
        player.y = self.y + 0.03;
        player.z = self.z + self.yaw.cos() * ROWER_EYE_Z;
        player.vx = 0.0;
        player.vy = 0.0;
        player.vz = 0.0;
        player.eye_in_water = false;
        player.feet_in_water = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{galaxy::Galaxy, planets::PlanetTerrain, terrain_common::CHUNK_VOLUME};

    fn lagoon() -> (World, Boat) {
        let galaxy = Galaxy::new(12345);
        let body = galaxy.home_system().find_body("p2").unwrap();
        let mut world = World::new(PlanetTerrain::new(
            body.seed,
            body.config,
            Some(body.size_blocks),
        ));
        world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
        for x in 4..=12 {
            for z in 4..=12 {
                world.set_block(x, 100, z, block::WATER, 0);
            }
        }
        // A pre-passenger save must still load with an empty seat.
        let boat = serde_json::from_str(r#"{"x":8.5,"y":100.88889,"z":8.5,"yaw":0}"#).unwrap();
        (world, boat)
    }

    #[test]
    fn a_single_rear_seat_survives_reload_and_releases_the_animal_on_shore() {
        let (mut world, mut boat) = lagoon();
        let mut mobs = MobManager::default();
        let duck = mobs.spawn_mob(MobKind::Duck, 10., 101., 8.5);
        mobs.mobs[0].hp = 3;
        mobs.mobs[0].egg_timer = 0.7;
        assert!(boat.invite());
        assert!(!boat.board_animal(&world, &mut mobs, duck));
        assert_eq!(mobs.mobs.len(), 1);
        assert!(boat.disembark(&world, &mut mobs));
        assert!(boat.board_animal(&world, &mut mobs, duck));
        assert!(!boat.invite());
        assert!(mobs.mobs.is_empty());
        let mut restored: Boat =
            serde_json::from_str(&serde_json::to_string(&boat).unwrap()).unwrap();
        assert_eq!(restored.passenger, boat.passenger);
        world.set_block(10, 101, 8, block::DIRT, 0);
        assert!(restored.disembark(&world, &mut mobs));
        assert!(!restored.disembark(&world, &mut mobs));
        assert_eq!(mobs.mobs.len(), 1);
        let m = &mobs.mobs[0];
        assert_eq!(
            (m.kind, m.hp, m.egg_timer, m.y),
            (MobKind::Duck, 3, 0.7, 102.)
        );
    }

    #[test]
    fn juvenile_passenger_keeps_growing_across_save_and_disembark() {
        let (world, mut boat) = lagoon();
        let mut mobs = MobManager::default();
        let duck = mobs.spawn_mob(MobKind::Duck, 10., 101., 8.5);
        mobs.mobs[0].make_juvenile(JUVENILE_GROWTH_SECONDS - 1.);
        assert!(boat.board_animal(&world, &mut mobs, duck));
        boat.passenger.as_mut().unwrap().update(0., 0.5);
        let mut restored: Boat =
            serde_json::from_str(&serde_json::to_string(&boat).unwrap()).unwrap();
        assert_eq!(restored.passenger.unwrap().name(), "雏鸭");
        assert!(restored.disembark(&world, &mut mobs));
        let m = &mobs.mobs[0];
        assert_eq!(m.juvenile_age, Some(JUVENILE_GROWTH_SECONDS - 0.5));
        let id = m.id;
        assert!(restored.board_animal(&world, &mut mobs, id));
        restored.passenger.as_mut().unwrap().update(0., 0.5);
        assert_eq!(restored.passenger.unwrap().name(), "鸭");
        assert!(restored.disembark(&world, &mut mobs));
        assert!(!mobs.mobs[0].is_juvenile());
        assert_eq!(mobs.mobs[0].hp, mob_spec(MobKind::Duck).hp);

        let old: Passenger =
            serde_json::from_str(r#"{"Animal":{"kind":"Duck","hp":5,"egg_timer":2.0}}"#).unwrap();
        assert_eq!(old.name(), "鸭");
    }

    #[test]
    fn animal_must_be_alive_passive_in_range_and_visible() {
        let (mut world, mut boat) = lagoon();
        let mut mobs = MobManager::default();
        let zombie = mobs.spawn_mob(MobKind::Zombie, 9., 101., 8.5);
        let sheep = mobs.spawn_mob(MobKind::Sheep, 14., 101., 8.5);
        assert!(!boat.board_animal(&world, &mut mobs, zombie));
        assert!(!boat.board_animal(&world, &mut mobs, sheep));
        mobs.mobs[1].x = 11.;
        world.set_block(10, 101, 8, block::STONE, 0);
        assert!(!boat.board_animal(&world, &mut mobs, sheep));
        world.set_block(10, 101, 8, block::AIR, 0);
        mobs.mobs[1].hp = 0;
        assert!(!boat.board_animal(&world, &mut mobs, sheep));
        mobs.mobs[1].hp = 3;
        mobs.mobs[1].wool_ready_at = Some(1200.);
        assert!(boat.board_animal(&world, &mut mobs, sheep));
        assert!(boat.disembark(&world, &mut mobs));
        assert_eq!(mobs.mobs[1].y, 101.);
        assert_eq!(mobs.mobs[1].wool_ready_at, Some(1200.));
    }

    #[test]
    fn no_landing_leaves_the_passenger_on_board() {
        let (world, mut boat) = lagoon();
        let mut mobs = MobManager::default();
        let pig = mobs.spawn_mob(MobKind::Pig, 10., 101., 8.5);
        assert!(boat.board_animal(&world, &mut mobs, pig));
        let seat = boat.passenger;
        boat.y = 130.;
        assert!(!boat.disembark(&world, &mut mobs));
        assert_eq!(boat.passenger, seat);
        assert!(mobs.mobs.is_empty());
    }

    #[test]
    fn pointed_bow_can_be_clicked_and_stops_at_the_bank() {
        let (mut world, mut boat) = lagoon();
        let down = [0., -1., 0.];
        assert!(boat.hit_distance([8.5, 103., 6.9], down, 5.).is_some());
        assert!(boat.hit_distance([9.1, 103., 6.9], down, 5.).is_none());
        boat.yaw = std::f32::consts::FRAC_PI_2;
        assert!(boat.hit_distance([6.9, 103., 8.5], down, 5.).is_some());
        let mut player = PlayerState::new([8.5, 101., 8.5]);
        world.set_block(5, 100, 8, block::DIRT, 0);
        for _ in 0..30 {
            boat.update_ridden(
                &world,
                &mut player,
                MoveInput {
                    forward: 1.,
                    ..Default::default()
                },
                0.05,
            );
        }
        assert!(boat.fits(&world));
        assert!((7.75..8.).contains(&boat.x));
    }
}
