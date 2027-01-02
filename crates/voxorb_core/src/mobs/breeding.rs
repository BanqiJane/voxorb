//! A fed adult can seek a mate while full. A birth extends the time before
//! the next meal. Pair references are local to the current world.
use super::{aquatic, Mob, MobKind, MobManager, World};
use crate::block_ids::{block, is_water};
use crate::blocks::block_def;
use crate::player::{raycast_solid, GameMode, PlayerState, HALF_W};
use crate::shapes::{aabb_blocked, BlockAccess};
use serde::{Deserialize, Serialize};

const READY_SECONDS: f32 = 30.;
const SATIETY_SECONDS: f32 = 60.;
const COURTSHIP_SECONDS: f32 = 3.;
const SEARCH_RADIUS: f32 = 8.;
const PARENT_COOLDOWN_SECONDS: f32 = 300.;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Breeding {
    pub ready: f32,
    /// Seconds until the next hand feeding, independent of the mate search.
    pub cooldown: f32,
    #[serde(skip)]
    mate: Option<u64>,
    #[serde(skip)]
    elapsed: f32,
    #[serde(skip)]
    pub(super) approach_speed: f32,
    #[serde(skip)]
    pub(super) approach_vy: f32,
}

impl Breeding {
    pub fn paired(self) -> bool {
        self.mate.is_some()
    }

    pub fn needs_space(self) -> bool {
        self.elapsed >= COURTSHIP_SECONDS
    }

    pub(super) fn waiting(self) -> bool {
        // Give the player time to feed the second animal, especially in water.
        self.paired() || self.ready > READY_SECONDS - 5.
    }

    pub(super) fn start(&mut self) {
        self.ready = READY_SECONDS;
        self.cooldown = SATIETY_SECONDS;
    }

    pub(super) fn restored(mut self) -> Self {
        self.unpair();
        // Older saves only recorded a cooldown after a successful birth.
        if self.ready > 0. && self.cooldown == 0. {
            self.cooldown = SATIETY_SECONDS - READY_SECONDS + self.ready;
        }
        self
    }

    pub(crate) fn cancel(&mut self) {
        *self = Self {
            cooldown: self.cooldown,
            ..Self::default()
        };
    }

    pub(crate) fn tick(&mut self, dt: f32) {
        if self.cooldown > 0. {
            self.cooldown = (self.cooldown - dt).max(0.);
        }
        if self.ready > 0. {
            self.ready -= dt;
            if self.ready <= 0. {
                self.cancel();
            }
        }
    }

    fn unpair(&mut self) {
        self.mate = None;
        self.elapsed = 0.;
        self.approach_speed = 0.;
        self.approach_vy = 0.;
    }
}

impl Mob {
    pub(super) fn loaded(&self, world: &World) -> bool {
        let ((cx, cz), _, _) = World::chunk_of(self.x.floor() as i32, self.z.floor() as i32);
        world.chunks.contains_key(&world.chunk_key(cx, cz))
    }

    fn receptive(&self, world: &World, player: &PlayerState) -> bool {
        self.breeding.ready > 0.
            && self.hp > 0
            && !self.is_juvenile()
            && self.kind.food().is_some()
            && (self.x - player.x).hypot(self.z - player.z) <= 80.
            && self.loaded(world)
    }

    fn distance_to_mate(&self, other: &Mob, world: &World) -> Option<f32> {
        if self.kind != other.kind || self.id == other.id {
            return None;
        }
        let spec = self.spec();
        let delta = [other.x - self.x, other.y - self.y, other.z - self.z];
        let d = delta[0].hypot(delta[2]).hypot(delta[1]);
        // Allow a bonded pair to recover from knockback at the search boundary.
        let range = SEARCH_RADIUS + (spec.width - 2.).max(0.);
        let margin = if self.breeding.paired() { 2. } else { 0. };
        if d > range + margin {
            return None;
        }
        let origin = [self.x, self.y + spec.height * 0.5, self.z];
        if d > 0.001 && raycast_solid(world, origin, delta.map(|v| v / d), d).is_some() {
            return None;
        }
        Some(d)
    }
}

impl MobManager {
    pub(super) fn update_breeding(&mut self, world: &World, player: &PlayerState, dt: f32) {
        self.newborn = None;
        for i in 0..self.mobs.len() {
            let a = &self.mobs[i];
            if !a.receptive(world, player) {
                continue;
            }
            // Keep established pairs by ID even when removal swaps vector slots.
            let (j, separation) = if let Some(id) = a.breeding.mate {
                let mate = self.mobs.iter().enumerate().find(|(_, b)| {
                    b.id == id && b.breeding.mate == Some(a.id) && b.receptive(world, player)
                });
                let Some((j, b)) = mate else {
                    self.mobs[i].breeding.unpair();
                    continue;
                };
                if j < i {
                    continue;
                }
                // Keep the pair and its progress through a brief knockback.
                if a.flee_timer > 0. || b.flee_timer > 0. {
                    continue;
                }
                let Some(d) = a.distance_to_mate(b, world) else {
                    self.mobs[i].breeding.unpair();
                    self.mobs[j].breeding.unpair();
                    continue;
                };
                (j, d)
            } else {
                if a.flee_timer > 0. {
                    continue;
                }
                let nearest = self
                    .mobs
                    .iter()
                    .enumerate()
                    .skip(i + 1)
                    .filter(|(_, b)| {
                        !b.breeding.paired() && b.flee_timer <= 0. && b.receptive(world, player)
                    })
                    .filter_map(|(j, b)| a.distance_to_mate(b, world).map(|d| (j, d)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let Some(pair) = nearest else { continue };
                pair
            };
            let b = &self.mobs[j];
            let kind = a.kind;
            let (dx, dz) = (b.x - a.x, b.z - a.z);
            let distance = dx.hypot(dz);
            // Land models extend forward beyond their square collision footprint.
            let width = a.spec().width;
            let courtship_radius = (width + 1.).max(3.);
            let close = separation <= courtship_radius;
            let target = if kind == MobKind::Frog {
                courtship_radius
            } else if kind.is_aquatic() {
                (width + 0.4).max(2.)
            } else {
                2.6 * width
            };
            let speed = ((distance - target) * 2.).clamp(0., 1.);
            let rise = if close || !kind.is_aquatic() {
                0.
            } else {
                (b.y - a.y).clamp(-0.82, 0.82)
            };
            let previous = a.breeding.elapsed;
            let elapsed = if close { previous + dt } else { previous };
            for (index, other) in [(i, j), (j, i)] {
                let id = self.mobs[other].id;
                let m = &mut self.mobs[index];
                if !m.breeding.paired() {
                    // Both parents cover about a block per second. Allow the
                    // walk after a late second meal, bounded by satiety.
                    let travel = (separation - courtship_radius).max(0.) * 0.5;
                    m.breeding.ready = m
                        .breeding
                        .ready
                        .max(COURTSHIP_SECONDS + travel + 1.)
                        .min(m.breeding.cooldown);
                    m.breeding.mate = Some(id);
                }
                m.breeding.elapsed = elapsed;
                m.breeding.approach_speed = speed;
                m.breeding.approach_vy = if index == i { rise } else { -rise };
                if distance > 0.01 {
                    m.yaw = if index == i {
                        (-dx).atan2(-dz)
                    } else {
                        dx.atan2(dz)
                    };
                }
            }
            // Retry a cramped pen at half-second intervals while the pair is ready.
            if elapsed < COURTSHIP_SECONDS || (elapsed * 2.).floor() == (previous * 2.).floor() {
                continue;
            }
            let Some([x, y, z]) = self.birth_position(world, player, &self.mobs[i], &self.mobs[j])
            else {
                continue;
            };
            for index in [i, j] {
                self.mobs[index].breeding = Breeding {
                    cooldown: PARENT_COOLDOWN_SECONDS,
                    ..Default::default()
                };
            }
            self.spawn_mob(kind, x, y, z);
            let child = self.mobs.last_mut().unwrap();
            child.make_juvenile(0.);
            child.kept = true;
            if !kind.is_aquatic() {
                child.yaw = (x - player.x).atan2(z - player.z);
            }
            self.newborn = Some(child.spec().name);
        }
    }

    fn birth_position(
        &self,
        world: &World,
        player: &PlayerState,
        a: &Mob,
        b: &Mob,
    ) -> Option<[f32; 3]> {
        let adult = a.spec();
        let child = a.kind.stage_spec(true);
        let r = child.width * 0.5;
        let gap = r + adult.width * 0.5 + 0.15;
        let (cx, cy, cz) = ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5, (a.z + b.z) * 0.5);
        // Prefer the near side of the pair, where the player can see the young.
        // Search locally so a roof cannot relocate the baby out of its pen.
        let mut angle = (b.z - a.z).atan2(b.x - a.x) + std::f32::consts::FRAC_PI_2;
        if angle.cos() * (player.x - cx) + angle.sin() * (player.z - cz) < 0. {
            angle += std::f32::consts::PI;
        }
        for step in 0..=8 {
            let angle = angle + step as f32 * std::f32::consts::FRAC_PI_4;
            let radius = if step == 8 { 0. } else { gap.max(1.) };
            let x = cx + radius * angle.cos();
            let z = cz + radius * angle.sin();
            let (bx, bz) = (x.floor() as i32, z.floor() as i32);
            for dy in [0., -1., 1.] {
                let y = if child.kind.is_aquatic() {
                    let y = cy + dy;
                    let y = if child.kind == MobKind::Tadpole {
                        y.floor() + 0.45
                    } else {
                        y
                    };
                    if !aquatic::fits(world, &child, x, y, z) {
                        continue;
                    }
                    y
                } else {
                    let y = cy.floor() + dy;
                    let feet = world.get_block(bx, y as i32, bz);
                    if !block_def(world.get_block(bx, y as i32 - 1, bz)).solid
                        || is_water(feet)
                        || feet == block::LAVA
                        || aabb_blocked(world, x - r, y, z - r, x + r, y + child.height, z + r)
                    {
                        continue;
                    }
                    y
                };
                let delta = [
                    x - cx,
                    y + child.height * 0.5 - cy - adult.height * 0.5,
                    z - cz,
                ];
                let d = delta[0].hypot(delta[1]).hypot(delta[2]);
                if d > 0.001
                    && raycast_solid(
                        world,
                        [cx, cy + adult.height * 0.5, cz],
                        delta.map(|v| v / d),
                        d,
                    )
                    .is_some()
                {
                    continue;
                }
                if player.mode != GameMode::Spectator
                    && y < player.y + player.height()
                    && y + child.height > player.y
                    && (x - player.x).abs() < r + HALF_W
                    && (z - player.z).abs() < r + HALF_W
                {
                    continue;
                }
                if !self.mobs.iter().any(|m| {
                    let spec = m.spec();
                    y < m.y + spec.height
                        && y + child.height > m.y
                        && (x - m.x).hypot(z - m.z) < r + spec.width * 0.5
                }) {
                    return Some([x, y, z]);
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeptAnimal {
    kind: MobKind,
    position: [f32; 3],
    hp: i32,
    juvenile_age: Option<f32>,
    wool_ready_at: Option<f64>,
    egg_timer: f32,
    breeding: Breeding,
}

impl MobManager {
    pub fn kept_animals(&self) -> Vec<KeptAnimal> {
        // Bucket fish have their own per-planet record.
        self.mobs
            .iter()
            .filter(|m| m.kept && m.hp > 0 && !matches!(m.kind, MobKind::Fish(_)))
            .map(|m| KeptAnimal {
                kind: m.kind,
                position: [m.x, m.y, m.z],
                hp: m.hp,
                juvenile_age: m.juvenile_age,
                wool_ready_at: m.wool_ready_at,
                egg_timer: m.egg_timer,
                breeding: m.breeding,
            })
            .collect()
    }

    pub fn restore_animals(&mut self, saved: &[KeptAnimal]) {
        for animal in saved {
            let [x, y, z] = animal.position;
            self.spawn_mob(animal.kind, x, y, z);
            let m = self.mobs.last_mut().unwrap();
            m.kept = true;
            m.hp = animal.hp;
            m.juvenile_age = animal.juvenile_age;
            m.wool_ready_at = animal.wool_ready_at;
            m.egg_timer = animal.egg_timer;
            m.breeding = animal.breeding.restored();
        }
    }
}
