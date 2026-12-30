use super::{TreeKind, TreePart, REACH};
use crate::block_ids::{block, is_log_block, item, leaves_to_sapling};
use crate::noise::hash3;
use crate::surface_topology::surface_block;
use crate::terrain_common::CHUNK;
use crate::world::{BlockPos, Chunk, ChunkMeshData, World};

pub struct FelledTree {
    pub mesh: ChunkMeshData,
    pub removed: Vec<BlockPos>,
    pub pivot: [f32; 3],
    pub height: f32,
    pub loot: Vec<(u16, u32)>,
}

impl World {
    pub fn tree_part(&self, (x, y, z): BlockPos) -> Option<TreePart> {
        if !(0..crate::terrain_common::HEIGHT).contains(&y) {
            return None;
        }
        let (x, z) = self.canonical_xz(x, z);
        let (key, lx, lz) = Self::chunk_of(x, z);
        let i = Chunk::idx(lx, y as usize, lz);
        self.chunks.get(&key)?.trees.get(&(i as u16)).copied()
    }

    /// None blocks cuts above the base. A nonzero corner identifies each
    /// quarter of a 2x2 trunk, including a quarter in a mirrored chart.
    pub fn tree_mining_time_factor(&self, pos: BlockPos) -> Option<f32> {
        let Some(part) = self.tree_part(pos) else {
            return Some(1.0);
        };
        match part.kind {
            TreeKind::Trunk { corner, .. } if pos.1 == part.base.1 => {
                Some(if corner == [0, 0] { 2.4 } else { 4.0 })
            }
            TreeKind::Trunk { .. } | TreeKind::Branch { .. } => None,
            _ => Some(1.0),
        }
    }

    pub fn fell_tree(&mut self, hit: BlockPos, seed: i32) -> Option<FelledTree> {
        let (x, y, z) = hit;
        let part = self.tree_part(hit)?;
        let log = self.get_block_raw(x, y, z);
        if !matches!(part.kind, TreeKind::Trunk { .. }) || y != part.base.1 || !is_log_block(log) {
            return None;
        }
        // The extra wait for giant growth never prevents harvesting mature wood.
        use crate::growth::TreeStage;
        let mature = self
            .tree_stage(hit)
            .is_none_or(|stage| matches!(stage, TreeStage::Mature | TreeStage::Giant));
        // A hit on the far corner of a giant may be one cell from its origin.
        let range = |v: i32| (v - REACH - 1).div_euclid(CHUNK)..=(v + REACH + 1).div_euclid(CHUNK);
        let mut mesh = ChunkMeshData::default();
        let mut removed = Vec::new();
        let mut base_sum = [0, 0];
        let mut bases = 0;
        let mut height = 0;
        let mut volume = 0;
        let mut limbs = 0;
        let mut sapling = None;
        let mut leaves = 0;
        for cz in range(z) {
            for cx in range(x) {
                self.ensure_chunk(cx, cz);
                let key = self.chunk_key(cx, cz);
                let flipped = surface_block(
                    cx,
                    cz,
                    self.terrain.surface_size.unwrap_or_default() / CHUNK,
                )
                .flip_z;
                let chunk = &self.chunks[&key];
                let before = removed.len();
                for (&i, node) in &chunk.trees {
                    if node.base != part.base {
                        continue;
                    }
                    let index = i as i32;
                    let (lx, wy, lz) = (index % 16, index / 256, index / 16 % 16);
                    let wx = cx * CHUNK + lx;
                    let wz = cz * CHUNK + if flipped { 15 - lz } else { lz };
                    let id = chunk.data[i as usize];
                    match node.kind {
                        TreeKind::Trunk { diameter, .. } if id == log => {
                            if wy == y {
                                bases += 1;
                                base_sum[0] += wx - x;
                                base_sum[1] += wz - z;
                            }
                            volume += i32::from(diameter).pow(2);
                        }
                        TreeKind::Branch { diameter, .. } if id == log => {
                            limbs += 1;
                            volume += i32::from(diameter).pow(2);
                        }
                        TreeKind::Leaf
                            if !self
                                .persistent_leaves
                                .contains(&self.canonical_pos(wx, wy, wz)) =>
                        {
                            sapling = leaves_to_sapling(id);
                            leaves += 1;
                        }
                        _ => continue,
                    }
                    height = height.max(wy - y + 1);
                    removed.push((wx, wy, wz));
                }
                if removed.len() > before {
                    self.mesh_into(cx, cz, Some(part.base), &mut mesh)?;
                }
            }
        }
        if bases == 0 {
            return None;
        }
        let pivot = [
            x as f32 + 0.5 + base_sum[0] as f32 / bases as f32,
            y as f32,
            z as f32 + 0.5 + base_sum[1] as f32 / bases as f32,
        ];
        // Resolve edits and support changes deterministically, from the crown down.
        removed.sort_unstable_by_key(|&(x, y, z)| (-y, x, z));
        for &(x, y, z) in &removed {
            self.set_block(x, y, z, block::AIR, 0);
        }
        // Sum squared diameters, in sixteenths of a block. Many small twigs
        // give sticks, while thick limbs contribute appreciably to timber.
        let (rx, ry, rz) = part.base;
        let roll = |salt| hash3(rx, ry, rz, seed ^ salt);
        let sticks = ((limbs as f64 * 0.40 + 1.) * (0.7 + roll(0x3f03) * 0.7))
            .round()
            .clamp(1., 32.) as u32;
        let mut loot = Vec::with_capacity(3);
        if mature {
            let logs = ((volume as f64 / 256.0) * (0.78 + roll(0x173a) * 0.4))
                .round()
                .clamp(1., 64.) as u32;
            loot.push((log as u16, logs));
        }
        loot.push((item::STICK, sticks));
        // A leafy mature tree can return enough saplings to replant its footprint.
        if let Some(id) = sapling.filter(|_| mature) {
            let chance = (leaves as f64 / 90.0 + 0.05).min(0.90);
            if roll(0x4a53) < chance {
                loot.push((id as u16, bases as u32));
            }
        }
        Some(FelledTree {
            mesh,
            removed,
            pivot,
            height: height as f32,
            loot,
        })
    }
}
