//! A turtle follows a clear strip of surface water to dry sand, nests and retraces it.
use super::{block, is_water, turn, BlockAccess, Mob, World};

#[derive(Debug, Clone, Copy)]
enum Stage {
    Rise,
    Approach,
    Climb,
    Nest,
    Return,
    Dive,
}

#[derive(Debug, Clone)]
pub(super) struct Beach {
    sand: (i32, i32, i32),
    step: (i32, i32),
    stage: Stage,
}

fn clear(world: &World, x: i32, y: i32, z: i32) -> bool {
    world.get_block(x, y, z) == block::AIR && world.get_block(x, y + 1, z) == block::AIR
}

impl Beach {
    pub fn find(m: &Mob, world: &World) -> Option<Self> {
        let sea = world.terrain.config.sea_level;
        let (x, z) = (m.x.floor() as i32, m.z.floor() as i32);
        if !(m.y.floor() as i32..=sea).all(|y| is_water(world.get_block(x, y, z)))
            || !clear(world, x, sea + 1, z)
        {
            return None;
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for i in 1..=14 {
                let (u, v) = (x + dx * i, z + dz * i);
                if is_water(world.get_block(u, sea, v)) && clear(world, u, sea + 1, v) {
                    continue;
                }
                for y in sea..=sea + 1 {
                    if world.get_block(u, y, v) == block::SAND && clear(world, u, y + 1, v) {
                        return Some(Self {
                            sand: (u, y, v),
                            step: (dx, dz),
                            stage: Stage::Rise,
                        });
                    }
                }
                break;
            }
        }
        None
    }

    pub fn step(mut self, m: &mut Mob, world: &World, dt: f32) -> bool {
        let sea = world.terrain.config.sea_level;
        let (x, y, z) = self.sand;
        let (dx, dz) = self.step;
        let (u, v) = (x - dx, z - dz);
        let sand = (x as f32 + 0.5, z as f32 + 0.5);
        let sea_edge = (u as f32 + 0.5, v as f32 + 0.5);
        let shore_y = (y + 1) as f32;
        let surface = sea as f32 + 0.54;
        let valid = world.get_block(x, y, z) == block::SAND && clear(world, x, y + 1, z);
        if !valid {
            if matches!(self.stage, Stage::Rise | Stage::Approach) {
                return false;
            }
            if !matches!(self.stage, Stage::Dive) {
                self.stage = Stage::Return;
            }
        }

        let mut laid = false;
        let mut done = false;
        m.on_ground = false;
        (m.vx, m.vy, m.vz) = (0., 0., 0.);
        match self.stage {
            Stage::Rise => {
                if level(m, surface, dt) {
                    self.stage = Stage::Approach;
                }
            }
            Stage::Approach => {
                let i = m.x.floor() as i32;
                let k = m.z.floor() as i32;
                if !is_water(world.get_block(i, sea, k)) || !clear(world, i, sea + 1, k) {
                    return false;
                }
                if crawl(m, sea_edge, 1.24, dt) {
                    self.stage = Stage::Climb;
                }
            }
            Stage::Climb => {
                if level(m, shore_y, dt) && crawl(m, sand, 0.61, dt) {
                    self.stage = Stage::Nest;
                    m.egg_timer = 3.;
                }
            }
            Stage::Nest => {
                m.on_ground = true;
                if m.egg_timer <= 0. {
                    laid = true;
                    m.egg_timer = 90.;
                    self.stage = Stage::Return;
                }
            }
            Stage::Return => {
                if crawl(m, sea_edge, 0.72, dt) {
                    self.stage = Stage::Dive;
                }
            }
            Stage::Dive => {
                if level(m, sea as f32 + 0.15, dt) {
                    m.swim.level = m.y;
                    m.ai_timer = 2.;
                    done = true;
                }
            }
        }
        m.walk_phase += dt * if m.on_ground { 1.6 } else { 3.8 };
        if !done {
            m.swim.beach = Some(self);
        }
        laid
    }
}

fn level(m: &mut Mob, target: f32, dt: f32) -> bool {
    let dy = target - m.y;
    m.vy = if dy.abs() <= 1.25 * dt {
        0.
    } else {
        dy.signum() * 1.25
    };
    m.y += dy.clamp(-1.25 * dt, 1.25 * dt);
    dy.abs() <= 1.25 * dt
}

fn crawl(m: &mut Mob, (x, z): (f32, f32), speed: f32, dt: f32) -> bool {
    let (dx, dz) = (x - m.x, z - m.z);
    let dist = dx.hypot(dz);
    if dist <= speed * dt {
        (m.x, m.z) = (x, z);
        return true;
    }
    m.swim.heading = (-dx).atan2(-dz);
    turn(m, dt);
    m.vx = dx * speed / dist;
    m.vz = dz * speed / dist;
    (m.x, m.z) = m.swim.advance(m.x, m.z, dt * m.vx, dt * m.vz);
    false
}
