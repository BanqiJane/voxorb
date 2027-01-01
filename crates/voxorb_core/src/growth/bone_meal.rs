use super::{GrowthTrigger, LeafSupport, TreeStage, FACES, LEAF_DISTANCE};
use crate::block_ids::{
    block, is_flower_block, is_grass_like_block, is_leaves_block, is_log_block, is_sapling_block,
    is_tree_soil_block, SAPLING_BLOCKS,
};
use crate::dyes::FLOWERS;
use crate::noise::{hash3, hash3_u32};
use crate::player::PlayerState;
use crate::shapes::BlockAccess;
use crate::surface_topology::nearest_surface_point;
use crate::terrain_common::HEIGHT;
use crate::trees::{TreeKind, TreePart, REACH};
use crate::world::{BlockPos, World};
use BoneMealResult::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneMealResult {
    Blocked,
    Miss,
    Grew,
    Giant,
}

pub const ROOTED_DIRT_PERCENT: f64 = 0.5;

impl World {
    /// Only valid rolls advance the sequence saved with this surface.
    pub(crate) fn fertilize(
        &mut self,
        pos @ (x, y, z): BlockPos,
        player: &PlayerState,
    ) -> Option<BoneMealResult> {
        let id = self.get_block_raw(x, y, z);
        let next = self.bone_meal_uses.wrapping_add(1);
        let seed = self.terrain.seed ^ next as i32;
        let result = match id {
            block::CROP1 | block::CROP2 => {
                self.set_block(x, y, z, block::CROP3, 0);
                Grew
            }
            block::ROOTED_DIRT => {
                if y + 1 >= HEIGHT || self.get_block_raw(x, y + 1, z) != block::AIR {
                    return Some(Blocked);
                }
                let (x, z) = self.canonical_xz(x, z);
                if hash3(x, y, z, seed) * 100. < ROOTED_DIRT_PERCENT {
                    let index = hash3_u32(x, y, z, seed ^ 0x712c) as usize % SAPLING_BLOCKS.len();
                    self.set_block(x, y + 1, z, SAPLING_BLOCKS[index], 0);
                    Grew
                } else {
                    Miss
                }
            }
            _ if is_grass_like_block(id) => self.scatter_plants((x, y + 1, z), None, seed),
            _ if is_flower_block(id) => self.scatter_plants(pos, Some(id), seed),
            block::TALL_GRASS | block::WATER_GRASS | block::KELP => self.extend_stalk(pos, id),
            block::WATER_HYACINTH => self.spread_on_water(pos, id, seed),
            block::LOTUS_ROOT | block::LOTUS_LEAF | block::LOTUS_FLOWER => {
                self.grow_lotus((x, y - i32::from(id != block::LOTUS_ROOT), z), seed)
            }
            _ if is_leaves_block(id) => self.grow_leaf(pos, id, seed, player),
            _ if is_sapling_block(id) || is_log_block(id) => {
                let Some(plan) = self.plan_growth(pos, GrowthTrigger::BoneMeal) else {
                    return Some(Blocked);
                };
                let (x, y, z) = plan.base;
                if hash3(x, y, z, seed) * 100. < plan.from.bone_meal_percent() {
                    let giant = plan.tree.stage == TreeStage::Giant;
                    self.apply_growth(plan);
                    if giant {
                        Giant
                    } else {
                        Grew
                    }
                } else {
                    Miss
                }
            }
            _ => return None,
        };
        if result != Blocked {
            self.bone_meal_uses = next;
        }
        Some(result)
    }

    fn scatter_plants(
        &mut self,
        (x, y, z): BlockPos,
        flower: Option<u8>,
        seed: i32,
    ) -> BoneMealResult {
        if y >= HEIGHT {
            return Blocked;
        }
        let (x, z) = self.canonical_xz(x, z);
        let mut result = Blocked;
        // Anchor the even-sized patch at one of its four central cells.
        for xx in x - 1..=x + 2 {
            for zz in z - 1..=z + 2 {
                let soil = self.get_block_raw(xx, y - 1, zz);
                if !(is_grass_like_block(soil) || (flower.is_some() && is_tree_soil_block(soil)))
                    || self.get_block_raw(xx, y, zz) != block::AIR
                {
                    continue;
                }
                if result == Blocked {
                    result = Miss;
                }
                let roll = hash3(xx, y, zz, seed);
                let plant = match flower {
                    Some(id) if roll < 0.25 => id,
                    None if roll < 0.30 => block::TALL_GRASS,
                    None if roll < 0.40 => {
                        FLOWERS[hash3_u32(xx, y, zz, seed ^ 0xf10e) as usize % FLOWERS.len()].0
                    }
                    _ => continue,
                };
                self.set_block(xx, y, zz, plant, 0);
                result = Grew;
            }
        }
        result
    }

    fn water_source(&self, x: i32, y: i32, z: i32) -> bool {
        self.get_block_raw(x, y, z) == block::WATER && self.get_meta(x, y, z) == 0
    }

    fn extend_stalk(&mut self, (x, mut y, z): BlockPos, id: u8) -> BoneMealResult {
        if id == block::KELP {
            while self.get_block_raw(x, y + 1, z) == id {
                y += 1;
            }
        }
        let top = y + 1;
        if top >= HEIGHT || !self.has_support_at(id, (x, top, z)) {
            return Blocked;
        }
        let free = if id == block::TALL_GRASS {
            self.get_block_raw(x, top, z) == block::AIR
        } else {
            self.water_source(x, top, z)
        };
        if !free {
            return Blocked;
        }
        self.set_block(x, top, z, id, 0);
        Grew
    }

    fn grow_lotus(&mut self, root @ (x, y, z): BlockPos, seed: i32) -> BoneMealResult {
        if y + 1 >= HEIGHT
            || self.get_block_raw(x, y, z) != block::LOTUS_ROOT
            || !self.has_support_at(block::LOTUS_ROOT, root)
        {
            return Blocked;
        }
        let pad = match self.get_block_raw(x, y + 1, z) {
            block::AIR => block::LOTUS_LEAF,
            block::LOTUS_LEAF => block::LOTUS_FLOWER,
            block::LOTUS_FLOWER => {
                return self.spread_on_water((x, y + 1, z), block::LOTUS_LEAF, seed)
            }
            _ => return Blocked,
        };
        self.set_block(x, y + 1, z, pad, 0);
        Grew
    }

    fn spread_on_water(&mut self, (x, y, z): BlockPos, pad: u8, seed: i32) -> BoneMealResult {
        let (x, z) = self.canonical_xz(x, z);
        let target = (x - 1..=x + 1)
            .flat_map(|xx| (z - 1..=z + 1).map(move |zz| (xx, zz)))
            .filter(|&(xx, zz)| {
                self.get_block_raw(xx, y, zz) == block::AIR
                    && self.water_source(xx, y - 1, zz)
                    && (pad == block::WATER_HYACINTH
                        || self.has_support_at(block::LOTUS_ROOT, (xx, y - 1, zz)))
            })
            .min_by_key(|&(xx, zz)| hash3_u32(xx, y, zz, seed));
        let Some((xx, zz)) = target else {
            return Blocked;
        };
        if pad == block::LOTUS_LEAF {
            self.set_block(xx, y - 1, zz, block::LOTUS_ROOT, 0);
        }
        self.set_block(xx, y, zz, pad, 0);
        Grew
    }

    fn grow_leaf(
        &mut self,
        (x, y, z): BlockPos,
        id: u8,
        seed: i32,
        player: &PlayerState,
    ) -> BoneMealResult {
        let LeafSupport::Log(log, distance) = self.leaf_support(self.canonical_pos(x, y, z)) else {
            return Blocked;
        };
        let target = FACES
            .into_iter()
            .map(|(dx, dy, dz)| (x + dx, y + dy, z + dz))
            .filter(|&(xx, yy, zz)| {
                (1..HEIGHT).contains(&yy)
                    && self.cell_loaded(xx, zz)
                    && self.get_block_raw(xx, yy, zz) == block::AIR
                    && !player.block_intersects_player(xx, yy, zz)
            })
            .map(|(xx, yy, zz)| self.canonical_pos(xx, yy, zz))
            .filter_map(|p| {
                if distance < LEAF_DISTANCE {
                    Some((p, log))
                } else if let LeafSupport::Log(other, _) = self.leaf_support(p) {
                    Some((p, other))
                } else {
                    None
                }
            })
            .min_by_key(|&((xx, yy, zz), _)| hash3_u32(xx, yy, zz, seed));
        let Some((pos @ (xx, yy, zz), log)) = target else {
            return Blocked;
        };
        self.set_block(xx, yy, zz, id, 0);
        // Keep additions inside the tree's footprint attached through saves,
        // growth and felling. Leaves on placed logs still decay normally.
        if let Some(TreePart { base, .. }) = self.tree_part(log) {
            let image = nearest_surface_point(
                xx as f64 + 0.5,
                zz as f64 + 0.5,
                base.0 as f64 + 0.5,
                base.2 as f64 + 0.5,
                self.terrain.surface_size.unwrap_or_default() as f64,
            );
            if yy >= base.1
                && (image.x.floor() as i32 - base.0).abs() <= REACH
                && (image.z.floor() as i32 - base.2).abs() <= REACH
            {
                self.register_tree_part(
                    pos,
                    TreePart {
                        base,
                        kind: TreeKind::Leaf,
                    },
                    false,
                );
            }
        }
        Grew
    }
}
