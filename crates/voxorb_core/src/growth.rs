//! Random ticks for the loaded surface, sampled at 20 Hz independently of the frame rate.
use crate::block_ids::{
    block, is_leaves_block, is_log_block, is_plant_block, is_tree_soil_block, leaves_to_sapling,
    sapling_to_species, TreeSpeciesId,
};
use crate::blocks::BLOCKS;
use crate::noise::{hash2, hash3_u32};
use crate::terrain_common::{build_tree_cells, pick_poplar_leaves, tree_species_spec, HEIGHT};
use crate::world::{BlockPos, World};
use std::collections::{HashSet, VecDeque};

impl World {
    pub(crate) fn receives_random_ticks(id: u8) -> bool {
        matches!(id, block::GRASS | block::SAVANNA_GRASS) || Self::is_crop_or_sapling_or_leaf(id)
    }

    fn cell_loaded(&self, x: i32, z: i32) -> bool {
        let (x, z) = self.canonical_xz(x, z);
        self.chunks.contains_key(&Self::chunk_of(x, z).0)
    }

    /// Validate every occupied cell before replacing any saplings. Four equal
    /// saplings on a 2×2 base can produce a giant tree where the species allows.
    pub fn grow_sapling(&mut self, (x, y, z): BlockPos, seed: i32) -> bool {
        let sapling = self.get_block_raw(x, y, z);
        let Some(species) = sapling_to_species(sapling) else {
            return false;
        };
        let spec = tree_species_spec(species);
        if !is_tree_soil_block(self.get_block_raw(x, y - 1, z)) {
            return false;
        }
        let giant_origin = [(x, z), (x - 1, z), (x, z - 1), (x - 1, z - 1)]
            .into_iter()
            .find(|&(rx, rz)| {
                spec.can_giant
                    && (rx..=rx + 1).all(|xx| {
                        (rz..=rz + 1).all(|zz| {
                            self.get_block_raw(xx, y, zz) == sapling
                                && is_tree_soil_block(self.get_block_raw(xx, y - 1, zz))
                        })
                    })
            });
        let giant = giant_origin.is_some();
        let (rx, rz) = giant_origin.unwrap_or((x, z));
        let (lo, hi) = if giant {
            (spec.giant_min, spec.giant_max)
        } else {
            (spec.min_trunk, spec.max_trunk)
        };
        let trunk = lo + (hash2(rx, rz, seed) * (hi - lo + 1) as f64) as i32;
        if y + trunk + 5 >= HEIGHT {
            return false;
        }
        let leaves = (species == TreeSpeciesId::Poplar)
            .then(|| pick_poplar_leaves(hash2(rx, rz, seed ^ 0x4b93)));
        let cells = build_tree_cells(species, (rx, y - 1, rz), trunk, seed, giant, leaves);
        for c in &cells {
            let (xx, zz) = (rx + c.dx, rz + c.dz);
            if !self.cell_loaded(xx, zz) {
                return false;
            }
            let cur = self.get_block_raw(xx, c.y, zz);
            let width = i32::from(giant);
            let base = cur == sapling
                && c.y == y
                && (0..=width).contains(&c.dx)
                && (0..=width).contains(&c.dz);
            if !base
                && !c.ground_fill
                && !matches!(cur, block::AIR | block::SNOW_LAYER)
                && !is_plant_block(cur)
            {
                return false;
            }
        }
        for c in cells {
            let (xx, zz) = (rx + c.dx, rz + c.dz);
            let cur = self.get_block_raw(xx, c.y, zz);
            if c.ground_fill
                && !matches!(cur, block::AIR | block::WATER | block::SNOW_LAYER)
                && !is_plant_block(cur)
            {
                continue;
            }
            if !is_log_block(cur) {
                self.set_block(xx, c.y, zz, c.id, 0);
            }
        }
        true
    }

    fn supported_leaf(&self, pos: BlockPos) -> bool {
        let mut seen = HashSet::from([pos]);
        let mut queue = VecDeque::from([(pos, 0)]);
        while let Some(((x, y, z), d)) = queue.pop_front() {
            if d >= 6 {
                continue;
            }
            for (dx, dy, dz) in [
                (-1, 0, 0),
                (1, 0, 0),
                (0, -1, 0),
                (0, 1, 0),
                (0, 0, -1),
                (0, 0, 1),
            ] {
                let p = self.canonical_pos(x + dx, y + dy, z + dz);
                if !seen.insert(p) {
                    continue;
                }
                // Defer decay at the streaming frontier until all support is known.
                if !self.cell_loaded(p.0, p.2) {
                    return true;
                }
                let id = self.get_block_raw(p.0, p.1, p.2);
                if is_log_block(id) {
                    return true;
                }
                if is_leaves_block(id) {
                    queue.push_back((p, d + 1));
                }
            }
        }
        false
    }

    fn can_grow_grass(&self, x: i32, y: i32, z: i32) -> bool {
        let cover = &BLOCKS[self.get_block_raw(x, y + 1, z) as usize];
        if cover.liquid || cover.opacity >= 15 {
            return false;
        }
        let (sky, emitted) = self.get_light(x, y + 1, z);
        sky.max(emitted) >= 9
    }

    fn spread_grass(&mut self, (x, y, z): BlockPos, grass: u8, seed: i32) {
        if !self.can_grow_grass(x, y, z) {
            return;
        }
        // Pick one eligible neighbor without favoring a fixed direction on slopes.
        let target = (x - 1..=x + 1)
            .flat_map(|nx| (z - 1..=z + 1).map(move |nz| (nx, nz)))
            .filter(|&column| column != (x, z))
            .flat_map(|(nx, nz)| (y - 1..=y + 1).map(move |ny| (nx, ny, nz)))
            .filter(|&(nx, ny, nz)| {
                self.get_block_raw(nx, ny, nz) == block::DIRT && self.can_grow_grass(nx, ny, nz)
            })
            .min_by_key(|&(nx, ny, nz)| hash3_u32(nx, ny, nz, seed));
        if let Some((nx, ny, nz)) = target {
            self.set_block(nx, ny, nz, grass, 0);
        }
    }

    pub fn tick_plant(&mut self, (x, y, z): BlockPos, seed: i32) -> Option<u8> {
        let pos = self.canonical_pos(x, y, z);
        let id = self.get_block_raw(x, y, z);
        match id {
            block::GRASS | block::SAVANNA_GRASS => self.spread_grass(pos, id, seed),
            block::CROP1 | block::CROP2 => self.set_block(x, y, z, id + 1, 0),
            _ if is_leaves_block(id) => {
                if !self.persistent_leaves.contains(&pos) && !self.supported_leaf(pos) {
                    self.set_block(x, y, z, block::AIR, 0);
                    if hash2(x, z, seed) < 0.15 {
                        return leaves_to_sapling(id);
                    }
                }
            }
            _ if hash2(x, z, seed) < 0.5 => {
                self.grow_sapling(pos, seed ^ 0x5427);
            }
            _ => {}
        }
        None
    }

    pub fn random_tick(&mut self, tick: u64, center: (i32, i32)) -> Vec<(BlockPos, u8)> {
        let mut candidates = Vec::new();
        for (&key, c) in &self.chunks {
            if c.mesh_revision == 0 {
                continue;
            }
            let image = self.chunk_image(key, center);
            for (section, &n) in c.tick_counts.iter().enumerate() {
                if n == 0 {
                    continue;
                }
                for sample in 0..3 {
                    let seed = self.terrain.seed ^ (tick as i32).wrapping_mul(0x37973);
                    let bits = hash3_u32(key.0, section as i32 * 3 + sample, key.1, seed);
                    let i = section * 4096 + (bits as usize & 4095);
                    if i >= c.data.len() || !Self::receives_random_ticks(c.data[i]) {
                        continue;
                    }
                    let x = (i & 15) as i32;
                    let z = ((i >> 4) & 15) as i32;
                    let y = (i >> 8) as i32;
                    let p = (key.0 * 16 + x, y, key.1 * 16 + z);
                    let local_z = if self
                        .canonical_xz(image.0 * 16, image.1 * 16)
                        .1
                        .rem_euclid(16)
                        == 0
                    {
                        z
                    } else {
                        15 - z
                    };
                    candidates.push((
                        p,
                        bits as i32,
                        (image.0 * 16 + x, y, image.1 * 16 + local_z),
                    ));
                }
            }
        }
        candidates.sort_unstable();
        candidates
            .into_iter()
            .filter_map(|(pos, seed, image)| self.tick_plant(pos, seed).map(|sap| (image, sap)))
            .collect()
    }
}
