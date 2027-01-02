//! Hand feeding and grazing share the same chance to mature early.
use super::{Mob, MobKind, MobManager, JUVENILE_GROWTH_SECONDS};
use crate::block_ids::{block, is_water};
use crate::player::{raycast_solid, GameMode, PlayerState, REACH};
use crate::shapes::BlockAccess;
use crate::world::World;

const GRAZE_CHANCE: f32 = 0.10;
const MEAL_GROWTH_CHANCE: f32 = 0.05;
const EATING_SECONDS: f32 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedResult {
    Fed,
    Grew,
    WrongFood(u8),
    Cooldown(u32),
}

impl MobKind {
    pub fn food(self) -> Option<u8> {
        match self {
            Self::Zombie => None,
            _ if self.is_aquatic() => Some(block::WATER_GRASS),
            _ => Some(block::TALL_GRASS),
        }
    }
}

impl Mob {
    fn eat(&mut self, world: &World, roll: f32) -> FeedResult {
        self.eating_timer = EATING_SECONDS;
        if self.is_juvenile() && roll < MEAL_GROWTH_CHANCE {
            // Use the same water and clearance checks as natural growth.
            self.grow(world, JUVENILE_GROWTH_SECONDS);
            if !self.is_juvenile() {
                return FeedResult::Grew;
            }
        }
        FeedResult::Fed
    }

    /// Runs from zero to one over a bite and stays at one between meals.
    pub fn bite_progress(&self) -> f32 {
        1. - self.eating_timer / EATING_SECONDS
    }

    pub fn bite_pose(&self) -> f32 {
        (std::f32::consts::PI * self.bite_progress()).sin().max(0.)
    }
}

impl MobManager {
    /// None leaves the click available for ordinary placement or interaction.
    pub fn try_feed(
        &mut self,
        world: &World,
        player: &mut PlayerState,
        eye: [f32; 3],
        dir: [f32; 3],
    ) -> Option<FeedResult> {
        let stack = player.inventory.slots[player.selected_slot].as_ref()?;
        let food = u8::try_from(stack.id).ok()?;
        if player.mode == GameMode::Spectator
            || stack.count == 0
            || !matches!(food, block::TALL_GRASS | block::WATER_GRASS)
        {
            return None;
        }
        let (index, distance) = self.raycast_distance(eye, dir, REACH)?;
        let mob = &self.mobs[index];
        let preferred = mob.kind.food()?;
        if mob.hp <= 0 || raycast_solid(world, eye, dir, distance).is_some() {
            return None;
        }
        if food != preferred {
            return Some(FeedResult::WrongFood(preferred));
        }
        if mob.breeding.cooldown > 0. {
            return Some(FeedResult::Cooldown(mob.breeding.cooldown.ceil() as u32));
        }
        if player.mode == GameMode::Survival {
            player.consume_one_held();
        }
        let roll = self.rand_f32();
        let m = &mut self.mobs[index];
        // An animal that grows up from this bite still needs a separate adult meal.
        if !m.is_juvenile() {
            m.breeding.start();
            m.kept = true;
        }
        Some(m.eat(world, roll))
    }

    /// Called once every five simulation seconds, independently of frame rate.
    pub fn graze(&mut self, world: &mut World, player: &PlayerState) {
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if m.kind.food() != Some(block::TALL_GRASS)
                || m.hp <= 0
                || !m.on_ground
                || m.ai_walking
                || m.flee_timer > 0.
                || m.eating_timer > 0.
                || m.breeding.ready > 0.
                || (m.x - player.x).hypot(m.z - player.z) > 80.
            {
                continue;
            }
            let (x, y, z) = (
                m.x.floor() as i32,
                m.y.floor() as i32 - 1,
                m.z.floor() as i32,
            );
            let feet = world.get_block(x, y + 1, z);
            if !matches!(
                world.get_block(x, y, z),
                block::GRASS | block::SAVANNA_GRASS
            ) || is_water(feet)
                || feet == block::LAVA
                || self.rand_f32() >= GRAZE_CHANCE
            {
                continue;
            }
            world.set_block(x, y, z, block::DIRT, 0);
            let roll = self.rand_f32();
            self.mobs[i].eat(world, roll);
        }
    }
}
