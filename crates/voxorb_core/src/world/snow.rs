use super::{BlockPos, World};
use crate::block_ids::block;
use crate::player::PlayerState;
use crate::shapes::{snow_layer_count, BlockAccess};
use crate::terrain_common::{CHUNK_USIZE, HEIGHT};

impl World {
    /// Add one layer to the exposed surface. Keep the player's chart for the
    /// collision check, even when a column wraps around a pole or the date line.
    pub fn accumulate_snow(&mut self, x: i32, z: i32, player: &PlayerState) -> bool {
        let (cx, cz) = self.canonical_xz(x, z);
        let (key, lx, lz) = Self::chunk_of(cx, cz);
        // The map also retains snapshots of evicted chunks.
        if !self.chunks.contains_key(&key) {
            return false;
        }
        let top = self.map_columns[&key][lz * CHUNK_USIZE + lx];
        let y = (top >> 8) as i32 + i32::from(top as u8 != block::SNOW_LAYER);
        if matches!(self.get_block_raw(x, y - 1, z), block::ICE | block::SNOW) {
            return false;
        }
        self.add_snow_layer((x, y, z), player)
    }

    pub(crate) fn add_snow_layer(
        &mut self,
        pos @ (x, y, z): BlockPos,
        player: &PlayerState,
    ) -> bool {
        if !(1..HEIGHT).contains(&y)
            || !self.has_support_at(block::SNOW_LAYER, pos)
            || player.block_intersects_player(x, y, z)
        {
            return false;
        }
        let layers = match self.get_block_raw(x, y, z) {
            block::AIR => 0,
            block::SNOW_LAYER => snow_layer_count(self.get_meta(x, y, z)),
            _ => return false,
        };
        // Metadata stores the number of layers minus one.
        if layers >= 7 {
            self.set_block(x, y, z, block::SNOW, 0);
        } else {
            self.set_block(x, y, z, block::SNOW_LAYER, layers);
        }
        true
    }
}
