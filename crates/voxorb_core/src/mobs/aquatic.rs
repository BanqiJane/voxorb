//! Aquatic populations use loaded source water, independently of land animal caps.
use super::{Mob, MobKind, MobManager, MobSpec, Partner};
use crate::block_ids::{block, is_water, item};
use crate::planets::{ClimateZone, PlanetType, WaterBody};
use crate::shapes::BlockAccess;
use crate::water::fluid_top_height;
use crate::world::World;
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FishSpecies {
    Arowana,
    Discus,
    Carp,
    Perch,
    Grayling,
    Char,
    Clownfish,
    Tang,
    Mackerel,
    SeaBass,
    Cod,
    Herring,
}

impl FishSpecies {
    // Append only. The order also identifies the species in a saved fish bucket.
    pub const ALL: [Self; 12] = [
        Self::Arowana,
        Self::Discus,
        Self::Carp,
        Self::Perch,
        Self::Grayling,
        Self::Char,
        Self::Clownfish,
        Self::Tang,
        Self::Mackerel,
        Self::SeaBass,
        Self::Cod,
        Self::Herring,
    ];

    pub fn bucket(self) -> u16 {
        item::FISH_BUCKET_FIRST + self as u16
    }

    pub fn from_bucket(id: u16) -> Option<Self> {
        Self::ALL
            .get(id.checked_sub(item::FISH_BUCKET_FIRST)? as usize)
            .copied()
    }

    pub fn native(body: WaterBody, climate: ClimateZone) -> [Self; 2] {
        use ClimateZone::*;
        use FishSpecies::*;
        match (body, climate) {
            (WaterBody::Fresh, Tropical) => [Arowana, Discus],
            (WaterBody::Fresh, Temperate) => [Carp, Perch],
            (WaterBody::Fresh, Frigid) => [Grayling, Char],
            (WaterBody::Marine, Tropical) => [Clownfish, Tang],
            (WaterBody::Marine, Temperate) => [Mackerel, SeaBass],
            (WaterBody::Marine, Frigid) => [Cod, Herring],
        }
    }
}

pub(super) fn spec(kind: MobKind) -> MobSpec {
    use MobKind::*;
    let (name, color, hp, speed, width, height) = match kind {
        Fish(fish) => {
            use FishSpecies::*;
            let (name, color, size) = match fish {
                Arowana => ("金龙鱼", [231, 155, 56], 0.86),
                Discus => ("七彩神仙鱼", [61, 204, 188], 0.57),
                Carp => ("鲤鱼", [207, 146, 74], 0.84),
                Perch => ("河鲈", [130, 170, 79], 0.72),
                Grayling => ("茴鱼", [117, 146, 192], 0.73),
                Char => ("北极红点鲑", [76, 137, 147], 0.85),
                Clownfish => ("小丑鱼", [251, 115, 29], 0.50),
                Tang => ("蓝倒吊", [43, 116, 242], 0.66),
                Mackerel => ("鲭鱼", [55, 143, 164], 0.83),
                SeaBass => ("海鲈", [131, 162, 146], 0.86),
                Cod => ("鳕鱼", [171, 159, 122], 0.88),
                Herring => ("鲱鱼", [132, 174, 215], 0.67),
            };
            (
                name,
                color,
                3,
                0.8 + size,
                size,
                size * if matches!(fish, Discus | Tang) {
                    0.82
                } else {
                    0.53
                },
            )
        }
        Squid => ("乌贼", [140, 86, 162], 7, 1.15, 1.45, 0.72),
        SeaTurtle => ("海龟", [78, 165, 99], 14, 1.1, 1.15, 0.51),
        Dolphin => ("海豚", [91, 159, 202], 18, 3.3, 2.42, 1.03),
        Whale => ("鲸鱼", [61, 99, 147], 64, 1.65, 6.8, 2.45),
        Frog => ("青蛙", [110, 184, 65], 5, 3.0, 0.54, 0.39),
        Tadpole => ("蝌蚪", [56, 51, 47], 2, 0.85, 0.36, 0.15),
        _ => unreachable!(),
    };
    MobSpec {
        kind,
        name,
        hp,
        speed,
        width,
        height,
        color,
        bird: false,
        hostile: false,
        egg_item: None,
        drops: match kind {
            Fish(_) => &[(item::FISH, 1, 1)],
            Squid => &[(item::INK_SAC, 1, 3)],
            _ => &[],
        },
    }
}

// Check the entire conservative swimming volume, including the tail during a turn.
// Unloaded chunks read as air, so swimmers cannot cross a missing chunk or a bank.
pub(super) fn fits(world: &World, spec: &MobSpec, x: f32, y: f32, z: f32) -> bool {
    // Turtles can fold their flippers to navigate a one-block channel.
    let r = if spec.kind == MobKind::SeaTurtle {
        (spec.width * 0.5).min(0.44)
    } else {
        spec.width * 0.5
    };
    let span = |lo: f32, hi: f32| lo.floor() as i32..=hi.floor() as i32;
    for j in span(y, y + spec.height) {
        for k in span(z - r, z + r) {
            for i in span(x - r, x + r) {
                if !is_water(world.get_block(i, j, k)) {
                    return false;
                }
                if matches!(spec.kind, MobKind::Fish(_) | MobKind::Tadpole)
                    && !is_water(world.get_block(i, j + 1, k))
                    && y + spec.height
                        > j as f32 + fluid_top_height(block::WATER, world.get_meta(i, j, k), false)
                {
                    return false;
                }
            }
        }
    }
    true
}

pub(super) fn fit_adult(m: &mut Mob, world: &World, adult: &MobSpec) -> bool {
    if fits(world, adult, m.x, m.y, m.z) {
        return true;
    }
    // A fish in a one-block pond may swim along the wall indefinitely.
    // Centre it in that same water cell when it outgrows the space at the edge.
    if matches!(m.kind, MobKind::Fish(_)) {
        let x = m.x.floor() + 0.5;
        let z = m.z.floor() + 0.5;
        let y = m.y.floor() + (fluid_top_height(block::WATER, 0, false) - adult.height) * 0.5;
        if fits(world, adult, x, y, z) {
            (m.x, m.y, m.z) = (x, y, z);
            return true;
        }
    }
    false
}

fn suitable_depth(kind: MobKind, depth: i32) -> bool {
    match kind {
        MobKind::Whale => depth >= 14,
        MobKind::SeaTurtle => (2..=13).contains(&depth),
        MobKind::Dolphin => depth >= 5,
        MobKind::Squid => depth >= 4,
        _ => true,
    }
}

impl MobManager {
    pub(super) fn spawn_aquatic(
        &mut self,
        world: &World,
        px: f32,
        py: f32,
        pz: f32,
        groups: usize,
    ) {
        if !world.terrain.has_aquatic_life {
            return;
        }
        let cfg = &world.terrain.config;
        let density = if cfg.planet_type == PlanetType::Ocean {
            cfg.richness.fauna_density()
        } else {
            cfg.fauna_density
        };
        let cap = (density * 27.).round() as usize;
        let mut count = self
            .mobs
            .iter()
            .filter(|m| m.kind.is_aquatic() && !m.kept)
            .count();
        let mut schools = 0;
        for _ in 0..groups * 8 {
            if count >= cap || schools >= groups {
                break;
            }
            let angle = self.rand_f32() * 2. * PI;
            let distance = 6. + self.rand_f32() * 27.;
            let x = (px + distance * angle.cos()).floor() as i32;
            let z = (pz + distance * angle.sin()).floor() as i32;
            let col = world.terrain.column_at(x, z);
            let Some(body) = col.water_body() else {
                continue;
            };
            let depth = col.under_water_depth;
            let pool = col.is_swamp_pool();
            let (bottom, top) = col.water_bounds();
            if !is_water(world.get_block(x, top, z)) || world.get_meta(x, top, z) != 0 {
                continue;
            }
            let roll = self.rand_f32();
            let warm = col.climate != ClimateZone::Frigid;
            let kind = match body {
                WaterBody::Fresh if pool && roll < 0.40 => MobKind::Frog,
                WaterBody::Fresh if pool => MobKind::Tadpole,
                WaterBody::Marine
                    if suitable_depth(MobKind::Whale, depth)
                        && roll < 0.10
                        && !self.mobs.iter().any(|m| m.kind == MobKind::Whale) =>
                {
                    MobKind::Whale
                }
                WaterBody::Marine
                    if warm && suitable_depth(MobKind::SeaTurtle, depth) && roll < 0.18 =>
                {
                    MobKind::SeaTurtle
                }
                WaterBody::Marine
                    if warm && suitable_depth(MobKind::Dolphin, depth) && roll < 0.30 =>
                {
                    MobKind::Dolphin
                }
                WaterBody::Marine if suitable_depth(MobKind::Squid, depth) && roll < 0.42 => {
                    MobKind::Squid
                }
                _ => MobKind::Fish(
                    FishSpecies::native(body, col.climate)[(self.rand_f32() * 2.) as usize],
                ),
            };
            let spec = spec(kind);
            let hi = top as f32 + 0.77 - spec.height;
            let lo = bottom as f32 + 0.12;
            let preferred = match kind {
                MobKind::Frog | MobKind::Tadpole => hi,
                MobKind::SeaTurtle | MobKind::Dolphin => hi - self.rand_f32() * 2.,
                MobKind::Whale => hi - 1. - self.rand_f32() * 5.,
                _ if self.rand_f32() < 0.7 => py.min(hi) + self.rand_f32() * 8. - 5.,
                _ => lo + self.rand_f32() * (hi - lo),
            };
            let y = preferred.clamp(lo, hi);
            // A pair replaces a normal spawn event, including a fish school.
            // Wild tadpole groups are already juveniles and stay together.
            let partner = if kind == MobKind::Tadpole {
                None
            } else {
                self.roll_partner(cap - count)
            };
            let members = match kind {
                _ if partner.is_some() => 2,
                MobKind::Fish(_) => 3 + (self.rand_f32() * 3.) as usize,
                MobKind::Tadpole => 3,
                _ => 1,
            };
            let before = count;
            let offsets = if partner.is_some() {
                // Allow room for both turning circles, even for a pair of whales.
                let d = spec.width.ceil() as i32;
                [(0, 0), (d, 0), (-d, 0), (0, d), (0, -d)]
            } else {
                [(0, 0), (1, 1), (-1, -1), (0, 2), (-2, 0)]
            };
            let attempts = if partner.is_some() {
                offsets.len()
            } else {
                members.min(cap - count)
            };
            for (dx, dz) in offsets.into_iter().take(attempts) {
                if count >= cap || count - before >= members {
                    break;
                }
                let (i, k) = (x + dx, z + dz);
                let neighbor = if dx != 0 || dz != 0 {
                    if partner.is_some() && count == before {
                        break; // The adult could not spawn. Never leave a lone juvenile.
                    }
                    let neighbor = world.terrain.column_at(i, k);
                    if neighbor.water_body() != Some(body)
                        || neighbor.climate != col.climate
                        || neighbor.is_swamp_pool() != pool
                        || !suitable_depth(kind, neighbor.under_water_depth)
                    {
                        continue;
                    }
                    neighbor
                } else {
                    col
                };
                let juvenile = kind == MobKind::Tadpole
                    || (count > before && partner == Some(Partner::Juvenile));
                let member = kind.stage_spec(juvenile);
                let (bottom, top) = neighbor.water_bounds();
                let lo = bottom as f32 + 0.12;
                let hi = top as f32 + 0.77 - member.height;
                if hi < lo
                    || !is_water(world.get_block(i, top, k))
                    || world.get_meta(i, top, k) != 0
                {
                    continue;
                }
                let (fx, fz) = (i as f32 + 0.5, k as f32 + 0.5);
                let fy = (y + self.rand_f32() * 0.48 - 0.24).clamp(lo, hi);
                if partner.is_some()
                    && count > before
                    && self.mobs.iter().any(|m| {
                        let other = m.spec();
                        m.y < fy + member.height
                            && fy < m.y + other.height
                            && (m.x - fx).hypot(m.z - fz) < (member.width + other.width) * 0.5
                    })
                {
                    continue;
                }
                if neighbor.under_water_depth == 1
                    && ((pool && crate::blocks::block_def(world.get_block(i, top + 1, k)).solid)
                        || self.mobs.iter().any(|m| (m.x - fx).hypot(m.z - fz) < 0.6))
                {
                    continue;
                }
                if !fits(world, &member, fx, fy, fz) {
                    continue;
                }
                self.spawn_wild(kind, juvenile, fx, fy, fz);
                let yaw = angle + self.rand_f32() * 0.46;
                let m = self.mobs.last_mut().unwrap();
                m.yaw = yaw;
                m.swim.heading = yaw;
                m.egg_timer += (m.id % 8) as f32;
                count += 1;
            }
            schools += usize::from(count > before);
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Swim {
    heading: f32,
    level: f32,
    beach: Option<Beach>,
    residual: [f32; 2],
}

impl Swim {
    pub fn new(heading: f32, level: f32) -> Self {
        Self {
            heading,
            level,
            beach: None,
            residual: [0.; 2],
        }
    }

    // On large planets one frame of movement can be below the resolution of
    // a world-space f32. Carry the rounding remainder into the next frame.
    fn advance(&mut self, x: f32, z: f32, dx: f32, dz: f32) -> (f32, f32) {
        let dx = dx + self.residual[0];
        let dz = dz + self.residual[1];
        let (nx, nz) = (x + dx, z + dz);
        self.residual = [dx - (nx - x), dz - (nz - z)];
        (nx, nz)
    }
}

fn turn(m: &mut Mob, dt: f32) {
    let delta = m.swim.heading - m.yaw;
    let limit = if m.kind == MobKind::Whale { 0.6 } else { 3.2 } * dt;
    m.yaw += delta.sin().atan2(delta.cos()).clamp(-limit, limit);
}

/// Returns true on the single frame on which a turtle finishes its nest.
pub(super) fn update(m: &mut Mob, world: &World, dt: f32, r: f32, yaw: f32) -> bool {
    if m.kind == MobKind::Frog {
        frog::update(m, world, dt, r, yaw);
        return false;
    }
    if m.breeding.waiting() && m.flee_timer <= 0. {
        let speed = m.breeding.approach_speed;
        m.vx = -m.yaw.sin() * speed;
        m.vz = -m.yaw.cos() * speed;
        m.vy = m.breeding.approach_vy;
        m.swim.heading = m.yaw;
        if speed > 0. || m.vy != 0. {
            let spec = m.spec();
            let (nx, nz) = m.swim.advance(m.x, m.z, m.vx * dt, m.vz * dt);
            if fits(world, &spec, nx, m.y, nz) {
                (m.x, m.z) = (nx, nz);
            }
            let ny = m.y + m.vy * dt;
            if fits(world, &spec, m.x, ny, m.z) {
                m.y = ny;
            }
        }
        m.walk_phase += dt * (1.5 + 4. * speed);
        return false;
    }
    if m.kind == MobKind::SeaTurtle && !m.is_juvenile() {
        m.egg_timer -= dt;
        if m.egg_timer <= 0. && m.swim.beach.is_none() {
            m.egg_timer = 5.;
            m.swim.beach = Beach::find(m, world);
        }
        if let Some(beach) = m.swim.beach.take() {
            return beach.step(m, world, dt);
        }
    }
    let spec = m.spec();
    m.ai_timer -= dt;
    if m.ai_timer <= 0. {
        m.ai_timer = 1.2 + r * 2.8;
        m.swim.heading = m.yaw + (yaw - 0.5) * 2.6;
        m.swim.level = if m.kind == MobKind::Tadpole {
            m.y.floor() + 0.24 + r * 0.44
        } else {
            m.y + (r - 0.48) * 3.5
        };
    }
    if m.flee_timer > 0. {
        m.swim.heading = m.yaw;
    }
    turn(m, dt);
    let speed = spec.speed
        * if m.flee_timer > 0. {
            1.7
        } else {
            0.87 + 0.13 * m.walk_phase.cos()
        };
    m.vx = -m.yaw.sin() * speed;
    m.vz = -m.yaw.cos() * speed;
    m.vy = (m.swim.level - m.y).clamp(-0.82, 0.82);
    let (nx, nz) = m.swim.advance(m.x, m.z, m.vx * dt, m.vz * dt);
    let ny = m.y + dt * m.vy;
    let new_column = nx.floor() != m.x.floor() || nz.floor() != m.z.floor();
    // At an estuary both sides are physically water. Keep each school in its
    // native habitat, sampling terrain only when its centre changes columns.
    let native = |fish: FishSpecies| {
        let col = world
            .terrain
            .column_at(nx.floor() as i32, nz.floor() as i32);
        col.water_body()
            .is_some_and(|body| FishSpecies::native(body, col.climate).contains(&fish))
    };
    if fits(world, &spec, nx, m.y, nz)
        && !(new_column && !m.kept && matches!(m.kind, MobKind::Fish(f) if !native(f)))
    {
        m.x = nx;
        m.z = nz;
    } else {
        m.vx = 0.;
        m.vz = 0.;
        m.flee_timer = 0.;
        if (m.swim.heading - m.yaw).abs() < 0.2 {
            m.swim.heading = m.yaw + (1.6 + r * 1.45) * if yaw < 0.5 { -1. } else { 1. };
            m.ai_timer = 2.6;
        }
    }
    if fits(world, &spec, m.x, ny, m.z) {
        m.y = ny;
    } else {
        m.swim.level = m.y - m.vy;
        m.vy = 0.;
    }
    m.walk_phase += dt
        * match m.kind {
            MobKind::Whale => 1.5,
            MobKind::Squid | MobKind::SeaTurtle => 3.1,
            MobKind::Dolphin => 4.2,
            MobKind::Tadpole => 12.,
            _ => 5. + speed * 1.65,
        };
    false
}

mod beach;
mod bucket;
mod frog;
use beach::Beach;
pub use bucket::KeptFish;
pub(super) use frog::grow as grow_tadpole;
