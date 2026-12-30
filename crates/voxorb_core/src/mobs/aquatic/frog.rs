//! Tadpoles share the swimmers' steering. Adults float at the surface and
//! jump in short arcs that can clear the lip of a shallow pool.
use super::{block, is_water, spec, BlockAccess, Mob, MobKind, World};
use crate::mobs::TADPOLE_GROWTH_SECONDS;
use crate::shapes::aabb_blocked;
use crate::water::fluid_top_height;

pub(super) fn grow(m: &mut Mob, world: &World, dt: f32) {
    let (x, y, z) = (m.x.floor(), m.y.floor(), m.z.floor());
    if !is_water(world.get_block(x as i32, y as i32, z as i32)) {
        return;
    }
    m.swim.tadpole_age += dt;
    if m.swim.tadpole_age < TADPOLE_GROWTH_SECONDS {
        return;
    }
    // A tadpole can nestle closer to a bank than the adult's shoulders allow.
    let adult = spec(MobKind::Frog);
    let r = adult.width * 0.5;
    let nx = m.x.clamp(x + r, x + 1. - r);
    let nz = m.z.clamp(z + r, z + 1. - r);
    if aabb_blocked(
        world,
        nx - r,
        m.y,
        nz - r,
        nx + r,
        m.y + adult.height,
        nz + r,
    ) {
        return;
    }
    m.kind = adult.kind;
    m.hp = adult.hp;
    (m.x, m.z) = (nx, nz);
    (m.vx, m.vy, m.vz) = (0., 0., 0.);
    m.ai_timer = 0.6;
    m.walk_phase = 0.;
}

pub(super) fn update(m: &mut Mob, world: &World, dt: f32, roll: f32, yaw: f32) {
    let frog = spec(MobKind::Frog);
    let r = frog.width * 0.5;
    let blocked = |x, y, z| aabb_blocked(world, x - r, y, z - r, x + r, y + frog.height, z + r);
    // Substep fast jumps so a low frame rate cannot skip a bank or the water.
    let steps = (dt * 60.).ceil().max(1.) as usize;
    let step = dt / steps as f32;
    for _ in 0..steps {
        let (x, y, z) = (m.x.floor() as i32, m.y.floor() as i32, m.z.floor() as i32);
        let wet = is_water(world.get_block(x, y, z));
        let surface = if wet && world.get_block(x, y + 1, z) == block::LOTUS_LEAF {
            y as f32 + 0.90
        } else {
            y as f32 + fluid_top_height(block::WATER, world.get_meta(x, y, z), false) - 0.16
        };
        let swimming = wet && m.y <= surface + 0.03 && m.vy <= 1.5;
        if swimming || m.on_ground {
            m.ai_timer -= step;
            if m.ai_timer <= 0. || m.flee_timer > 0. {
                if m.flee_timer <= 0. {
                    m.yaw = yaw * std::f32::consts::TAU;
                }
                m.ai_timer = 0.7 + roll * 2.;
                m.vy = 5.7 + roll * 1.7;
                m.vx = -m.yaw.sin() * frog.speed;
                m.vz = -m.yaw.cos() * frog.speed;
                m.on_ground = false;
            } else if swimming {
                m.vy = ((surface - m.y) * 8.).clamp(-1., 1.4);
                m.vx *= 1. - 5. * step;
                m.vz *= 1. - 5. * step;
            } else {
                m.vx = 0.;
                m.vz = 0.;
            }
        }
        if !swimming {
            m.vy = (m.vy - 25. * step).max(-30.);
        }
        let ny = m.y + m.vy * step;
        m.on_ground = false;
        if !blocked(m.x, ny, m.z) {
            m.y = ny;
        } else {
            m.on_ground = m.vy < 0.;
            m.vy = 0.;
        }
        let (nx, nz) = m.swim.advance(m.x, m.z, m.vx * step, m.vz * step);
        if !blocked(nx, m.y, m.z) {
            m.x = nx;
        }
        if !blocked(m.x, m.y, nz) {
            m.z = nz;
        }
        m.walk_phase += step * if swimming { 5. } else { 2. };
    }
}
