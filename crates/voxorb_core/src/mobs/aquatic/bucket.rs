//! Fish released, fed or bred by the player persist on the current planet.
use super::{
    block, fits, fluid_top_height, is_water, BlockAccess, FishSpecies, MobKind, MobManager, World,
};
use crate::blocks::ItemStack;
use crate::mobs::Breeding;
use crate::player::{raycast_block, REACH};
use crate::world::BlockPos;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct KeptFish {
    species: FishSpecies,
    position: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    juvenile_age: Option<f32>,
    #[serde(default)]
    breeding: Breeding,
}

impl MobManager {
    pub fn catch_fish(
        &mut self,
        world: &World,
        eye: [f32; 3],
        dir: [f32; 3],
    ) -> Option<FishSpecies> {
        FishSpecies::from_bucket(self.catch_fish_bucket(world, eye, dir)?.id)
    }

    pub fn catch_fish_bucket(
        &mut self,
        world: &World,
        eye: [f32; 3],
        dir: [f32; 3],
    ) -> Option<ItemStack> {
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
        let mut bucket = ItemStack::new(species.bucket(), 1, None);
        bucket.fish_age_ms = m.juvenile_age.map(|age| (age * 1000.).round() as u32);
        bucket.fish_cooldown_ms =
            (m.breeding.cooldown > 0.).then(|| (m.breeding.cooldown * 1000.).ceil() as u32);
        self.mobs.swap_remove(index);
        Some(bucket)
    }

    pub fn release_fish(&mut self, world: &World, species: FishSpecies, pos: BlockPos) -> bool {
        self.release_fish_bucket(world, &ItemStack::new(species.bucket(), 1, None), pos)
    }

    pub fn release_fish_bucket(
        &mut self,
        world: &World,
        bucket: &ItemStack,
        pos: BlockPos,
    ) -> bool {
        let Some(species) = FishSpecies::from_bucket(bucket.id) else {
            return false;
        };
        let age = bucket.fish_age_ms.map(|ms| ms as f32 * 0.001);
        let (x, y, z) = pos;
        let kind = MobKind::Fish(species);
        let spec = kind.stage_spec(age.is_some());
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
        let mut breeding = Breeding::default();
        breeding.cooldown = bucket.fish_cooldown_ms.unwrap_or_default() as f32 * 0.001;
        self.spawn_kept_fish(KeptFish {
            species,
            position: [fx, fy, fz],
            juvenile_age: age,
            breeding,
        });
        true
    }

    fn spawn_kept_fish(&mut self, fish: KeptFish) {
        let [x, y, z] = fish.position;
        self.spawn_mob(MobKind::Fish(fish.species), x, y, z);
        let m = self.mobs.last_mut().unwrap();
        if let Some(age) = fish.juvenile_age {
            m.make_juvenile(age);
        }
        m.kept = true;
        m.breeding = fish.breeding;
        m.breeding.unpair();
    }

    pub fn kept_fish(&self) -> Vec<KeptFish> {
        self.mobs
            .iter()
            .filter_map(|m| {
                let MobKind::Fish(species) = m.kind else {
                    return None;
                };
                (m.kept && m.hp > 0).then_some(KeptFish {
                    species,
                    position: [m.x, m.y, m.z],
                    juvenile_age: m.juvenile_age,
                    breeding: m.breeding,
                })
            })
            .collect()
    }

    pub fn restore_fish(&mut self, fish: &[KeptFish]) {
        // The pond's chunk may still be unloaded when the player arrives.
        for saved in fish {
            self.spawn_kept_fish(*saved);
        }
    }
}
