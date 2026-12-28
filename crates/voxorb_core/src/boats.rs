//! Oak boat entity simulation: placement, water buoyancy, rowing, and saving.

use crate::block_ids::block;
use crate::player::{MoveInput, PlayerState};
use crate::shapes::BlockAccess;
use crate::water::fluid_top_height;
use crate::world::World;
use serde::{Deserialize, Serialize};

pub const BOAT_W: f32 = 1.0;
pub const BOAT_L: f32 = 1.42;
pub const BOAT_SPEED: f32 = 4.6;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Boat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    #[serde(default)]
    pub speed: f32,
}

impl Boat {
    pub fn water_surface_at(world: &World, x: f32, y: f32, z: f32) -> Option<f32> {
        let bx = x.floor() as i32;
        let bz = z.floor() as i32;
        let by0 = y.floor() as i32;
        for by in (by0 - 1..=by0 + 1).rev() {
            if world.get_block(bx, by, bz) == block::WATER {
                let above = world.get_block(bx, by + 1, bz) == block::WATER;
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
        self.yaw -= input.strafe * 1.9 * dt;
        let target_speed = input.forward * BOAT_SPEED;
        let a = 1.0 - (-5.0 * dt).exp();
        self.speed += (target_speed - self.speed) * a;

        let nx = self.x - self.yaw.sin() * self.speed * dt;
        let nz = self.z - self.yaw.cos() * self.speed * dt;
        if let Some(surf) = Self::water_surface_at(world, nx, self.y, nz) {
            let clear = world.get_block(nx.floor() as i32, surf.ceil() as i32, nz.floor() as i32)
                == block::AIR;
            if (surf - self.y).abs() <= 1.05 && clear {
                self.x = nx;
                self.y = surf;
                self.z = nz;
            } else {
                self.speed *= 0.25;
            }
        } else {
            self.speed *= 0.25;
        }
        self.seat_rider(player);
    }

    pub fn seat_rider(&self, player: &mut PlayerState) {
        player.x = self.x;
        player.y = self.y + 0.03;
        player.z = self.z;
        player.vx = 0.0;
        player.vy = 0.0;
        player.vz = 0.0;
    }
}
