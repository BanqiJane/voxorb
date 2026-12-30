//! Only fish released by the player persist on the current planet.
use super::{
    block, fits, fluid_top_height, is_water, spec, BlockAccess, FishSpecies, MobKind, MobManager,
    World,
};
use crate::player::{raycast_block, REACH};
use crate::world::BlockPos;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct KeptFish {
    species: FishSpecies,
    position: [f32; 3],
}

impl MobManager {
    pub fn catch_fish(
        &mut self,
        world: &World,
        eye: [f32; 3],
        dir: [f32; 3],
    ) -> Option<FishSpecies> {
        let (index, distance) = self.raycast_distance(eye, dir, REACH)?;
        let m = &self.mobs[index];
        let MobKind::Fish(species) = m.kind else {
            return None;
        };
        if m.hp <= 0
            || raycast_block(world, eye, dir, distance).is_some_and(|hit| !is_water(hit.block_id))
        {
            return None;
        }
        self.mobs.swap_remove(index);
        Some(species)
    }

    pub fn release_fish(&mut self, world: &World, species: FishSpecies, pos: BlockPos) -> bool {
        let (x, y, z) = pos;
        let kind = MobKind::Fish(species);
        let spec = spec(kind);
        let fx = x as f32 + 0.5;
        let fy = y as f32 + (fluid_top_height(block::WATER, 0, false) - spec.height) * 0.5;
        let fz = z as f32 + 0.5;
        if world.get_meta(x, y, z) != 0
            || !fits(world, &spec, fx, fy, fz)
            || self.mobs.iter().any(|m| {
                m.kind.is_aquatic()
                    && (m.x.floor() as i32, m.y.floor() as i32, m.z.floor() as i32) == pos
            })
        {
            return false;
        }
        self.spawn_kept_fish(species, [fx, fy, fz]);
        true
    }

    fn spawn_kept_fish(&mut self, species: FishSpecies, [x, y, z]: [f32; 3]) {
        self.spawn_mob(MobKind::Fish(species), x, y, z);
        self.mobs.last_mut().unwrap().swim.kept = true;
    }

    pub fn kept_fish(&self) -> Vec<KeptFish> {
        self.mobs
            .iter()
            .filter_map(|m| {
                let MobKind::Fish(species) = m.kind else {
                    return None;
                };
                (m.swim.kept && m.hp > 0).then_some(KeptFish {
                    species,
                    position: [m.x, m.y, m.z],
                })
            })
            .collect()
    }

    pub fn restore_fish(&mut self, fish: &[KeptFish]) {
        // The pond's chunk may still be unloaded when the player arrives.
        for saved in fish {
            self.spawn_kept_fish(saved.species, saved.position);
        }
    }
}
