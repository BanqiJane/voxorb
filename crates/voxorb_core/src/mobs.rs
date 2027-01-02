//! Animal and hostile spawning, AI, eggs and combat.

mod aquatic;
mod breeding;
mod contact;
mod feeding;
mod juvenile;
#[cfg(test)]
mod tests;
pub use aquatic::{FishSpecies, KeptFish};
pub use breeding::{Breeding, KeptAnimal};
pub use feeding::FeedResult;
pub use juvenile::JUVENILE_GROWTH_SECONDS;

use crate::block_ids::{block, is_grass_like_block, is_leaves_block, is_log_block, item};
use crate::blocks::block_def;
use crate::player::{GameMode, PlayerState};
use crate::shapes::{aabb_blocked, BlockAccess};
use crate::terrain_common::HEIGHT;
use crate::world::World;

pub const EGG_CHECK_INTERVAL: f32 = 5.0;
pub const EGG_LAY_CHANCE: f32 = 0.015;
pub const TADPOLE_GROWTH_SECONDS: f32 = JUVENILE_GROWTH_SECONDS;
const PAIR_CHANCE: f32 = 0.10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Partner {
    Adult,
    Juvenile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum MobKind {
    Pig,
    Sheep,
    Cow,
    Chicken,
    Duck,
    Goose,
    Zombie,
    Fish(FishSpecies),
    Squid,
    SeaTurtle,
    Dolphin,
    Whale,
    Frog,
    Tadpole,
}

impl MobKind {
    pub fn is_aquatic(self) -> bool {
        matches!(
            self,
            Self::Fish(_)
                | Self::Squid
                | Self::SeaTurtle
                | Self::Dolphin
                | Self::Whale
                | Self::Frog
                | Self::Tadpole
        )
    }
}

pub const PASSIVE_KINDS: [MobKind; 6] = [
    MobKind::Pig,
    MobKind::Sheep,
    MobKind::Cow,
    MobKind::Chicken,
    MobKind::Duck,
    MobKind::Goose,
];

#[derive(Debug, Clone, Copy)]
pub struct MobSpec {
    pub kind: MobKind,
    pub name: &'static str,
    pub hp: i32,
    pub speed: f32,
    pub width: f32,
    pub height: f32,
    pub hostile: bool,
    pub bird: bool,
    pub egg_item: Option<u16>,
    pub color: [u8; 3],
    pub drops: &'static [(u16, u32, u32)],
}

impl MobSpec {
    /// The turning clearance for a swimmer includes its tail. Its actual
    /// beam is narrower for both targeting and contact with the player.
    fn half_beam(&self) -> f32 {
        let r = self.width * 0.5;
        match self.kind {
            MobKind::Fish(_) => r * 0.38,
            MobKind::Tadpole => r * 0.55,
            MobKind::Squid | MobKind::Dolphin | MobKind::Whale => r * 0.42,
            _ => r,
        }
    }
}

pub fn mob_spec(kind: MobKind) -> MobSpec {
    use MobKind::*;
    match kind {
        Fish(_) | Squid | SeaTurtle | Dolphin | Whale | Frog | Tadpole => aquatic::spec(kind),
        Pig => MobSpec {
            kind,
            name: "猪",
            hp: 8,
            speed: 1.7,
            width: 0.7,
            height: 0.9,
            hostile: false,
            bird: false,
            egg_item: None,
            color: [236, 152, 166],
            drops: &[(item::PORK, 1, 2), (item::BONE, 1, 2)],
        },
        Sheep => MobSpec {
            kind,
            name: "羊",
            hp: 6,
            speed: 1.6,
            width: 0.7,
            height: 1.2,
            hostile: false,
            bird: false,
            egg_item: None,
            color: [242, 242, 240],
            drops: &[
                (item::MUTTON, 1, 2),
                (block::WOOL as u16, 2, 5),
                (item::BONE, 1, 2),
            ],
        },
        Cow => MobSpec {
            kind,
            name: "牛",
            hp: 10,
            speed: 1.5,
            width: 0.75,
            height: 1.25,
            hostile: false,
            bird: false,
            egg_item: None,
            color: [112, 78, 56],
            drops: &[
                (item::BEEF, 1, 2),
                (item::LEATHER, 1, 2),
                (item::BONE, 1, 2),
            ],
        },
        Chicken => MobSpec {
            kind,
            name: "鸡",
            hp: 4,
            speed: 1.8,
            width: 0.45,
            height: 0.65,
            hostile: false,
            bird: true,
            egg_item: Some(item::EGG),
            color: [248, 244, 234],
            drops: &[(item::CHICKEN, 1, 1), (item::FEATHER, 1, 2)],
        },
        Duck => MobSpec {
            kind,
            name: "鸭",
            hp: 5,
            speed: 1.75,
            width: 0.5,
            height: 0.72,
            hostile: false,
            bird: true,
            egg_item: Some(item::DUCK_EGG),
            color: [164, 146, 108],
            drops: &[(item::DUCK, 1, 2), (item::FEATHER, 1, 2)],
        },
        Goose => MobSpec {
            kind,
            name: "鹅",
            hp: 7,
            speed: 1.85,
            width: 0.56,
            height: 0.98,
            hostile: false,
            bird: true,
            egg_item: Some(item::GOOSE_EGG),
            color: [228, 232, 236],
            drops: &[(item::GOOSE, 1, 2), (item::FEATHER, 1, 3)],
        },
        Zombie => MobSpec {
            kind,
            name: "僵尸",
            hp: 12,
            speed: 2.3,
            width: 0.6,
            height: 1.9,
            hostile: true,
            bird: false,
            egg_item: None,
            color: [86, 134, 78],
            drops: &[(item::ROTTEN_FLESH, 0, 1), (item::BONE, 1, 2)],
        },
    }
}

pub fn initial_passive_count(fauna_density: f64) -> usize {
    if fauna_density > 0.0 {
        (12.0 * fauna_density).round().max(1.0) as usize
    } else {
        0
    }
}

pub fn passive_cap(fauna_density: f64) -> usize {
    if fauna_density > 0.0 {
        (15.0 * fauna_density).round().max(1.0) as usize
    } else {
        0
    }
}

pub fn hostile_cap(fauna_density: f64) -> usize {
    if fauna_density > 0.0 {
        (8.0 * fauna_density).round().max(1.0) as usize
    } else {
        0
    }
}

/// Top-down scan skipping leaves/logs/snow_layer to find a valid spawn ground Y.
pub fn find_spawn_ground_y(world: &World, wx: i32, wz: i32, require_grass: bool) -> Option<i32> {
    for y in (4..HEIGHT - 3).rev() {
        let id = world.get_block(wx, y, wz);
        if id == block::AIR || id == block::SNOW_LAYER || is_leaves_block(id) || is_log_block(id) {
            continue;
        }
        if crate::block_ids::is_water(id) || id == block::LAVA {
            return None;
        }
        let def = block_def(id);
        if !def.solid {
            continue;
        }
        if require_grass && !is_grass_like_block(id) {
            return None;
        }
        let a1 = world.get_block(wx, y + 1, wz);
        let a2 = world.get_block(wx, y + 2, wz);
        let clear =
            |b: u8| !block_def(b).solid && !crate::block_ids::is_water(b) && b != block::LAVA;
        if clear(a1) && clear(a2) {
            return Some(y + 1);
        }
        return None;
    }
    None
}

#[derive(Debug, Clone)]
pub struct Mob {
    pub id: u64,
    pub kind: MobKind,
    pub(crate) juvenile_age: Option<f32>,
    pub breeding: Breeding,
    pub(crate) kept: bool,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub yaw: f32,
    pub hp: i32,
    pub on_ground: bool,
    pub hurt_cd: f32,
    pub flash: f32,
    pub flee_timer: f32,
    pub attack_cd: f32,
    pub ai_timer: f32,
    pub ai_walking: bool,
    pub walk_phase: f32,
    pub egg_timer: f32,
    eating_timer: f32,
    pub wool_ready_at: Option<f64>,
    pub burn_timer: f32,
    pub lava_timer: f32,
    swim: aquatic::Swim,
}

impl Mob {
    pub fn new(id: u64, kind: MobKind, x: f32, y: f32, z: f32, yaw: f32) -> Self {
        let spec = mob_spec(kind);
        Self {
            id,
            kind,
            juvenile_age: (kind == MobKind::Tadpole).then_some(0.),
            breeding: Breeding::default(),
            kept: false,
            x,
            y,
            z,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw,
            hp: spec.hp,
            on_ground: false,
            hurt_cd: 0.0,
            flash: 0.0,
            flee_timer: 0.0,
            attack_cd: 0.0,
            ai_timer: 1.5,
            ai_walking: false,
            walk_phase: 0.0,
            wool_ready_at: None,
            egg_timer: EGG_CHECK_INTERVAL * 0.9,
            eating_timer: 0.,
            burn_timer: 0.0,
            lava_timer: 0.0,
            swim: aquatic::Swim::new(yaw, y),
        }
    }

    /// Evaluates whether a bird lays an egg on this step (`rng_val in [0,1)`).
    pub fn tick_egg(&mut self, dt: f32, rng_val: f32) -> Option<u16> {
        let egg = self.spec().egg_item?;
        if self.flee_timer > 0.0 {
            return None;
        }
        self.egg_timer -= dt;
        if self.egg_timer <= 0.0 {
            self.egg_timer += EGG_CHECK_INTERVAL;
            if rng_val < EGG_LAY_CHANCE {
                return Some(egg);
            }
        }
        None
    }

    pub fn hurt(&mut self, dmg: i32, from_x: f32, from_z: f32) -> bool {
        if self.hurt_cd > 0.0 || self.hp <= 0 {
            return false;
        }
        self.hp -= dmg;
        self.eating_timer = 0.;
        self.hurt_cd = 0.35;
        self.flash = 1.0;
        let dx = self.x - from_x;
        let dz = self.z - from_z;
        let d = dx.hypot(dz).max(0.01);
        self.vx = dx / d * 6.0;
        self.vz = dz / d * 6.0;
        self.vy = self.vy.max(4.5);
        if !mob_spec(self.kind).hostile {
            // A courting animal still recoils, but resumes looking for its mate
            // after the hit instead of running an entire search radius away.
            self.flee_timer = if self.breeding.ready > 0. {
                self.hurt_cd
            } else {
                2.5
            };
            self.yaw = (-dx).atan2(-dz);
        }
        true
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ShornSheep {
    position: [f32; 3],
    hp: i32,
    ready_at: f64,
}

pub struct MobManager {
    pub mobs: Vec<Mob>,
    pub spawn_passive: bool,
    pub spawn_hostile: bool,
    /// Display name of the last offspring born during this update.
    pub newborn: Option<&'static str>,
    next_id: u64,
    rng_state: u32,
    spawn_timer: f32,
}

impl Default for MobManager {
    fn default() -> Self {
        Self::new(0x5a17_93c1)
    }
}

impl MobManager {
    pub fn new(seed: u32) -> Self {
        Self {
            mobs: Vec::new(),
            spawn_passive: true,
            spawn_hostile: false,
            newborn: None,
            next_id: 1,
            rng_state: seed.max(1),
            spawn_timer: 1.5,
        }
    }

    fn rand_f32(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        ((self.rng_state >> 8) as f32) / 16_777_216.0
    }

    pub fn spawn_mob(&mut self, kind: MobKind, x: f32, y: f32, z: f32) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let yaw = self.rand_f32() * std::f32::consts::TAU;
        self.mobs.push(Mob::new(id, kind, x, y, z, yaw));
        id
    }

    fn roll_partner(&mut self, slots: usize) -> Option<Partner> {
        if slots < 2 {
            return None;
        }
        let roll = self.rand_f32();
        if roll < PAIR_CHANCE * 0.5 {
            Some(Partner::Juvenile)
        } else if roll < PAIR_CHANCE {
            Some(Partner::Adult)
        } else {
            None
        }
    }

    fn spawn_wild(&mut self, kind: MobKind, juvenile: bool, x: f32, y: f32, z: f32) {
        self.spawn_mob(kind, x, y, z);
        if juvenile {
            let age = self.rand_f32() * JUVENILE_GROWTH_SECONDS * 0.5;
            self.mobs.last_mut().unwrap().make_juvenile(age);
        }
    }

    fn spawn_land_animals(
        &mut self,
        world: &World,
        (x, y, z): (i32, i32, i32),
        require_grass: bool,
        slots: usize,
    ) -> usize {
        let kind = PASSIVE_KINDS[(self.rand_f32() * PASSIVE_KINDS.len() as f32) as usize];
        self.spawn_mob(kind, x as f32 + 0.5, y as f32, z as f32 + 0.5);
        let Some(partner) = self.roll_partner(slots) else {
            return 1;
        };
        let juvenile = partner == Partner::Juvenile;
        let offsets = [(1, 1), (-1, 1), (-1, -1), (1, -1)];
        let start = (self.rand_f32() * offsets.len() as f32) as usize;
        for i in 0..offsets.len() {
            let (dx, dz) = offsets[(start + i) % offsets.len()];
            let Some(gy) = find_spawn_ground_y(world, x + dx, z + dz, require_grass) else {
                continue;
            };
            let (fx, fz) = ((x + dx) as f32 + 0.5, (z + dz) as f32 + 0.5);
            if (gy - y).abs() > 1 || self.mobs.iter().any(|m| (m.x - fx).hypot(m.z - fz) < 1.) {
                continue;
            }
            self.spawn_wild(kind, juvenile, fx, gy as f32, fz);
            return 2;
        }
        1
    }

    pub fn shorn_sheep(&self) -> Vec<ShornSheep> {
        self.mobs
            .iter()
            // Kept sheep already carry their wool timer in KeptAnimal.
            .filter(|m| !m.kept && m.kind == MobKind::Sheep && m.hp > 0)
            .filter_map(|m| {
                Some(ShornSheep {
                    position: [m.x, m.y, m.z],
                    hp: m.hp,
                    ready_at: m.wool_ready_at?,
                })
            })
            .collect()
    }

    pub fn restore_sheep(&mut self, sheep: &[ShornSheep], now: f64) {
        for saved in sheep {
            let [x, y, z] = saved.position;
            self.spawn_mob(MobKind::Sheep, x, y, z);
            let m = self.mobs.last_mut().unwrap();
            m.hp = saved.hp;
            m.wool_ready_at = (saved.ready_at > now).then_some(saved.ready_at);
        }
    }

    pub fn regrow_wool(&mut self, now: f64) {
        for m in &mut self.mobs {
            if m.wool_ready_at.is_some_and(|end| now >= end) {
                m.wool_ready_at = None;
            }
        }
    }

    pub fn shear(
        &mut self,
        world: &World,
        origin: [f32; 3],
        dir: [f32; 3],
        now: f64,
        day: f64,
    ) -> Option<([f32; 3], u32)> {
        let (index, distance) = self.raycast_distance(origin, dir, crate::player::REACH)?;
        let m = &mut self.mobs[index];
        if m.kind != MobKind::Sheep
            || m.is_juvenile()
            || m.hp <= 0
            || m.wool_ready_at.is_some_and(|end| now < end)
            || crate::player::raycast_block(world, origin, dir, distance).is_some()
        {
            return None;
        }
        m.wool_ready_at = Some(now + 3. * day);
        let pos = [m.x, m.y + 0.6, m.z];
        Some((pos, 2 + (self.rand_f32() * 4.) as u32))
    }

    pub fn initial_spawn(&mut self, world: &World, px: f32, pz: f32) {
        if !self.spawn_passive {
            return;
        }
        let target = initial_passive_count(world.terrain.config.fauna_density);
        let mut land_count = self
            .mobs
            .iter()
            .filter(|m| !m.kept && !m.kind.is_aquatic() && !mob_spec(m.kind).hostile)
            .count();
        let req_grass = world.terrain.config.planet_type == crate::planets::PlanetType::Life;
        for _ in 0..(target * 6) {
            if land_count >= target {
                break;
            }
            let ang = self.rand_f32() * std::f32::consts::TAU;
            let dist = 8.0 + self.rand_f32() * 32.0;
            let wx = (px + ang.cos() * dist).floor() as i32;
            let wz = (pz + ang.sin() * dist).floor() as i32;
            if let Some(gy) = find_spawn_ground_y(world, wx, wz, req_grass) {
                land_count +=
                    self.spawn_land_animals(world, (wx, gy, wz), req_grass, target - land_count);
            }
        }
        self.spawn_aquatic(world, px, world.terrain.config.sea_level as f32, pz, 8);
    }

    /// Updates all mobs, returning spawned item drops `(x, y, z, item_id, count)`.
    pub fn update(
        &mut self,
        world: &World,
        player: &mut PlayerState,
        is_night: bool,
        dt: f32,
    ) -> Vec<(f32, f32, f32, u16, u32)> {
        self.update_with_damage(world, player, is_night, dt, |_| {})
    }

    /// Report environmental damage once per mob per tick, before removing the dead.
    pub fn update_with_damage(
        &mut self,
        world: &World,
        player: &mut PlayerState,
        is_night: bool,
        dt: f32,
        mut on_damage: impl FnMut(&Mob),
    ) -> Vec<(f32, f32, f32, u16, u32)> {
        let dt = dt.clamp(0.0, 0.1);
        let mut new_drops = Vec::new();

        // Periodic spawning
        self.spawn_timer -= dt;
        if self.spawn_timer <= 0.0 {
            self.spawn_timer = 1.5;
            if self.spawn_passive {
                self.spawn_aquatic(world, player.x, player.y, player.z, 3);
            }
            let fd = world.terrain.config.fauna_density;
            let passives = self
                .mobs
                .iter()
                .filter(|m| !m.kept && !m.kind.is_aquatic() && !mob_spec(m.kind).hostile)
                .count();
            let hostiles = self
                .mobs
                .iter()
                .filter(|m| mob_spec(m.kind).hostile)
                .count();
            if is_night
                && self.spawn_hostile
                && hostiles < hostile_cap(fd)
                && self.rand_f32() < 0.65
            {
                for _ in 0..6 {
                    let ang = self.rand_f32() * std::f32::consts::TAU;
                    let dist = 16.0 + self.rand_f32() * 28.0;
                    let wx = (player.x + ang.cos() * dist).floor() as i32;
                    let wz = (player.z + ang.sin() * dist).floor() as i32;
                    if let Some(gy) = find_spawn_ground_y(world, wx, wz, false) {
                        self.spawn_mob(
                            MobKind::Zombie,
                            wx as f32 + 0.5,
                            gy as f32,
                            wz as f32 + 0.5,
                        );
                        break;
                    }
                }
            } else if !is_night
                && self.spawn_passive
                && passives < passive_cap(fd)
                && self.rand_f32() < 0.55
            {
                for _ in 0..8 {
                    let ang = self.rand_f32() * std::f32::consts::TAU;
                    let dist = 18.0 + self.rand_f32() * 30.0;
                    let wx = (player.x + ang.cos() * dist).floor() as i32;
                    let wz = (player.z + ang.sin() * dist).floor() as i32;
                    if let Some(gy) = find_spawn_ground_y(world, wx, wz, true) {
                        self.spawn_land_animals(
                            world,
                            (wx, gy, wz),
                            true,
                            passive_cap(fd) - passives,
                        );
                        break;
                    }
                }
            }
        }

        // Update each mob
        let mut i = 0;
        while i < self.mobs.len() {
            let r_egg = self.rand_f32();
            let r_ai = self.rand_f32();
            let r_yaw = self.rand_f32();
            let m = &mut self.mobs[i];
            m.breeding.tick(dt);

            // Despawn far mobs
            if (m.x - player.x).hypot(m.z - player.z) > 80.0 {
                if m.kept || m.wool_ready_at.is_some() {
                    i += 1;
                } else {
                    self.mobs.swap_remove(i);
                }
                continue;
            }
            // A saved enclosure may not be loaded yet on arrival.
            if m.kept && !m.loaded(world) {
                i += 1;
                continue;
            }

            m.hurt_cd = (m.hurt_cd - dt).max(0.0);
            m.flash = (m.flash - dt * 3.0).max(0.0);
            m.flee_timer = (m.flee_timer - dt).max(0.0);
            m.attack_cd = (m.attack_cd - dt).max(0.0);
            m.eating_timer = (m.eating_timer - dt).max(0.);
            let previous = [m.x, m.y, m.z];
            if m.hp > 0 && m.is_juvenile() {
                m.grow(world, dt);
            }

            let hp = m.hp;
            if m.kind.is_aquatic() {
                if m.hp > 0 && aquatic::update(m, world, dt, r_ai, r_yaw) {
                    new_drops.push((m.x, m.y + 0.1, m.z, item::TURTLE_EGG, 1));
                }
            } else {
                update_land(m, world, player, is_night, dt, r_ai, r_yaw);
                if let Some(egg_id) = m.tick_egg(dt, r_egg) {
                    new_drops.push((m.x, m.y + 0.2, m.z, egg_id, 1));
                }
            }
            m.separate_from_player(world, player, previous);
            if hp > 0 && m.hp < hp {
                on_damage(m);
            }
            if m.y < -10.0 || m.hp <= 0 {
                let dead = self.mobs.swap_remove(i);
                if dead.hp <= 0 {
                    for &(did, min_c, max_c) in dead.spec().drops {
                        if did == u16::from(block::WOOL) && dead.wool_ready_at.is_some() {
                            continue;
                        }
                        let span = max_c - min_c + 1;
                        let cnt = min_c + (self.rand_f32() * span as f32) as u32 % span;
                        if cnt > 0 {
                            new_drops.push((dead.x, dead.y + 0.4, dead.z, did, cnt));
                        }
                    }
                }
                continue;
            }
            i += 1;
        }

        self.update_breeding(world, player, dt);
        new_drops
    }

    /// Raycasts against all live mobs and returns index of closest hit within `max_dist`.
    pub fn raycast(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<usize> {
        self.raycast_distance(origin, dir, max_dist)
            .map(|(idx, _)| idx)
    }

    pub fn raycast_distance(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
    ) -> Option<(usize, f32)> {
        let mut best_idx = None;
        let mut best_t = max_dist;
        for (idx, m) in self.mobs.iter().enumerate() {
            let spec = m.spec();
            let hw = spec.width * 0.5;
            let beam = spec.half_beam();
            let (s, c) = if m.kind.is_aquatic() {
                m.yaw.sin_cos()
            } else {
                (0., 1.)
            };
            let local = |[x, y, z]: [f32; 3]| [c * x - s * z, y, s * x + c * z];
            if let Some(t) = ray_aabb(
                local([origin[0] - m.x, origin[1] - m.y, origin[2] - m.z]),
                local(dir),
                [-beam, 0., -hw],
                [beam, spec.height, hw],
            ) {
                if t >= 0.0 && t < best_t {
                    best_t = t;
                    best_idx = Some(idx);
                }
            }
        }
        best_idx.map(|idx| (idx, best_t))
    }
}

fn ray_aabb(o: [f32; 3], d: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0_f32;
    let mut tmax = f32::INFINITY;
    for i in 0..3 {
        if d[i].abs() < 1e-8 {
            if o[i] < bmin[i] || o[i] > bmax[i] {
                return None;
            }
        } else {
            let inv = 1.0 / d[i];
            let mut t1 = (bmin[i] - o[i]) * inv;
            let mut t2 = (bmax[i] - o[i]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

// Probe the leading edge, including the ground just below it. Thin boughs
// can be stepped onto from a hillside without ever triggering a wall hit.
fn tree_ahead(world: &World, m: &Mob, spec: &MobSpec, yaw: f32) -> bool {
    let r = spec.width * 0.5;
    let (s, c) = yaw.sin_cos();
    let (x, z) = (m.x - s * (r + 0.4), m.z - c * (r + 0.4));
    for side in [-r, 0., r] {
        let i = (x + c * side).floor() as i32;
        let k = (z - s * side).floor() as i32;
        for y in m.y.floor() as i32 - 1..(m.y + spec.height).ceil() as i32 {
            let id = world.get_block(i, y, k);
            // Walk normally on a player-built log floor.
            if is_leaves_block(id)
                || (is_log_block(id)
                    && (y >= m.y.floor() as i32 || world.tree_part((i, y, k)).is_some()))
            {
                return true;
            }
        }
    }
    false
}

fn steer_around(world: &World, m: &mut Mob, spec: &MobSpec, roll: f32) {
    let turn = if roll < 0.5 { -1. } else { 1. } * std::f32::consts::FRAC_PI_2;
    let r = spec.width * 0.5;
    for angle in [turn, -turn, std::f32::consts::PI] {
        let yaw = m.yaw + angle;
        let (x, z) = (m.x - yaw.sin() * 0.5, m.z - yaw.cos() * 0.5);
        if !tree_ahead(world, m, spec, yaw)
            && !aabb_blocked(world, x - r, m.y, z - r, x + r, m.y + spec.height, z + r)
        {
            m.yaw = yaw;
            m.ai_timer = m.ai_timer.max(0.8);
            break;
        }
    }
    (m.vx, m.vz) = (0., 0.);
}

fn update_land(
    m: &mut Mob,
    world: &World,
    player: &mut PlayerState,
    is_night: bool,
    dt: f32,
    r_ai: f32,
    r_yaw: f32,
) {
    let spec = m.spec();
    let hw = spec.width * 0.5;
    // AI direction
    let mut move_speed = 0.0_f32;
    let mut patrolling = false;
    if spec.hostile && player.mode == GameMode::Survival && player.hp > 0 {
        let dx = player.x - m.x;
        let dz = player.z - m.z;
        let dist = dx.hypot(dz);
        if dist < 18.0 {
            m.yaw = (-dx).atan2(-dz);
            if dist > 1.1 {
                move_speed = spec.speed;
            }
            if dist < 1.6 && (player.y - m.y).abs() < 2.0 && m.attack_cd <= 0.0 {
                m.attack_cd = 1.1;
                player.damage(3, false);
            }
        }
        // Daytime zombie sunburn
        if !is_night {
            let surf = world
                .terrain
                .raw_height_at(m.x.floor() as i32, m.z.floor() as i32)
                as f32;
            if m.y >= surf - 1.5 {
                m.burn_timer += dt;
                if m.burn_timer >= 1.0 {
                    m.burn_timer -= 1.0;
                    m.hp -= 4;
                    m.flash = 1.0;
                }
            }
        }
    } else if m.flee_timer > 0.0 {
        move_speed = spec.speed * 1.8;
    } else if m.breeding.paired() {
        move_speed = m.breeding.approach_speed;
    } else if m.eating_timer <= 0. && !m.breeding.waiting() {
        m.ai_timer -= dt;
        if m.ai_timer <= 0.0 {
            m.ai_walking = !m.ai_walking;
            if m.ai_walking {
                m.ai_timer = 1.5 + r_ai * 3.0;
                m.yaw = r_yaw * std::f32::consts::TAU;
            } else {
                m.ai_timer = 1.0 + r_ai * 3.0;
            }
        }
        if m.ai_walking {
            move_speed = spec.speed;
            patrolling = !spec.hostile;
            if patrolling && m.on_ground && tree_ahead(world, m, &spec, m.yaw) {
                steer_around(world, m, &spec, r_yaw);
            }
        }
    }

    let tvx = -m.yaw.sin() * move_speed;
    let tvz = -m.yaw.cos() * move_speed;
    let a = 1.0 - (-8.0 * dt).exp();
    m.vx += (tvx - m.vx) * a;
    m.vz += (tvz - m.vz) * a;

    let feet_b = world.get_block(
        m.x.floor() as i32,
        (m.y + 0.1).floor() as i32,
        m.z.floor() as i32,
    );
    if crate::block_ids::is_water(feet_b) {
        m.vy = (m.vy + 26.0 * dt).min(2.2);
        m.vx *= 0.9;
        m.vz *= 0.9;
    } else if feet_b == block::LAVA {
        m.vy = (m.vy + 18.0 * dt).clamp(-2.0, 1.6);
        m.vx *= 0.78;
        m.vz *= 0.78;
        m.lava_timer += dt;
        if m.lava_timer >= 0.5 {
            m.lava_timer -= 0.5;
            m.hp -= 4;
            m.flash = 1.0;
        }
    } else {
        let term = if spec.bird { -3.8 } else { -40.0 };
        m.vy = (m.vy - 30.0 * dt).max(term);
    }

    let mut hit_wall = false;
    let nx = m.x + m.vx * dt;
    if !aabb_blocked(
        world,
        nx - hw,
        m.y,
        m.z - hw,
        nx + hw,
        m.y + spec.height,
        m.z + hw,
    ) {
        m.x = nx;
    } else {
        m.vx = 0.0;
        hit_wall = true;
    }
    let nz = m.z + m.vz * dt;
    if !aabb_blocked(
        world,
        m.x - hw,
        m.y,
        nz - hw,
        m.x + hw,
        m.y + spec.height,
        nz + hw,
    ) {
        m.z = nz;
    } else {
        m.vz = 0.0;
        hit_wall = true;
    }
    if hit_wall
        && patrolling
        && m.on_ground
        && (tree_ahead(world, m, &spec, m.yaw)
            || aabb_blocked(
                world,
                nx.min(m.x) - hw,
                m.y + 1.,
                nz.min(m.z) - hw,
                nx.max(m.x) + hw,
                m.y + 1. + spec.height,
                nz.max(m.z) + hw,
            ))
    {
        steer_around(world, m, &spec, r_yaw);
    } else if hit_wall
        && (m.on_ground || crate::block_ids::is_water(feet_b) || feet_b == block::LAVA)
    {
        m.vy = if crate::block_ids::is_water(feet_b) {
            9.0
        } else if feet_b == block::LAVA {
            7.5
        } else {
            // Compensate for integrating gravity before displacement at low frame rates.
            8.2 + 15. * dt
        };
    }
    let ny = m.y + m.vy * dt;
    if !aabb_blocked(
        world,
        m.x - hw,
        ny,
        m.z - hw,
        m.x + hw,
        ny + spec.height,
        m.z + hw,
    ) {
        m.y = ny;
        m.on_ground = false;
    } else {
        if m.vy < 0.0 {
            m.on_ground = true;
        }
        m.vy = 0.0;
    }

    let spd = m.vx.hypot(m.vz);
    if spd > 0.1 {
        m.walk_phase += spd * dt * 4.0;
    }
}
