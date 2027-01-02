//! Player contact uses the animal's current growth stage. Terrain remains
//! authoritative for both bodies, including a swimmer's water requirement.
use super::{aquatic, GameMode, Mob, MobKind, PlayerState, World};
use crate::player::HALF_W;
use crate::shapes::aabb_blocked;

impl Mob {
    /// Horizontal centre separations at contact, and the top of the animal.
    fn contact(&self, p: &PlayerState) -> Option<[f32; 3]> {
        if self.hp <= 0
            || self.kind == MobKind::Zombie
            || (self.x - p.x).abs() > 5.
            || (self.z - p.z).abs() > 5.
            || (self.y - p.y).abs() > 3.
        {
            return None;
        }
        let spec = self.spec();
        let beam = spec.half_beam();
        let length = match self.kind {
            MobKind::Cow | MobKind::Sheep | MobKind::Pig => spec.width,
            _ => spec.width * 0.5,
        };
        let (s, c) = self.yaw.sin_cos();
        let reach = |dir: f32| HALF_W + beam + (length - beam) * dir.abs();
        Some([reach(s), self.y + spec.height, reach(c)])
    }

    fn can_move_to(&self, world: &World, x: f32, z: f32) -> bool {
        let spec = self.spec();
        if self.kind.is_aquatic()
            && self.kind != MobKind::Frog
            && !(self.kind == MobKind::SeaTurtle && self.on_ground)
        {
            return aquatic::fits(world, &spec, x, self.y, z);
        }
        let r = spec.width * 0.5;
        world.cell_loaded(x.floor() as i32, z.floor() as i32)
            && !aabb_blocked(
                world,
                x - r,
                self.y,
                z - r,
                x + r,
                self.y + spec.height,
                z + r,
            )
    }

    /// The animal may have walked, turned or grown into a stationary player.
    pub(super) fn separate_from_player(&mut self, world: &World, p: &PlayerState, old: [f32; 3]) {
        if p.mode == GameMode::Spectator || p.mounted_boat.is_some() {
            return;
        }
        let Some([rx, top, rz]) = self.contact(p) else {
            return;
        };
        let (dx, dz) = (self.x - p.x, self.z - p.z);
        if p.y >= top || p.y + p.height() <= self.y || dx.abs() >= rx || dz.abs() >= rz {
            return;
        }
        if old[1] + self.spec().height <= p.y || old[1] >= p.y + p.height() {
            [self.x, self.y, self.z] = old;
            self.vy = 0.;
            return;
        }
        let along_x = rx - dx.abs() < rz - dz.abs();
        let (x, z) = if along_x {
            (p.x + rx.copysign(dx), self.z)
        } else {
            (self.x, p.z + rz.copysign(dz))
        };
        if self.can_move_to(world, x, z) {
            (self.x, self.z) = (x, z);
        } else {
            [self.x, self.y, self.z] = old;
        }
        if along_x {
            self.vx = 0.;
        } else {
            self.vz = 0.;
        }
    }
}

impl PlayerState {
    pub(crate) fn push_animals(
        &self,
        world: &World,
        mobs: &mut [Mob],
        mut target: f32,
        along_x: bool,
        dt: f32,
    ) -> f32 {
        let start = if along_x { self.x } else { self.z };
        if target == start {
            return start;
        }
        let dir = (target - start).signum();
        for m in mobs {
            let Some([rx, top, rz]) = m.contact(self) else {
                continue;
            };
            if self.y >= top || self.y + self.height() <= m.y {
                continue;
            }
            let (pos, reach, side, width) = if along_x {
                (m.x, rx, m.z - self.z, rz)
            } else {
                (m.z, rz, m.x - self.x, rx)
            };
            let gap = (pos - start) * dir;
            if side.abs() >= width || gap < 0. || gap >= reach + (target - start) * dir {
                continue;
            }
            // Bound every push, including boosted flight, to a small terrain-tested step.
            let push = ((target - start) * dir + reach - gap).min(4. * dt);
            let next = pos + dir * push;
            let (x, z) = if along_x { (next, m.z) } else { (m.x, next) };
            let moved = if m.can_move_to(world, x, z) {
                (m.x, m.z) = (x, z);
                m.walk_phase += push * 4.;
                (next - pos) * dir
            } else {
                0.
            };
            let allowed = (gap + moved - reach).max(0.);
            if allowed < (target - start).abs() {
                target = start + dir * allowed;
            }
        }
        target
    }

    pub(crate) fn limit_vertical_by_animals(&self, mobs: &[Mob], mut y: f32) -> f32 {
        if y == self.y {
            return y;
        }
        for m in mobs {
            let Some([rx, top, rz]) = m.contact(self) else {
                continue;
            };
            if (self.x - m.x).abs() >= rx || (self.z - m.z).abs() >= rz {
                continue;
            }
            if self.y >= top {
                y = y.max(top);
            } else if self.y + self.height() <= m.y {
                y = y.min(m.y - self.height());
            }
        }
        y
    }
}
