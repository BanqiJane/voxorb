//! Dropped item entities (gravity, water floating, lava burn, magnetic pickup) & falling blocks.

use crate::block_ids::block;
use crate::blocks::{block_def, ItemStack};
use crate::player::{GameMode, PlayerState};
use crate::shapes::BlockAccess;
use crate::water::fluid_current;
use crate::world::World;

pub const MAX_DROPS: usize = 200;
pub const DROP_LIFETIME: f32 = 120.0;

#[derive(Debug, Clone)]
pub struct ItemDrop {
    pub id: u16,
    pub count: u32,
    pub dur: Option<u32>,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub age: f32,
    pub no_pickup: f32,
    pub lava_age: f32,
    pub spin: f32,
}

#[derive(Debug, Clone)]
pub struct FallingBlock {
    pub block_id: u8,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vy: f32,
}

#[derive(Default)]
pub struct DropManager {
    pub drops: Vec<ItemDrop>,
    pub falling: Vec<FallingBlock>,
    rng: u32,
}

impl DropManager {
    pub fn new() -> Self {
        Self {
            drops: Vec::new(),
            falling: Vec::new(),
            rng: 0x1234_5679,
        }
    }

    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.rng >> 8) as f32) / 16_777_216.0
    }

    pub fn spawn_drop(&mut self, x: f32, y: f32, z: f32, id: u16, count: u32) {
        self.spawn_stack(x, y, z, ItemStack::new(id, count, None));
    }

    pub fn spawn_stack(&mut self, x: f32, y: f32, z: f32, stack: ItemStack) {
        let ItemStack { id, count, dur } = stack;
        if count == 0 || id == 0 {
            return;
        }
        if self.drops.len() >= MAX_DROPS {
            self.drops.remove(0);
        }
        let vx = (self.next_f32() - 0.5) * 1.5;
        let vz = (self.next_f32() - 0.5) * 1.5;
        let vy = 2.0 + self.next_f32();
        self.drops.push(ItemDrop {
            id,
            count,
            dur,
            x,
            y,
            z,
            vx,
            vy,
            vz,
            age: 0.0,
            no_pickup: 0.4,
            lava_age: 0.0,
            spin: 0.0,
        });
    }

    pub fn spawn_falling(&mut self, x: i32, y: i32, z: i32, block_id: u8) {
        self.falling.push(FallingBlock {
            block_id,
            x: x as f32 + 0.5,
            y: y as f32,
            z: z as f32 + 0.5,
            vy: 0.0,
        });
    }

    pub fn update(&mut self, world: &mut World, player: &mut PlayerState, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let mut i = 0;
        while i < self.drops.len() {
            let d = &mut self.drops[i];
            d.age += dt;
            d.no_pickup = (d.no_pickup - dt).max(0.0);
            d.spin += 1.6 * dt;

            if d.age >= DROP_LIFETIME {
                self.drops.swap_remove(i);
                continue;
            }

            let bx = d.x.floor() as i32;
            let by = d.y.floor() as i32;
            let bz = d.z.floor() as i32;
            let cur_b = world.get_block(bx, by, bz);

            if cur_b == block::LAVA {
                d.vy = 2.4;
                d.vx *= 0.5;
                d.vz *= 0.5;
                d.lava_age += dt;
                if d.lava_age >= 0.15 {
                    self.drops.swap_remove(i);
                    continue;
                }
            } else if cur_b == block::WATER {
                d.vy = (d.vy + 20.0 * dt).min(2.2);
                let drag = (-2.5 * dt).exp();
                d.vx *= drag;
                d.vz *= drag;
                if let Some((cx, cz)) = fluid_current(world, bx, by, bz, block::WATER) {
                    d.vx += cx * 1.4 * dt;
                    d.vz += cz * 1.4 * dt;
                }
            } else {
                d.vy = (d.vy - 22.0 * dt).max(-30.0);
            }

            d.x += d.vx * dt;
            d.z += d.vz * dt;
            let ny = d.y + d.vy * dt;
            let below = world.get_block(d.x.floor() as i32, ny.floor() as i32, d.z.floor() as i32);
            if d.vy < 0.0 && block_def(below).solid {
                d.y = ny.floor() + 1.0 + 0.145;
                d.vy = 0.0;
                d.vx *= 0.55;
                d.vz *= 0.55;
            } else {
                d.y = ny;
            }

            // Magnetic pickup
            if player.mode != GameMode::Spectator && d.no_pickup <= 0.0 {
                let dx = player.x - d.x;
                let dy = (player.y + 0.9) - d.y;
                let dz = player.z - d.z;
                let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                if dist < 1.6 {
                    let pull = (6.0 * dt / dist.max(0.05)).min(1.0);
                    d.x += dx * pull;
                    d.y += dy * pull;
                    d.z += dz * pull;
                }
                if dist < 0.75 {
                    let rem = player.inventory.add(d.id, d.count, d.dur);
                    if rem == 0 {
                        self.drops.swap_remove(i);
                        continue;
                    } else {
                        d.count = rem;
                    }
                }
            }

            i += 1;
        }

        // Falling blocks (sand/gravel)
        let mut j = 0;
        while j < self.falling.len() {
            let f = &mut self.falling[j];
            f.vy = (f.vy - 26.0 * dt).max(-30.0);
            f.y += f.vy * dt;
            let bx = f.x.floor() as i32;
            let by = f.y.floor() as i32;
            let bz = f.z.floor() as i32;
            if by <= 0 || block_def(world.get_block(bx, by, bz)).solid {
                let fb = self.falling.swap_remove(j);
                world.set_block(bx, (by + 1).max(1), bz, fb.block_id, 0);
                continue;
            }
            j += 1;
        }
    }
}
