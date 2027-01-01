use super::{BlockPos, Chunk, ChunkKey, World};
use crate::block_ids::is_water;
use crate::blocks::BLOCKS;
use crate::dyes::concrete_for_cement;

fn neighbors((x, y, z): BlockPos) -> [BlockPos; 6] {
    [
        (x - 1, y, z),
        (x + 1, y, z),
        (x, y - 1, z),
        (x, y + 1, z),
        (x, y, z - 1),
        (x, y, z + 1),
    ]
}

impl World {
    pub(super) fn touches_water(&self, pos: BlockPos) -> bool {
        neighbors(pos)
            .into_iter()
            .any(|(x, y, z)| is_water(self.get_block_raw(x, y, z)))
    }

    pub(super) fn harden_around_water(&mut self, pos: BlockPos) {
        self.harden_cement(neighbors(pos));
    }

    fn harden_cement(&mut self, positions: impl IntoIterator<Item = BlockPos>) {
        for (x, y, z) in positions {
            if let Some(concrete) = concrete_for_cement(self.get_block_raw(x, y, z)) {
                self.set_block(x, y, z, concrete, 0);
            }
        }
    }

    // Saved cement can already touch a source, including across a chunk
    // boundary where either half of the contact may load first.
    pub(super) fn harden_wet_cement(&mut self, key: ChunkKey) {
        let Some(chunk) = self.chunks.get(&key) else {
            return;
        };
        let wet: Vec<_> = chunk
            .cement
            .iter()
            .copied()
            .filter(|&pos| self.touches_water(pos))
            .collect();
        self.harden_cement(wet);
    }

    pub fn harden_cement_in_rain(&mut self, key: ChunkKey, ceiling: f32) {
        let Some(chunk) = self.chunks.get(&key) else {
            return;
        };
        let wet: Vec<_> = chunk
            .cement
            .iter()
            .copied()
            .filter(|&(x, y, z)| {
                let (_, lx, lz) = Self::chunk_of(x, z);
                ((y + 1) as f32) < ceiling
                    && !(y + 1..=chunk.max_y).any(|above| {
                        let id = chunk.data[Chunk::idx(lx, above as usize, lz)];
                        BLOCKS[id as usize].blocks_precipitation()
                    })
            })
            .collect();
        self.harden_cement(wet);
    }
}
