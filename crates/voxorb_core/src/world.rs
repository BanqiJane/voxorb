//! Voxel world, chunk lifecycle, 0..15 sky+block BFS lighting, and smooth+AO meshing.

use crate::block_ids::{
    block, is_floating_plant, is_glass_block, is_leaves_block, is_log_block, is_sapling_block,
    is_water, waterlogged,
};
use crate::blocks::{block_def, has_support, light_emit, light_opacity};
use crate::container::Container;
use crate::dyes::concrete_for_cement;
use crate::leaf_textures::{leaf_cube_uv, leaf_frond_uv, leaf_slot_for_block};
use crate::planets::{
    life_region_band, regions_for_planet_type, PlanetTerrain, RegionGroup, WaterColor,
    DEEP_OCEAN_DEPTH, HOME_X, HOME_Z,
};
use crate::shapes::{
    get_chest_pair, get_shape_boxes, mirror_block_facing, torch_wall_dir, BlockAccess,
};
use crate::surface_topology::{nearest_surface_point, surface_block};
use crate::terrain_common::{CHUNK, CHUNK_USIZE, CHUNK_VOLUME, HEIGHT, HEIGHT_USIZE};
use crate::textures::{block_tile_index, tile_uv, FaceRole};
use crate::trees::{Foliage, GeneratedChunk, TreePart};
use crate::voyage::SurfaceMarker;
use crate::water::{fluid_corner_heights, is_water_replaceable, FluidWorld, WATER_TINT_DEPTH};
use std::collections::{HashMap, HashSet, VecDeque};

mod cement;
mod lotus;
mod regions;
mod snow;
mod torch;
use regions::RegionMask;
pub use regions::{RegionLanding, RegionVisits};

pub type ChunkKey = (i32, i32);
pub type BlockPos = (i32, i32, i32);

pub struct Chunk {
    pub cx: i32,
    pub cz: i32,
    pub data: Vec<u8>,
    water_colors: Vec<WaterColor>,
    /// Only uncured blocks need to be revisited when it rains or a neighbor loads.
    cement: HashSet<BlockPos>,
    pub(crate) trees: HashMap<u16, TreePart>,
    pub(crate) wild_roots: HashMap<u16, crate::growth::GrowingTree>,
    pub sky_light: Vec<u8>,
    pub block_light: Vec<u8>,
    pub light_ready: bool,
    pub max_y: i32,
    pub mesh_dirty: bool,
    pub mesh_revision: u32,
    pub mesh_image: Option<ChunkKey>,
    pub(crate) tick_counts: [u16; HEIGHT_USIZE.div_ceil(16)],
}

impl Chunk {
    pub fn new(cx: i32, cz: i32, data: Vec<u8>) -> Self {
        let mut max_y = 0i32;
        for y in (0..HEIGHT_USIZE).rev() {
            let base = y * 256;
            if data[base..base + 256].iter().any(|&b| b != block::AIR) {
                max_y = y as i32;
                break;
            }
        }
        let mut tick_counts = [0; HEIGHT_USIZE.div_ceil(16)];
        let mut cement = HashSet::new();
        for (i, &id) in data.iter().enumerate().take((max_y as usize + 1) * 256) {
            if World::receives_random_ticks(id) {
                tick_counts[i / 4096] += 1;
            }
            if concrete_for_cement(id).is_some() {
                let i = i as i32;
                cement.insert((
                    cx * CHUNK + i % CHUNK,
                    i / 256,
                    cz * CHUNK + i / CHUNK % CHUNK,
                ));
            }
        }
        Self {
            cement,
            tick_counts,
            cx,
            cz,
            data,
            water_colors: Vec::new(),
            trees: HashMap::new(),
            wild_roots: HashMap::new(),
            sky_light: vec![0; CHUNK_VOLUME],
            block_light: vec![0; CHUNK_VOLUME],
            light_ready: false,
            max_y,
            mesh_dirty: true,
            mesh_revision: 0,
            mesh_image: None,
        }
    }

    #[inline]
    pub fn idx(lx: usize, y: usize, lz: usize) -> usize {
        y * 256 + lz * 16 + lx
    }

    pub(crate) fn register_wild_tree(&mut self, index: usize, tree: crate::growth::GrowingTree) {
        if self.wild_roots.insert(index as u16, tree).is_none() {
            self.tick_counts[index / 4096] += 1;
        }
    }

    pub fn snapshot_map_column(&self) -> Vec<u16> {
        let mut cols = vec![0u16; 256];
        for lz in 0..16 {
            for lx in 0..16 {
                for y in (0..HEIGHT_USIZE).rev() {
                    let id = self.data[Self::idx(lx, y, lz)];
                    if id != block::AIR {
                        cols[lz * 16 + lx] = (id as u16) | ((y as u16) << 8);
                        break;
                    }
                }
            }
        }
        cols
    }
}

#[derive(Debug, Clone, Default)]
pub struct MeshBuffer {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    /// Sky exposure and emitted / propagated light, independent of face tint and texture alpha.
    pub light: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl MeshBuffer {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn push_quad(
        &mut self,
        p: [[f32; 3]; 4],
        normal: [f32; 3],
        uv: [[f32; 2]; 4],
        col: [[f32; 4]; 4],
        flip_diag: bool,
    ) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&p);
        self.normals.extend_from_slice(&[normal; 4]);
        self.uvs.extend_from_slice(&uv);
        self.colors.extend_from_slice(&col);
        if flip_diag {
            self.indices
                .extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
        } else {
            self.indices.extend_from_slice(&[
                base,
                base + 1,
                base + 2,
                base + 2,
                base + 1,
                base + 3,
            ]);
        }
    }
}

/// Values above one tag an emitter's own faces. Interpolation stays within a
/// single face, so this never mixes an emitter with a neighboring block.
pub fn voxel_light(sky: f32, block: f32, emission: u8) -> [f32; 2] {
    [
        sky,
        if emission > 0 {
            1.0 + emission as f32 / 15.0
        } else {
            block
        },
    ]
}

#[derive(Debug, Clone, Default)]
pub struct ChunkMeshData {
    pub opaque: MeshBuffer,
    pub transparent: MeshBuffer,
    pub cutout: MeshBuffer,
    pub leaves: MeshBuffer,
}

pub struct World {
    pub terrain: PlanetTerrain,
    pub(crate) region_visits: RegionVisits,
    region_mask: RegionMask,
    pub chunks: HashMap<ChunkKey, Chunk>,
    pub map_columns: HashMap<ChunkKey, Vec<u16>>,
    pub edits: HashMap<ChunkKey, HashMap<(u8, u16, u8), u8>>,
    pub meta: HashMap<BlockPos, u8>,
    pub containers: HashMap<BlockPos, Container>,
    pub signs: HashMap<BlockPos, [String; 4]>,
    pub persistent_leaves: HashSet<BlockPos>,
    pub(crate) planted: HashMap<BlockPos, TreePart>,
    pub(crate) bone_meal_uses: u32,
    pub(crate) growing: HashMap<BlockPos, crate::growth::GrowingTree>,
    pub(crate) due_trees: VecDeque<BlockPos>,
    pub map_marker: Option<SurfaceMarker>,
    pub smooth_lighting: bool,
    pub light_dirty: HashSet<ChunkKey>,
    detached: Vec<(BlockPos, u8, u8)>,
}

impl World {
    pub fn new(terrain: PlanetTerrain) -> Self {
        Self {
            terrain,
            region_visits: RegionVisits::default(),
            region_mask: RegionMask::default(),
            chunks: HashMap::new(),
            map_columns: HashMap::new(),
            edits: HashMap::new(),
            meta: HashMap::new(),
            containers: HashMap::new(),
            signs: HashMap::new(),
            persistent_leaves: HashSet::new(),
            planted: HashMap::new(),
            bone_meal_uses: 0,
            growing: HashMap::new(),
            due_trees: VecDeque::new(),
            map_marker: None,
            smooth_lighting: true,
            light_dirty: HashSet::new(),
            detached: Vec::new(),
        }
    }

    #[inline]
    pub fn canonical_xz(&self, wx: i32, wz: i32) -> (i32, i32) {
        if let Some(size) = self.terrain.surface_size {
            let b = surface_block(wx, wz, size);
            (b.x, b.z)
        } else {
            (wx, wz)
        }
    }

    #[inline]
    pub fn chunk_of(wx: i32, wz: i32) -> (ChunkKey, usize, usize) {
        let cx = wx.div_euclid(CHUNK);
        let cz = wz.div_euclid(CHUNK);
        let lx = wx.rem_euclid(CHUNK) as usize;
        let lz = wz.rem_euclid(CHUNK) as usize;
        ((cx, cz), lx, lz)
    }

    /// Storage always uses one canonical chunk. Rendering and physics can use
    /// any unwrapped chart, including the reversed rows on the other side of a pole.
    pub fn chunk_key(&self, cx: i32, cz: i32) -> ChunkKey {
        let Some(size) = self.terrain.surface_size else {
            return (cx, cz);
        };
        let p = surface_block(cx, cz, size / CHUNK);
        (p.x, p.z)
    }

    pub fn chunk_image(&self, key: ChunkKey, center: ChunkKey) -> ChunkKey {
        let Some(size) = self.terrain.surface_size else {
            return key;
        };
        let p = nearest_surface_point(
            key.0 as f64 + 0.5,
            key.1 as f64 + 0.5,
            center.0 as f64 + 0.5,
            center.1 as f64 + 0.5,
            (size / CHUNK) as f64,
        );
        (p.x.floor() as i32, p.z.floor() as i32)
    }

    pub fn canonical_pos(&self, x: i32, y: i32, z: i32) -> BlockPos {
        let (x, z) = self.canonical_xz(x, z);
        (x, y, z)
    }

    pub fn cell_loaded(&self, x: i32, z: i32) -> bool {
        let (x, z) = self.canonical_xz(x, z);
        self.chunks.contains_key(&Self::chunk_of(x, z).0)
    }

    pub fn ensure_chunk(&mut self, cx: i32, cz: i32) -> bool {
        let key = self.chunk_key(cx, cz);
        if self.chunks.contains_key(&key) {
            return false;
        }
        self.insert_generated_chunk(key, self.terrain.generate_chunk(key.0, key.1))
    }

    /// Apply saved edits to a generated chunk, including read-only terrain previews.
    pub fn apply_chunk_edits(&self, key: ChunkKey, data: &mut [u8]) {
        assert_eq!(data.len(), CHUNK_VOLUME);
        if let Some(chunk_edits) = self.edits.get(&key) {
            for (&(lx, y, lz), &id) in chunk_edits {
                if (y as usize) < HEIGHT_USIZE
                    && (lx as usize) < CHUNK_USIZE
                    && (lz as usize) < CHUNK_USIZE
                {
                    let i = Chunk::idx(lx as usize, y as usize, lz as usize);
                    let above = i + CHUNK_USIZE * CHUNK_USIZE;
                    // A previous build may have replaced a short clump with a
                    // solid block. Do not sprout its new tip on the building.
                    if matches!(data[i], block::TALL_GRASS | block::WATER_GRASS)
                        && data[i] != id
                        && data.get(above) == Some(&data[i])
                        && !chunk_edits.contains_key(&(lx, y + 1, lz))
                    {
                        data[above] = if waterlogged(data[i]) {
                            block::WATER
                        } else {
                            block::AIR
                        };
                    }
                    data[i] = id;
                }
            }
            // An older save may have removed the ground or the lower half of
            // a newly generated stalk. Resolve support after all edits
            // so hash-map order cannot affect any surviving upper segments.
            for &(lx, y, lz) in chunk_edits.keys() {
                if lx >= CHUNK as u8 || lz >= CHUNK as u8 {
                    continue;
                }
                for above in y as usize + 1..HEIGHT_USIZE {
                    let i = Chunk::idx(lx as usize, above, lz as usize);
                    let id = data[i];
                    if !(id == block::TALL_GRASS || waterlogged(id) || is_floating_plant(id))
                        || has_support(id, data[i - CHUNK_USIZE * CHUNK_USIZE])
                    {
                        break;
                    }
                    data[i] = if waterlogged(id) {
                        block::WATER
                    } else {
                        block::AIR
                    };
                }
            }
        }
    }

    /// Accept terrain from a worker only once. Include edits made during generation.
    pub fn insert_generated_chunk(
        &mut self,
        key: ChunkKey,
        generated: impl Into<GeneratedChunk>,
    ) -> bool {
        let GeneratedChunk {
            mut data,
            water_colors,
            mut trees,
            wild,
        } = generated.into();
        let (cx, cz) = key;
        if self.chunks.contains_key(&key) || data.len() != CHUNK_VOLUME {
            return false;
        }
        // Old saves may contain a single cut at the base, before trees had
        // owners. Never regenerate an unreachable crown above that cut.
        if !self.edits.is_empty() {
            let mut missing = HashMap::new();
            trees.retain(|&index, part| {
                let removed = *missing.entry(part.base).or_insert_with(|| {
                    let (x, y, z) = part.base;
                    let (k, lx, lz) = Self::chunk_of(x, z);
                    self.edits
                        .get(&k)
                        .is_some_and(|cells| cells.contains_key(&(lx as u8, y as u16, lz as u8)))
                });
                if removed {
                    data[index as usize] = block::AIR;
                }
                !removed
            });
        }
        self.apply_chunk_edits(key, &mut data);
        let mut torches = Vec::new();
        // An edit always supersedes the procedural owner, even when it
        // replaces a log with a log of exactly the same species.
        if let Some(edits) = self.edits.get(&key) {
            for (&(x, y, z), &id) in edits {
                let i = Chunk::idx(x as usize, y as usize, z as usize);
                if x >= CHUNK as u8 || z >= CHUNK as u8 || i >= CHUNK_VOLUME {
                    continue;
                }
                let pos = (cx * CHUNK + x as i32, y as i32, cz * CHUNK + z as i32);
                if id == block::TORCH {
                    torches.push(pos);
                }
                trees.remove(&(i as u16));
                if let Some(part) = self.planted.get(&pos) {
                    trees.insert(i as u16, *part);
                }
            }
        }
        let mut chunk = Chunk::new(cx, cz, data);
        chunk.water_colors = water_colors;
        chunk.trees = trees;
        for (base @ (x, y, z), tree) in wild {
            let (_, lx, lz) = Self::chunk_of(x, z);
            if self
                .edits
                .get(&key)
                .is_some_and(|cells| cells.contains_key(&(lx as u8, y as u16, lz as u8)))
            {
                continue;
            }
            let i = Chunk::idx(lx, y as usize, lz);
            if is_sapling_block(chunk.data[i])
                || chunk
                    .trees
                    .get(&(i as u16))
                    .is_some_and(|node| node.base == base)
            {
                chunk.register_wild_tree(i, tree);
            }
        }
        self.map_columns.insert(key, chunk.snapshot_map_column());
        self.chunks.insert(key, chunk);
        self.harden_wet_cement(key);
        self.recheck_torches(key, torches);
        self.init_chunk_light(key);
        self.seed_cross_chunk_light(key);
        // Mark already-meshed cardinal neighbors dirty so chunk-edge AO & face culling stay seamless
        for (dcx, dcz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let neighbor = self.chunk_key(cx + dcx, cz + dcz);
            self.harden_wet_cement(neighbor);
            if let Some(n) = self.chunks.get_mut(&neighbor) {
                if n.mesh_revision > 0 {
                    n.mesh_dirty = true;
                }
            }
        }
        true
    }

    pub fn evict_far_chunks(
        &mut self,
        center_cx: i32,
        center_cz: i32,
        keep_radius: i32,
    ) -> Vec<ChunkKey> {
        let mut removed = Vec::new();
        let keys: Vec<ChunkKey> = self
            .chunks
            .keys()
            .copied()
            .filter(|&k| {
                let (cx, cz) = self.chunk_image(k, (center_cx, center_cz));
                (cx - center_cx).abs() > keep_radius || (cz - center_cz).abs() > keep_radius
            })
            .collect();
        for key in keys {
            if let Some(c) = self.chunks.remove(&key) {
                self.map_columns
                    .entry(key)
                    .or_insert_with(|| c.snapshot_map_column());
                for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let neighbor = self.chunk_key(key.0 + dx, key.1 + dz);
                    if let Some(n) = self.chunks.get_mut(&neighbor) {
                        n.mesh_dirty = true;
                    }
                }
                removed.push(key);
            }
        }
        removed
    }

    pub fn get_block_raw(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        if !(0..HEIGHT).contains(&wy) {
            return block::AIR;
        }
        let (cx_w, cz_w) = self.canonical_xz(wx, wz);
        let (ckey, lx, lz) = Self::chunk_of(cx_w, cz_w);
        if let Some(c) = self.chunks.get(&ckey) {
            c.data[Chunk::idx(lx, wy as usize, lz)]
        } else {
            block::AIR
        }
    }

    pub fn get_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        if wy >= HEIGHT {
            return (15, 0);
        }
        if wy < 0 {
            return (0, 0);
        }
        let (cx_w, cz_w) = self.canonical_xz(wx, wz);
        let (ckey, lx, lz) = Self::chunk_of(cx_w, cz_w);
        if let Some(c) = self.chunks.get(&ckey) {
            let i = Chunk::idx(lx, wy as usize, lz);
            (c.sky_light[i], c.block_light[i])
        } else {
            (15, 0)
        }
    }

    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, id: u8, meta_val: u8) {
        self.change_block((wx, wy, wz), id, meta_val, false);
    }

    pub(crate) fn has_support_at(&self, id: u8, pos: BlockPos) -> bool {
        self.has_support_with_meta(id, pos, 0)
    }

    pub(crate) fn has_support_with_meta(&self, id: u8, (x, y, z): BlockPos, meta: u8) -> bool {
        if id == block::TORCH {
            if let Some((dx, dz)) = torch_wall_dir(meta) {
                let wall = self.get_block_raw(x - dx, y, z - dz);
                return block_def(wall).is_full_cube()
                    && !(is_log_block(wall) && self.tree_part((x - dx, y, z - dz)).is_some());
            }
        }
        let below = self.get_block_raw(x, y - 1, z);
        if matches!(id, block::TALL_GRASS | block::WATER_GRASS) && below == id {
            let ground = self.get_block_raw(x, y - 2, z);
            return ground != id && has_support(id, ground);
        }
        if id == block::TORCH {
            match below {
                block::OAK_SLAB => return self.get_meta(x, y - 1, z) & 8 != 0,
                block::OAK_TRAPDOOR | block::IRON_TRAPDOOR => {
                    // Only the closed, upper panel reaches the foot of the torch.
                    return self.get_meta(x, y - 1, z) & (8 | 4) == 8;
                }
                _ => {}
            }
        }
        // Tapered trunks and branches share their block ID with full, placed logs.
        has_support(id, below)
            && !(matches!(id, block::TORCH | block::SNOW_LAYER)
                && is_log_block(below)
                && self.tree_part((x, y - 1, z)).is_some())
    }

    pub(crate) fn change_block(
        &mut self,
        pos @ (wx, wy, wz): BlockPos,
        id: u8,
        meta_val: u8,
        wild_growth: bool,
    ) {
        if !(0..HEIGHT).contains(&wy) {
            return;
        }
        // Placing into even a lone cell of flowing water displaces the water.
        let (id, meta_val) = match concrete_for_cement(id) {
            Some(concrete)
                if is_water(self.get_block_raw(wx, wy, wz)) || self.touches_water(pos) =>
            {
                (concrete, 0)
            }
            _ => (id, meta_val),
        };
        let old = self.write_block(wx, wy, wz, id, meta_val, wild_growth);
        if is_water(id) && !is_water(old) {
            self.harden_around_water(pos);
        }
        // Opening a trapdoor can remove support without changing its ID.
        let movable_top = matches!(
            id,
            block::OAK_SLAB | block::OAK_TRAPDOOR | block::IRON_TRAPDOOR
        );
        if old == block::AIR || (old == id && !movable_top) {
            return;
        }
        if block_def(old).is_full_cube() && !block_def(id).is_full_cube() {
            self.check_wall_torches(pos);
        }
        self.check_stack((wx, wy + 1, wz));
    }

    pub(crate) fn check_stack(&mut self, (wx, start_y, wz): BlockPos) {
        // Walk the affected column, including plants on falling sand and both halves of a door.
        for y in start_y..HEIGHT {
            let above = self.get_block_raw(wx, y, wz);
            if above == block::AIR {
                break;
            }
            let meta = self.get_meta(wx, y, wz);
            if above == block::TORCH
                && torch_wall_dir(meta).is_some_and(|(dx, dz)| !self.cell_loaded(wx - dx, wz - dz))
            {
                break; // Recheck when the adjacent chunk loads.
            }
            let supported = if matches!(above, block::OAK_DOOR | block::IRON_DOOR) && meta & 8 != 0
            {
                self.get_block_raw(wx, y - 1, wz) == above
            } else if block_def(above).falling {
                self.get_block_raw(wx, y - 1, wz) != block::AIR
            } else {
                self.has_support_with_meta(above, (wx, y, wz), meta)
            };
            if supported {
                break;
            }
            self.detached.push(((wx, y, wz), above, meta));
            let below = if waterlogged(above) {
                block::WATER
            } else {
                block::AIR
            };
            self.write_block(wx, y, wz, below, 0, false);
            if block_def(above).is_full_cube() {
                self.check_wall_torches((wx, y, wz));
            }
        }
    }

    /// Position, original block and metadata before losing support or being washed away.
    pub fn take_detached(&mut self) -> Vec<(BlockPos, u8, u8)> {
        std::mem::take(&mut self.detached)
    }

    fn write_block(
        &mut self,
        wx: i32,
        wy: i32,
        wz: i32,
        id: u8,
        meta_val: u8,
        wild_growth: bool,
    ) -> u8 {
        let pos = surface_block(wx, wz, self.terrain.surface_size.unwrap_or_default());
        let (cx_w, cz_w) = (pos.x, pos.z);
        let meta_val = if pos.flip_z {
            mirror_block_facing(id, meta_val)
        } else {
            meta_val
        };
        let (ckey, lx, lz) = Self::chunk_of(cx_w, cz_w);
        let old_id = self.get_block_raw(cx_w, wy, cz_w);
        // Applies to flowing water and buckets alike. Lava destroys the item.
        if (id == block::WATER && old_id != block::AIR && is_water_replaceable(old_id))
            || (id == block::AIR && waterlogged(old_id))
        {
            let old_meta = self.get_meta(wx, wy, wz);
            self.detached.push(((wx, wy, wz), old_id, old_meta));
        }

        let local = (lx as u8, wy as u16, lz as u8);
        if wild_growth {
            // The forest restores the whole tree from a single stage record.
            if let Some(edits) = self.edits.get_mut(&ckey) {
                edits.remove(&local);
            }
        } else {
            self.edits.entry(ckey).or_default().insert(local, id);
        }

        if meta_val == 0 {
            self.meta.remove(&(cx_w, wy, cz_w));
        } else {
            self.meta.insert((cx_w, wy, cz_w), meta_val);
        }

        let cell = (cx_w, wy, cz_w);
        self.planted.remove(&cell);
        if is_sapling_block(id) {
            self.growing
                .insert(cell, crate::growth::GrowingTree::new(id));
        } else {
            self.growing.remove(&cell);
        }
        if !is_leaves_block(id) {
            self.persistent_leaves.remove(&(cx_w, wy, cz_w));
        }
        if (old_id == block::CHEST || old_id == block::BARREL) && id != old_id {
            self.containers.remove(&(cx_w, wy, cz_w));
        }
        if old_id == block::SIGN && id != block::SIGN {
            self.signs.remove(&(cx_w, wy, cz_w));
        }

        if let Some(c) = self.chunks.get_mut(&ckey) {
            let count = &mut c.tick_counts[wy as usize / 16];
            *count = *count - u16::from(Self::receives_random_ticks(old_id))
                + u16::from(Self::receives_random_ticks(id));
            let index = Chunk::idx(lx, wy as usize, lz);
            if c.wild_roots.remove(&(index as u16)).is_some() {
                *count -= 1;
            }
            c.trees.remove(&(index as u16));
            c.data[index] = id;
            if concrete_for_cement(id).is_some() {
                c.cement.insert(cell);
            } else if concrete_for_cement(old_id).is_some() {
                c.cement.remove(&cell);
            }
            if id != block::AIR && wy > c.max_y {
                c.max_y = wy;
            }
            c.mesh_dirty = true;
        }

        if let (Some(c), Some(cols)) = (self.chunks.get(&ckey), self.map_columns.get_mut(&ckey)) {
            let col = &mut cols[lz * CHUNK_USIZE + lx];
            if wy >= (*col >> 8) as i32 {
                *col = (0..=wy as usize)
                    .rev()
                    .find_map(|y| {
                        let id = c.data[Chunk::idx(lx, y, lz)];
                        (id != block::AIR).then_some((y as u16) << 8 | id as u16)
                    })
                    .unwrap_or_default();
            }
        }
        // Face culling needs the neighbor even where two chart edges meet.
        for (touch, dx, dz) in [
            (lx == 0, -1, 0),
            (lx == 15, 1, 0),
            (lz == 0, 0, -1),
            (lz == 15, 0, 1),
        ] {
            if touch {
                let key = self.chunk_key(ckey.0 + dx, ckey.1 + dz);
                if let Some(n) = self.chunks.get_mut(&key) {
                    n.mesh_dirty = true;
                }
            }
        }

        if light_opacity(old_id) != light_opacity(id) || light_emit(old_id) != light_emit(id) {
            self.light_dirty.insert(ckey);
        }
        old_id
    }

    pub fn init_chunk_light(&mut self, key: ChunkKey) {
        let Some(c) = self.chunks.get_mut(&key) else {
            return;
        };
        let max_y = (c.max_y as usize).min(HEIGHT_USIZE - 1);
        c.sky_light.fill(0);
        c.block_light.fill(0);

        // Above max_y: full sky light
        if max_y + 1 < HEIGHT_USIZE {
            let start = (max_y + 1) * 256;
            c.sky_light[start..].fill(15);
        }

        // Top-down vertical sky pass
        for lz in 0..16 {
            for lx in 0..16 {
                let mut lv = 15u8;
                for y in (0..=max_y).rev() {
                    let i = Chunk::idx(lx, y, lz);
                    let op = light_opacity(c.data[i]);
                    if op >= 15 {
                        break;
                    }
                    lv = lv.saturating_sub(op);
                    c.sky_light[i] = lv;
                }
            }
        }

        // Local horizontal BFS for sky light
        let mut sky_q: VecDeque<(usize, usize, usize)> = VecDeque::new();
        let mut blk_q: VecDeque<(usize, usize, usize)> = VecDeque::new();
        for y in 0..=max_y {
            for lz in 0..16 {
                for lx in 0..16 {
                    let i = Chunk::idx(lx, y, lz);
                    let sl = c.sky_light[i];
                    if sl > 1 {
                        let has_darker = (lx > 0 && c.sky_light[i - 1] + 1 < sl)
                            || (lx < 15 && c.sky_light[i + 1] + 1 < sl)
                            || (lz > 0 && c.sky_light[i - 16] + 1 < sl)
                            || (lz < 15 && c.sky_light[i + 16] + 1 < sl);
                        if has_darker {
                            sky_q.push_back((lx, y, lz));
                        }
                    }
                    let em = light_emit(c.data[i]);
                    if em > 0 {
                        c.block_light[i] = em;
                        blk_q.push_back((lx, y, lz));
                    }
                }
            }
        }

        Self::bfs_local(&c.data, &mut c.sky_light, &mut sky_q, max_y);
        // The highest torch can illuminate air above the chunk's tallest block.
        Self::bfs_local(
            &c.data,
            &mut c.block_light,
            &mut blk_q,
            (max_y + 14).min(HEIGHT_USIZE - 1),
        );
        c.light_ready = true;
    }

    fn bfs_local(
        data: &[u8],
        light: &mut [u8],
        q: &mut VecDeque<(usize, usize, usize)>,
        max_y: usize,
    ) {
        while let Some((lx, y, lz)) = q.pop_front() {
            let lv = light[Chunk::idx(lx, y, lz)];
            if lv <= 1 {
                continue;
            }
            let dirs: [(isize, isize, isize); 6] = [
                (-1, 0, 0),
                (1, 0, 0),
                (0, -1, 0),
                (0, 1, 0),
                (0, 0, -1),
                (0, 0, 1),
            ];
            for (dx, dy, dz) in dirs {
                let nx = lx as isize + dx;
                let ny = y as isize + dy;
                let nz = lz as isize + dz;
                if !(0..16).contains(&nx) || !(0..16).contains(&nz) || ny < 0 || ny as usize > max_y
                {
                    continue;
                }
                let ni = Chunk::idx(nx as usize, ny as usize, nz as usize);
                let op = light_opacity(data[ni]).max(1);
                let nl = lv.saturating_sub(op);
                if nl > light[ni] {
                    light[ni] = nl;
                    q.push_back((nx as usize, ny as usize, nz as usize));
                }
            }
        }
    }

    pub fn seed_cross_chunk_light(&mut self, key: ChunkKey) {
        let mut sky_q: VecDeque<(i32, i32, i32)> = VecDeque::new();
        let mut blk_q: VecDeque<(i32, i32, i32)> = VecDeque::new();
        let (cx, cz) = key;
        let Some(current) = self.chunks.get(&key) else {
            return;
        };

        for (dcx, dcz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let nkey = self.chunk_key(cx + dcx, cz + dcz);
            let Some(neighbor) = self.chunks.get(&nkey) else {
                continue;
            };
            let top = (current.max_y.max(neighbor.max_y) + 14).min(HEIGHT - 1);
            for k in 0..16 {
                let (ax, az, bx, bz) = match (dcx, dcz) {
                    (-1, 0) => (cx * 16, cz * 16 + k, cx * 16 - 1, cz * 16 + k),
                    (1, 0) => (cx * 16 + 15, cz * 16 + k, cx * 16 + 16, cz * 16 + k),
                    (0, -1) => (cx * 16 + k, cz * 16, cx * 16 + k, cz * 16 - 1),
                    _ => (cx * 16 + k, cz * 16 + 15, cx * 16 + k, cz * 16 + 16),
                };
                // Resolve the reflected neighbor once per column, not twice
                // for every voxel on both faces of every relit chunk.
                let (_, alx, alz) = Self::chunk_of(ax, az);
                let (nx, nz) = self.canonical_xz(bx, bz);
                let (_, blx, blz) = Self::chunk_of(nx, nz);
                let a = Chunk::idx(alx, 0, alz);
                let b = Chunk::idx(blx, 0, blz);
                for y in 0..=top {
                    let layer = y as usize * 256;
                    let (sa, ba) = (current.sky_light[a + layer], current.block_light[a + layer]);
                    let (sb, bb) = (
                        neighbor.sky_light[b + layer],
                        neighbor.block_light[b + layer],
                    );
                    if sa > sb + 1 {
                        sky_q.push_back((ax, y, az));
                    } else if sb > sa + 1 {
                        sky_q.push_back((bx, y, bz));
                    }
                    if ba > bb + 1 {
                        blk_q.push_back((ax, y, az));
                    } else if bb > ba + 1 {
                        blk_q.push_back((bx, y, bz));
                    }
                }
            }
        }
        self.propagate_global_light(&mut sky_q, true);
        self.propagate_global_light(&mut blk_q, false);
    }

    fn propagate_global_light(&mut self, q: &mut VecDeque<(i32, i32, i32)>, is_sky: bool) {
        while let Some((x, y, z)) = q.pop_front() {
            let (sl, bl) = self.get_light(x, y, z);
            let lv = if is_sky { sl } else { bl };
            if lv <= 1 {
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
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                if !(0..HEIGHT).contains(&ny) {
                    continue;
                }
                let (cx, cz) = self.canonical_xz(nx, nz);
                let (ckey, lx, lz) = Self::chunk_of(cx, cz);
                let Some(c) = self.chunks.get_mut(&ckey) else {
                    continue;
                };
                let i = Chunk::idx(lx, ny as usize, lz);
                let op = light_opacity(c.data[i]).max(1);
                let nl = lv.saturating_sub(op);
                let dst = if is_sky {
                    &mut c.sky_light[i]
                } else {
                    &mut c.block_light[i]
                };
                if nl > *dst {
                    *dst = nl;
                    c.mesh_dirty = true;
                    q.push_back((nx, ny, nz));
                }
            }
        }
    }

    pub fn relight_dirty(&mut self) {
        if self.light_dirty.is_empty() {
            return;
        }
        let dirty: Vec<ChunkKey> = self.light_dirty.drain().collect();
        let mut region = HashSet::new();
        for (cx, cz) in dirty {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let k = self.chunk_key(cx + dx, cz + dz);
                    if self.chunks.contains_key(&k) {
                        region.insert(k);
                    }
                }
            }
        }
        // Propagation temporarily darkens the whole halo. Only invalidate
        // otherwise clean meshes when their final lighting actually changed.
        let mut clean = Vec::new();
        for &k in &region {
            let c = &self.chunks[&k];
            if !c.mesh_dirty {
                clean.push((k, c.sky_light.clone(), c.block_light.clone()));
            }
            self.init_chunk_light(k);
        }
        for &k in &region {
            self.seed_cross_chunk_light(k);
        }
        for (k, sky, block) in clean {
            let c = self.chunks.get_mut(&k).unwrap();
            c.mesh_dirty = c.sky_light != sky || c.block_light != block;
        }
    }

    /// Finds a dry solid spawn point near `(HOME_X, HOME_Z)`.
    pub fn find_spawn(&mut self) -> (f32, f32, f32) {
        self.ensure_chunk(0, 0);
        let sea = self.terrain.config.sea_level;
        for r in (0i32..=32).step_by(2) {
            for dz in (-r..=r).step_by(2) {
                for dx in (-r..=r).step_by(2) {
                    if r > 0 && dx.abs() < r && dz.abs() < r {
                        continue;
                    }
                    let wx = HOME_X + dx;
                    let wz = HOME_Z + dz;
                    let (ckey, _, _) = Self::chunk_of(wx, wz);
                    self.ensure_chunk(ckey.0, ckey.1);
                    for y in (sea.max(10)..HEIGHT - 3).rev() {
                        let b = self.get_block_raw(wx, y, wz);
                        let def = block_def(b);
                        if def.solid
                            && !def.liquid
                            && !def.foliage
                            && !crate::block_ids::is_log_block(b)
                        {
                            let a1 = self.get_block_raw(wx, y + 1, wz);
                            let a2 = self.get_block_raw(wx, y + 2, wz);
                            if (a1 == block::AIR || a1 == block::SNOW_LAYER) && a2 == block::AIR {
                                return (wx as f32 + 0.5, (y + 1) as f32, wz as f32 + 0.5);
                            }
                            break;
                        }
                    }
                }
            }
        }
        let col = self.terrain.column_at(HOME_X, HOME_Z);
        (
            HOME_X as f32 + 0.5,
            (col.height + 2) as f32,
            HOME_Z as f32 + 0.5,
        )
    }

    /// Pick an open sight line when arriving on a new surface.
    pub fn spawn_heading(&self, [x, y, z]: [f32; 3]) -> f32 {
        let mut best = (0, 0.0);
        for i in 0..16 {
            let yaw = i as f32 * std::f32::consts::TAU / 16.0;
            let mut score = 0;
            for j in -2..=2i32 {
                let (sx, sz) = (yaw + j as f32 * 0.22).sin_cos();
                for d in 1..=7 {
                    let wx = (x - sx * d as f32).floor() as i32;
                    let wz = (z - sz * d as f32).floor() as i32;
                    if block_def(self.get_block_raw(wx, y as i32 + 1, wz)).solid {
                        break;
                    }
                    score += 3 - j.abs();
                }
            }
            if score > best.0 {
                best = (score, yaw);
            }
        }
        best.1
    }

    /// Returns all grouped biome/region labels available on this planet for two-level biome teleportation.
    pub fn available_regions(&self) -> &'static [RegionGroup] {
        regions_for_planet_type(self.terrain.config.planet_type)
    }

    /// Searches for the nearest `(wx, wz, distance)` matching `target_region` on this planet.
    /// Mirrors web `findNearestRegion`:
    /// - Direct lookup for rare flower fields and waterfall micro-biomes
    /// - Stage 1: multi-step concentric rings around player
    /// - Stage 2: global latitude-band scan on spherical planets (so cross-climate-zone teleport always succeeds)
    /// - Stage 3: local refinement around the best hit
    pub fn find_nearest_region(
        &self,
        from_x: f32,
        from_z: f32,
        target_region: &str,
    ) -> Option<(i32, i32, i32)> {
        self.find_region_excluding(from_x, from_z, target_region, &RegionMask::default())
    }

    fn find_region_excluding(
        &self,
        from_x: f32,
        from_z: f32,
        target_region: &str,
        excluded: &RegionMask,
    ) -> Option<(i32, i32, i32)> {
        if target_region == "花海" {
            // The global search grid can step over an entire meadow. Aim
            // for a verified core and measure through the nearest chart image.
            let size = f64::from(self.terrain.surface_size?);
            let (sx, sz) = (f64::from(from_x), f64::from(from_z));
            return self
                .terrain
                .flower_fields
                .iter()
                .filter(|site| !excluded.contains(site.x, site.z))
                .map(|site| {
                    let p = nearest_surface_point(
                        site.x as f64 + 0.5,
                        site.z as f64 + 0.5,
                        sx,
                        sz,
                        size,
                    );
                    let distance = (p.x - sx).hypot(p.z - sz).round() as i32;
                    (site.x, site.z, distance)
                })
                .min_by_key(|&(_, _, distance)| (distance < 32, distance));
        }
        if self.terrain.config.generation.has_continents()
            && self.terrain.config.planet_type == crate::planets::PlanetType::Life
            && matches!(target_region, "热带海洋" | "温带海洋" | "冰封海洋")
        {
            if let Some(hit) = self.find_open_ocean(from_x, from_z, target_region, excluded) {
                return Some(hit);
            }
        }
        self.find_nearest_region_inner(from_x, from_z, target_region, true, excluded)
    }

    /// Prefer a true offshore landing, even if a nearby bay shares the biome.
    /// Search from the closest suitable latitude instead of scanning the planet.
    fn find_open_ocean(
        &self,
        x: f32,
        z: f32,
        region: &str,
        excluded: &RegionMask,
    ) -> Option<(i32, i32, i32)> {
        // Aim for open water over at least 4,096 blocks, twice the diameter
        // of the maximum view. Smaller moons can fall back to a local bay.
        const RADIUS: i32 = 2048;
        let t = &self.terrain;
        let size = t.surface_size?;
        let half = size / 2;
        let start = surface_block(x.floor() as i32, z.floor() as i32, size);
        let (min, max) = match region {
            "热带海洋" => (0.0, 0.27),
            "温带海洋" => (0.325, 0.65),
            "冰封海洋" => (0.705, 1.0),
            _ => return None,
        };
        let low = if min == 0.0 {
            0
        } else {
            (min * half as f64) as i32 + RADIUS
        };
        let high = (max * half as f64) as i32 - RADIUS;
        if high < low {
            return None;
        }
        let sea = t.config.sea_level;
        let min_depth = if t.config.generation.has_deep_oceans() {
            DEEP_OCEAN_DEPTH
        } else {
            32
        };
        let clear = |x: i32, z: i32| {
            // Cheap rejection on the rim before inspecting the full disk. The
            // underlying bed also works for frozen oceans covered with ice.
            let wet = |dx, dz| t.life_polar_unfrozen_height_at(x + dx, z + dz) <= sea - 3;
            for (a, b) in [
                (RADIUS, 0),
                (0, RADIUS),
                (1448, 1448),
                (1448, -1448),
                (RADIUS / 2, 0),
                (0, RADIUS / 2),
            ] {
                if !wet(a, b) || !wet(-a, -b) {
                    return false;
                }
            }
            for dz in (-RADIUS..=RADIUS).step_by(64) {
                for dx in (-RADIUS..=RADIUS).step_by(64) {
                    if dx * dx + dz * dz <= RADIUS * RADIUS && !wet(dx, dz) {
                        return false;
                    }
                }
            }
            true
        };
        let sign = if start.z < 0 { -1 } else { 1 };
        for hemisphere in [sign, -sign] {
            let center_z = start.z.abs().clamp(low, high) * hemisphere;
            for r in 0i32..=48 {
                let mut nearest = None;
                for j in -r..=r {
                    let wz = center_z + j * 384;
                    if !(low..=high).contains(&wz.abs()) {
                        continue;
                    }
                    for i in -r..=r {
                        if i.abs().max(j.abs()) != r {
                            continue;
                        }
                        let dx = i * 384;
                        let distance = (dx as f64).hypot((wz - start.z) as f64);
                        if distance < 32.0 || nearest.is_some_and(|(_, _, d)| distance >= d as f64)
                        {
                            continue;
                        }
                        let wx = surface_block(start.x + dx, wz, size).x;
                        if !excluded.contains(wx, wz)
                            && t.life_polar_unfrozen_height_at(wx, wz) <= sea - min_depth
                            && t.column_at(wx, wz).biome_name == region
                            && clear(wx, wz)
                        {
                            nearest = Some((wx, wz, distance.round() as i32));
                        }
                    }
                }
                if nearest.is_some() {
                    return nearest;
                }
            }
            if low == 0 {
                break;
            }
        }
        None
    }

    fn find_nearest_region_inner(
        &self,
        from_x: f32,
        from_z: f32,
        target_region: &str,
        allow_ocean_fallback: bool,
        excluded: &RegionMask,
    ) -> Option<(i32, i32, i32)> {
        let sx = from_x.floor() as i32;
        let sz = from_z.floor() as i32;
        let cur_biome = self.terrain.column_at(sx, sz).biome_name;
        let min_d2: i64 = if cur_biome == target_region {
            32 * 32
        } else {
            0
        };
        let ocean_target = allow_ocean_fallback
            && self.terrain.config.planet_type == crate::planets::PlanetType::Life
            && matches!(target_region, "热带海洋" | "温带海洋" | "冰封海洋");
        let sea = self.terrain.config.sea_level;

        // Direct lookup for waterfall micro-biomes
        if matches!(target_region, "山涧" | "瀑布崖" | "瀑布深潭") {
            let mut best_wf: Option<(i64, i32, i32)> = None;
            for wf in &self.terrain.waterfalls {
                let along = match target_region {
                    "山涧" => -2,
                    "瀑布深潭" => 3,
                    _ => 0,
                };
                let (wx, wz) = wf.point(along, 0);
                let dx = (wx - sx) as i64;
                let dz = (wz - sz) as i64;
                let d2 = dx * dx + dz * dz;
                if d2 < min_d2 || excluded.contains(wx, wz) {
                    continue;
                }
                if best_wf.map(|b| d2 < b.0).unwrap_or(true) {
                    best_wf = Some((d2, wx, wz));
                }
            }
            return best_wf.map(|(d2, wx, wz)| (wx, wz, (d2 as f64).sqrt().round() as i32));
        }

        let half_size = self.terrain.surface_size.filter(|&s| s > 0).map(|s| s / 2);

        let is_ocean_interior = |wx: i32, wz: i32| -> bool {
            if target_region == "冰封海洋" {
                if self.terrain.life_polar_unfrozen_height_at(wx, wz) > sea - 6 {
                    return false;
                }
            } else if self.terrain.height_at(wx, wz) > sea - 6 {
                return false;
            }
            let reach = 40;
            self.terrain.column_at(wx + reach, wz).biome_name == target_region
                && self.terrain.column_at(wx - reach, wz).biome_name == target_region
                && self.terrain.column_at(wx, wz + reach).biome_name == target_region
                && self.terrain.column_at(wx, wz - reach).biome_name == target_region
        };

        let mut best: Option<(i64, i32, i32)> = None;
        let consider = |wx: i32, wz: i32, best: &mut Option<(i64, i32, i32)>| {
            if let Some(hs) = half_size {
                if wx.abs() > hs || wz.abs() > hs {
                    return;
                }
            }
            let dx = (wx - sx) as i64;
            let dz = (wz - sz) as i64;
            let d2 = dx * dx + dz * dz;
            if d2 < min_d2 {
                return;
            }
            if best.map(|b| d2 >= b.0).unwrap_or(false) {
                return;
            }
            if excluded.contains(wx, wz)
                || self.terrain.column_at(wx, wz).biome_name != target_region
            {
                return;
            }
            if ocean_target && !is_ocean_interior(wx, wz) {
                return;
            }
            *best = Some((d2, wx, wz));
        };

        // Stage 1: multi-step concentric square rings
        let max_local = half_size.map(|hs| hs.min(3072)).unwrap_or(3072);
        let stages = [(256i32, 8i32), (1024, 24), (max_local, 64)];
        let mut prev_r = 0i32;
        for (max_r, step) in stages {
            if max_r <= prev_r {
                continue;
            }
            let start_r = (prev_r / step + 1) * step;
            let mut r = start_r;
            while r <= max_r {
                let mut offset = -r;
                while offset <= r {
                    consider(sx + offset, sz - r, &mut best);
                    consider(sx + offset, sz + r, &mut best);
                    if offset > -r && offset < r {
                        consider(sx - r, sz + offset, &mut best);
                        consider(sx + r, sz + offset, &mut best);
                    }
                    offset += step;
                }
                if best.is_some() {
                    break;
                }
                r += step;
            }
            if best.is_some() {
                break;
            }
            prev_r = max_r;
        }

        // Stage 2: targeted global latitude-band scan on spherical planets
        if best.is_none() {
            if let Some(hs) = half_size {
                let (lat_min, lat_max) = life_region_band(target_region).unwrap_or((0.0, 1.0));
                let z_min = (lat_min * hs as f64).floor() as i32;
                let z_max = (lat_max * hs as f64).ceil() as i32;
                // Bound the number of probes even on multi-million-block worlds.
                let step = (hs / 48).clamp(32, 128).max(hs / 256);
                let signs = if sz >= 0 { [1, -1] } else { [-1, 1] };
                for sign in signs {
                    let mut az = z_min;
                    while az <= z_max {
                        let wz = (az * sign).clamp(-hs, hs);
                        let mut wx = -hs;
                        while wx <= hs {
                            consider(wx, wz, &mut best);
                            wx += step;
                        }
                        az += step;
                    }
                    if best.is_some() {
                        break;
                    }
                }
                if best.is_none() && (lat_min > 0.0 || lat_max < 1.0) {
                    let coarse = (hs / 36).clamp(48, 160).max(hs / 192);
                    let mut wz = -hs;
                    while wz <= hs {
                        let mut wx = -hs;
                        while wx <= hs {
                            consider(wx, wz, &mut best);
                            wx += coarse;
                        }
                        wz += coarse;
                    }
                }
            }
        }

        if best.is_none() && ocean_target {
            return self.find_nearest_region_inner(from_x, from_z, target_region, false, excluded);
        }

        // Stage 3: local refinement around the best hit
        if let Some((_, bx, bz)) = best {
            for &(rad, step) in &[(48i32, 8i32), (12, 2)] {
                let mut dz = -rad;
                while dz <= rad {
                    let mut dx = -rad;
                    while dx <= rad {
                        consider(bx + dx, bz + dz, &mut best);
                        dx += step;
                    }
                    dz += step;
                }
            }
        }

        best.map(|(d2, wx, wz)| (wx, wz, (d2 as f64).sqrt().round() as i32))
    }

    /// Ensures the chunk at `(wx, wz)` is loaded and returns a safe landing `(x, y, z)`.
    pub fn find_teleport_landing(&mut self, wx: i32, wz: i32) -> (f32, f32, f32) {
        let (ckey, _, _) = Self::chunk_of(wx, wz);
        self.ensure_chunk(ckey.0, ckey.1);
        for y in (10..HEIGHT - 3).rev() {
            let b = self.get_block_raw(wx, y, wz);
            // A spring or curtain can be higher than sea level. Do not
            // continue down through the water and land in a cave below it.
            if is_water(b) {
                let above = self.get_block_raw(wx, y + 1, wz);
                if above == block::AIR || is_floating_plant(above) {
                    return (wx as f32 + 0.5, (y + 2) as f32, wz as f32 + 0.5);
                }
            }
            let def = block_def(b);
            if def.solid && !def.foliage {
                let a1 = self.get_block_raw(wx, y + 1, wz);
                let a2 = self.get_block_raw(wx, y + 2, wz);
                if (a1 == block::AIR
                    || a1 == block::SNOW_LAYER
                    || crate::block_ids::is_plant_block(a1))
                    && a2 == block::AIR
                {
                    return (wx as f32 + 0.5, (y + 1) as f32, wz as f32 + 0.5);
                }
            }
        }
        let col = self.terrain.column_at(wx, wz);
        let water = col.fluid_level(self.terrain.config.sea_level);
        (
            wx as f32 + 0.5,
            (col.height.max(water) + 2) as f32,
            wz as f32 + 0.5,
        )
    }

    /// Builds opaque, transparent/cross, and leaves meshes for chunk `(cx, cz)` with smooth lighting + AO.
    /// Note: Day/night sunlight intensity is driven dynamically by Bevy's real-time `DirectionalLight` and
    /// `AmbientLight`, so vertex colors bake only the static voxel lightfield (sky exposure, block light,
    /// face shade, and AO) — preventing chunk-border brightness seams when time of day changes.
    pub fn build_chunk_mesh(&self, cx: i32, cz: i32, _sun_factor: f32) -> Option<ChunkMeshData> {
        let mut out = ChunkMeshData::default();
        self.mesh_into(cx, cz, None, &mut out)?;
        Some(out)
    }

    pub(crate) fn mesh_into(
        &self,
        cx: i32,
        cz: i32,
        only: Option<BlockPos>,
        out: &mut ChunkMeshData,
    ) -> Option<()> {
        let address = surface_block(
            cx,
            cz,
            self.terrain.surface_size.unwrap_or_default() / CHUNK,
        );
        let c = self.chunks.get(&(address.x, address.z))?;
        let x0 = cx * CHUNK;
        let z0 = cz * CHUNK;
        let max_y = (c.max_y as usize).min(HEIGHT_USIZE - 1);

        // A face and all its corner AO samples fit inside a one-block halo.
        // Resolve the chart (including pole reflections) and hash table once per
        // column, then use the same direct offsets for blocks and both lights.
        const STRIDE: usize = CHUNK_USIZE + 2;
        let columns: [_; STRIDE * STRIDE] = std::array::from_fn(|i| {
            let (x, z) =
                self.canonical_xz(x0 + (i % STRIDE) as i32 - 1, z0 + (i / STRIDE) as i32 - 1);
            let (key, x, z) = Self::chunk_of(x, z);
            self.chunks
                .get(&key)
                .map(|chunk| (chunk, Chunk::idx(x, 0, z)))
        });
        let column_index = |x: i32, z: i32| (z - z0 + 1) as usize * STRIDE + (x - x0 + 1) as usize;
        let sample = |x: i32, y: i32, z: i32| {
            if !(0..HEIGHT).contains(&y) {
                return (block::AIR, if y < 0 { 0 } else { 15 }, 0);
            }
            let index = column_index(x, z);
            let Some((chunk, col)) = columns[index] else {
                return (block::AIR, 15, 0);
            };
            let i = col + y as usize * CHUNK_USIZE * CHUNK_USIZE;
            let id = chunk.data[i];
            // Expose the entire shell when a tree separates from its neighbors.
            let id = if only.is_some_and(|base| {
                chunk
                    .trees
                    .get(&(i as u16))
                    .is_none_or(|part| part.base != base)
            }) {
                block::AIR
            } else {
                id
            };
            (id, chunk.sky_light[i], chunk.block_light[i])
        };
        // Cache the last visible layer per column. A water surface can share
        // all four corners with its neighbors, even across a chunk boundary.
        let mut water_cache = [(-1, [0.0; 4]); STRIDE * STRIDE];
        let mut water_tint_at = |x, y, z, top: bool| {
            let mut column_tint = |x, z| {
                let i = column_index(x, z);
                if water_cache[i].0 != y {
                    let mut depth = 1;
                    while depth < WATER_TINT_DEPTH && is_water(sample(x, y - depth, z).0) {
                        depth += 1;
                    }
                    let color = columns[i]
                        .and_then(|(chunk, col)| chunk.water_colors.get(col).copied())
                        .unwrap_or_else(|| self.terrain.column_at(x, z).water_color);
                    water_cache[i] = (y, color.surface_tint(depth));
                }
                water_cache[i].1
            };
            if !top {
                return column_tint(x, z);
            }
            // Only water at this level contributes. At least the face being
            // drawn touches this corner, including when it holds a plant.
            let mut sum = [0.0; 4];
            let mut count = 0.0;
            for (sx, sz) in [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)] {
                if is_water(sample(sx, y, sz).0) {
                    for (channel, value) in sum.iter_mut().zip(column_tint(sx, sz)) {
                        *channel += value;
                    }
                    count += 1.0;
                }
            }
            sum.map(|v| v / count)
        };
        let definitions = &*crate::blocks::BLOCKS;
        let block_def = |id: u8| &definitions[id as usize];

        const AO_F: [f32; 4] = [0.50, 0.68, 0.84, 1.0];
        // Face definitions: (dir, shade, role, corners in [0..1] CCW looking from outside)
        type Face = ([i32; 3], f32, FaceRole, [[f32; 3]; 4], [[i32; 3]; 2]);
        const FACES: [Face; 6] = [
            // -X
            (
                [-1, 0, 0],
                0.65,
                FaceRole::Side,
                [
                    [0.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [0.0, 1.0, 0.0],
                    [0.0, 1.0, 1.0],
                ],
                [[0, 0, 1], [0, 1, 0]],
            ),
            // +X
            (
                [1, 0, 0],
                0.65,
                FaceRole::Side,
                [
                    [1.0, 0.0, 1.0],
                    [1.0, 0.0, 0.0],
                    [1.0, 1.0, 1.0],
                    [1.0, 1.0, 0.0],
                ],
                [[0, 0, -1], [0, 1, 0]],
            ),
            // -Y
            (
                [0, -1, 0],
                0.50,
                FaceRole::Bottom,
                [
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [1.0, 0.0, 1.0],
                ],
                [[1, 0, 0], [0, 0, 1]],
            ),
            // +Y
            (
                [0, 1, 0],
                1.00,
                FaceRole::Top,
                [
                    [0.0, 1.0, 1.0],
                    [1.0, 1.0, 1.0],
                    [0.0, 1.0, 0.0],
                    [1.0, 1.0, 0.0],
                ],
                [[1, 0, 0], [0, 0, -1]],
            ),
            // -Z
            (
                [0, 0, -1],
                0.82,
                FaceRole::Side,
                [
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    [1.0, 1.0, 0.0],
                    [0.0, 1.0, 0.0],
                ],
                [[-1, 0, 0], [0, 1, 0]],
            ),
            // +Z
            (
                [0, 0, 1],
                0.82,
                FaceRole::Side,
                [
                    [0.0, 0.0, 1.0],
                    [1.0, 0.0, 1.0],
                    [0.0, 1.0, 1.0],
                    [1.0, 1.0, 1.0],
                ],
                [[1, 0, 0], [0, 1, 0]],
            ),
        ];

        let tint = |shade: f32, ao: f32| {
            let v = shade * ao;
            [v, v, v, 1.0]
        };

        // Sample the root's biome once per jungle tree in this mesh, even
        // when the root is across a chunk boundary or the tree is falling.
        let mut jungle_foliage = HashMap::new();
        let min_y = only.map_or(0, |base| base.1 as usize);
        for y in min_y..=max_y {
            for lz in 0..CHUNK_USIZE {
                for lx in 0..CHUNK_USIZE {
                    let data_z = if address.flip_z {
                        CHUNK_USIZE - 1 - lz
                    } else {
                        lz
                    };
                    let index = Chunk::idx(lx, y, data_z);
                    let id = c.data[index];
                    if id == block::AIR {
                        continue;
                    }
                    let def = block_def(id);
                    let wx = x0 + lx as i32;
                    let wy = y as i32;
                    let wz = z0 + lz as i32;

                    if only.is_some() || is_log_block(id) {
                        let part = c.trees.get(&(index as u16));
                        if only.is_some_and(|base| part.is_none_or(|p| p.base != base)) {
                            continue;
                        }
                        if let Some(&part) = part.filter(|_| is_log_block(id)) {
                            self.mesh_wood(&mut out.opaque, (wx, wy, wz), id, part, only.is_some());
                            continue;
                        }
                    }

                    // Cross-quad vegetation / torch
                    if def.cross {
                        let (sl, bl) = self.get_light(wx, wy, wz);
                        let light = voxel_light(sl as f32 / 15., bl as f32 / 15., def.light);
                        if id == block::TORCH {
                            let meta = self.get_meta(wx, wy, wz);
                            out.cutout.torch((wx, wy, wz), meta, light);
                            continue;
                        }
                        let [u0, mut v0, u1, mut v1] =
                            tile_uv(block_tile_index(id, FaceRole::Side));
                        let col = tint(0.95, 1.0);
                        let mut h = def.cross_height;
                        // Split one continuous blade across the two pickable cells.
                        if matches!(id, block::TALL_GRASS | block::WATER_GRASS) {
                            let lower = sample(wx, wy + 1, wz).0 == id;
                            if lower || sample(wx, wy - 1, wz).0 == id {
                                // The short grass sprite has seven empty rows at the top.
                                if id == block::TALL_GRASS {
                                    v0 += 6. / crate::textures::ATLAS_HEIGHT as f32;
                                }
                                let middle = (v0 + v1) * 0.5;
                                if lower {
                                    v0 = middle;
                                } else {
                                    v1 = middle;
                                }
                                h = if !lower && id == block::WATER_GRASS {
                                    0.88
                                } else {
                                    1.
                                };
                            }
                        }
                        let (mut fx, mut fz) = (wx as f32, wz as f32);
                        // Break up rows in dense flower fields while keeping
                        // each bloom inside the voxel that can be picked.
                        if crate::block_ids::is_flower_block(id) {
                            let (x, z) = self.canonical_xz(wx, wz);
                            if self.terrain.in_flower_field(x, z) {
                                let bits =
                                    crate::noise::hash2_u32(x, z, self.terrain.seed ^ 0x378d);
                                let [a, b, c, _] = bits.to_le_bytes();
                                let offset = |n: u8| (n as f32 / 255. - 0.5) * 0.23;
                                fx += offset(a);
                                fz += if address.flip_z {
                                    -offset(b)
                                } else {
                                    offset(b)
                                };
                                h += offset(c);
                            }
                        }
                        let floating = is_floating_plant(id);
                        let fy = wy as f32 - if floating { 0.10 } else { 0. };
                        let uvs = [[u0, v1], [u1, v1], [u0, v0], [u1, v0]];
                        let inset = if is_sapling_block(id) { 0.04 } else { 0.12 };
                        let far = 1.0 - inset;
                        // Two crossed diagonals (rendered via main-atlas alpha-cutout material with cull_mode: None)
                        if h > 0. {
                            for &(p0, p1) in &[
                                ([fx + inset, fy, fz + inset], [fx + far, fy, fz + far]),
                                ([fx + far, fy, fz + inset], [fx + inset, fy, fz + far]),
                            ] {
                                let q1 = [p0, p1, [p0[0], fy + h, p0[2]], [p1[0], fy + h, p1[2]]];
                                out.cutout.light.extend([light; 4]);
                                out.cutout
                                    .push_quad(q1, [0.0, 1.0, 0.0], uvs, [col; 4], false);
                            }
                        }
                        if matches!(
                            id,
                            block::LOTUS_ROOT | block::LOTUS_FLOWER | block::LOTUS_LEAF
                        ) {
                            out.cutout.lotus(id, [fx, fy, fz], light);
                        } else if floating {
                            // The pad sits just above the source surface (8/9).
                            let [a, b, c, d] = tile_uv(block_tile_index(id, FaceRole::Top));
                            let points = [
                                [fx, fy, fz + 1.],
                                [fx + 1., fy, fz + 1.],
                                [fx, fy, fz],
                                [fx + 1., fy, fz],
                            ];
                            out.cutout.light.extend([light; 4]);
                            out.cutout.push_quad(
                                points,
                                [0., 1., 0.],
                                [[a, d], [c, d], [a, b], [c, b]],
                                [col; 4],
                                false,
                            );
                        }
                        if !waterlogged(id) {
                            continue;
                        }
                    }
                    // The plant's cutout and its water share one cell.
                    let (id, def) = if waterlogged(id) {
                        (block::WATER, block_def(block::WATER))
                    } else {
                        (id, def)
                    };

                    // Non-full shaped blocks
                    if def.shape.is_some() {
                        let meta = self.get_meta(wx, wy, wz);
                        let boxes = get_shape_boxes(id, meta, Some(self), wx, wy, wz);
                        let pair = if id == block::CHEST {
                            get_chest_pair(self, wx, wy, wz)
                        } else {
                            None
                        };
                        let (sl, bl) = self.get_light(wx, wy, wz);
                        for b in boxes {
                            for (fi, &(dir, shade, role, corners, _)) in FACES.iter().enumerate() {
                                if (b.skip_mask & (1 << fi)) != 0 {
                                    continue;
                                }
                                let tile = if id == block::CHEST {
                                    crate::textures::chest_tile(meta, dir, pair)
                                } else {
                                    block_tile_index(id, role)
                                };
                                let [u0, v0, u1, v1] = tile_uv(tile);
                                let col = tint(shade, 1.0);
                                out.opaque.light.extend(
                                    [voxel_light(sl as f32 / 15.0, bl as f32 / 15.0, def.light); 4],
                                );
                                let mut pts = [[0.0_f32; 3]; 4];
                                for ci in 0..4 {
                                    let c0 = corners[ci];
                                    pts[ci] = [
                                        wx as f32 + if c0[0] > 0.5 { b.x1 } else { b.x0 },
                                        wy as f32 + if c0[1] > 0.5 { b.y1 } else { b.y0 },
                                        wz as f32 + if c0[2] > 0.5 { b.z1 } else { b.z0 },
                                    ];
                                }
                                let uvs = [[u0, v1], [u1, v1], [u0, v0], [u1, v0]];
                                let nrm = [dir[0] as f32, dir[1] as f32, dir[2] as f32];
                                out.opaque.push_quad(pts, nrm, uvs, [col; 4], false);
                            }
                        }
                        continue;
                    }

                    // Standard cube or fluid
                    let is_water = id == block::WATER;
                    let is_lava = id == block::LAVA;
                    let is_foliage = def.foliage;
                    let (leaf_slot, leaf_hash, leaf_tint) = if is_foliage {
                        let h = ((wx.wrapping_mul(374_761_393))
                            ^ (wy.wrapping_mul(668_265_263))
                            ^ (wz.wrapping_mul(2_147_483_647)))
                            as u32;
                        let mut slot = leaf_slot_for_block(id);
                        if id == block::JUNGLE_LEAVES {
                            if let Some(part) = c.trees.get(&(index as u16)) {
                                let foliage = jungle_foliage
                                    .entry(part.base)
                                    .or_insert_with(|| Foliage::at(&self.terrain, part.base, id));
                                slot = foliage.slot(h >> 28);
                            }
                        }
                        let shade_var = 0.95 + ((h & 255) as f32 / 255.0) * 0.10;
                        let warm_var = (((h >> 8) & 255) as f32 / 255.0 - 0.5) * 0.04;
                        (
                            slot,
                            h,
                            [
                                shade_var * (1.0 + warm_var),
                                shade_var * (1.0 + warm_var * 0.35),
                                shade_var * (1.0 - warm_var * 0.7),
                            ],
                        )
                    } else {
                        (0, 0u32, [1.0, 1.0, 1.0])
                    };
                    let mut leaf_exposed = false;
                    let mut leaf_solid_below = false;
                    let mut leaf_max_sky = 0u8;
                    let mut leaf_max_blk = 0u8;

                    let target = if is_foliage {
                        &mut out.leaves
                    } else if def.transparent && !is_lava {
                        &mut out.transparent
                    } else {
                        &mut out.opaque
                    };

                    let mut fluid_h = None;

                    for &(dir, shade, role, corners, tangents) in &FACES {
                        let nx = wx + dir[0];
                        let ny = wy + dir[1];
                        let nz = wz + dir[2];
                        let (nb, f_sky, f_blk) = sample(nx, ny, nz);
                        let ndef = block_def(nb);

                        // Face culling
                        let nb_full_opaque = !ndef.transparent
                            && !ndef.foliage
                            && ndef.shape.is_none()
                            && !(is_log_block(nb) && self.tree_part((nx, ny, nz)).is_some());
                        let mut leaf_shell = true;
                        if is_foliage {
                            if nb_full_opaque {
                                if dir[1] == -1 {
                                    leaf_solid_below = true;
                                }
                                continue;
                            }
                            if ndef.foliage {
                                if (dir[0] + dir[1] + dir[2]) <= 0 {
                                    continue;
                                }
                                leaf_shell = false;
                            } else {
                                leaf_exposed = true;
                            }
                        } else if def.transparent {
                            if nb == id
                                || (is_water && waterlogged(nb))
                                || (is_glass_block(id) && is_glass_block(nb))
                            {
                                continue;
                            }
                            // Beyond the full-mesh boundary, the distant mesh
                            // continues the sea at the same level. A missing
                            // column is not an air pocket. Its vertical face
                            // would blend over the ocean all the way to the bed.
                            if is_water && dir[1] == 0 && wy <= self.terrain.config.sea_level {
                                let index = column_index(nx, nz);
                                if columns[index].is_none() {
                                    continue;
                                }
                            }
                            if nb_full_opaque && !((is_water || is_lava) && dir == [0, 1, 0]) {
                                continue;
                            }
                        } else if nb_full_opaque {
                            continue;
                        }

                        let [u0, v0, u1, v1] = if is_foliage {
                            leaf_cube_uv(leaf_slot)
                        } else {
                            tile_uv(block_tile_index(id, role))
                        };
                        let uvs = [[u0, v1], [u1, v1], [u0, v0], [u1, v0]];
                        let nrm = [dir[0] as f32, dir[1] as f32, dir[2] as f32];
                        let face_shade = if is_foliage {
                            0.78 + shade * 0.22
                        } else {
                            shade
                        };

                        let mut pts = [[0.0_f32; 3]; 4];
                        let mut cols = [[1.0_f32; 4]; 4];
                        let mut aos = [3u8; 4];
                        let mut lights = [[0.0; 2]; 4];

                        if (is_water || is_lava) && fluid_h.is_none() {
                            fluid_h = Some(fluid_corner_heights(self, wx, wy, wz, id));
                        }
                        if is_foliage && leaf_shell {
                            leaf_max_sky = leaf_max_sky.max(f_sky);
                            leaf_max_blk = leaf_max_blk.max(f_blk);
                        }

                        for ci in 0..4 {
                            let cc = corners[ci];
                            let mut py = cc[1];
                            if let Some(fh) = fluid_h {
                                if py > 0.5 {
                                    let idx = (if cc[0] > 0.5 { 1 } else { 0 })
                                        + (if cc[2] > 0.5 { 2 } else { 0 });
                                    py = fh[idx];
                                }
                            }
                            pts[ci] = [wx as f32 + cc[0], wy as f32 + py, wz as f32 + cc[2]];

                            if self.smooth_lighting && !is_lava {
                                // Tangent signs for this corner: ci 0=(-,-), 1=(+,-), 2=(-,+), 3=(+,+)
                                let su = if (ci & 1) != 0 { 1 } else { -1 };
                                let sv = if (ci & 2) != 0 { 1 } else { -1 };
                                let t1 = [
                                    tangents[0][0] * su,
                                    tangents[0][1] * su,
                                    tangents[0][2] * su,
                                ];
                                let t2 = [
                                    tangents[1][0] * sv,
                                    tangents[1][1] * sv,
                                    tangents[1][2] * sv,
                                ];

                                let (b1, sl1, bl1) = sample(nx + t1[0], ny + t1[1], nz + t1[2]);
                                let (b2, sl2, bl2) = sample(nx + t2[0], ny + t2[1], nz + t2[2]);
                                let (bc, slc, blc) = sample(
                                    nx + t1[0] + t2[0],
                                    ny + t1[1] + t2[1],
                                    nz + t1[2] + t2[2],
                                );
                                let s1 = !block_def(b1).transparent;
                                let s2 = !block_def(b2).transparent;
                                let co = !block_def(bc).transparent;
                                let ao = if s1 && s2 {
                                    0
                                } else {
                                    3 - (s1 as u8 + s2 as u8 + co as u8)
                                };
                                aos[ci] = ao;

                                let mut sky_sum = f_sky as f32;
                                let mut blk_sum = f_blk as f32;
                                let mut cnt = 1.0_f32;
                                if !s1 {
                                    sky_sum += sl1 as f32;
                                    blk_sum += bl1 as f32;
                                    cnt += 1.0;
                                }
                                if !s2 {
                                    sky_sum += sl2 as f32;
                                    blk_sum += bl2 as f32;
                                    cnt += 1.0;
                                }
                                if !(s1 && s2) && !co {
                                    sky_sum += slc as f32;
                                    blk_sum += blc as f32;
                                    cnt += 1.0;
                                }
                                let l_sky = sky_sum / (cnt * 15.0);
                                let l_blk = blk_sum / (cnt * 15.0);
                                lights[ci] = voxel_light(l_sky, l_blk, def.light);
                                cols[ci] = tint(face_shade, AO_F[ao as usize]);
                            } else {
                                lights[ci] = voxel_light(
                                    f_sky as f32 / 15.0,
                                    f_blk as f32 / 15.0,
                                    def.light,
                                );
                                cols[ci] = tint(face_shade, 1.0);
                            }
                            if is_foliage {
                                for (ch, factor) in cols[ci].iter_mut().zip(leaf_tint) {
                                    *ch *= factor;
                                }
                            }
                        }
                        if is_water {
                            for (color, corner) in cols.iter_mut().zip(corners) {
                                let tint = if dir[1] == 1 {
                                    let x = wx + corner[0] as i32;
                                    let z = wz + corner[2] as i32;
                                    water_tint_at(x, wy, z, true)
                                } else {
                                    water_tint_at(wx, wy, wz, false)
                                };
                                for (channel, factor) in color.iter_mut().zip(tint) {
                                    *channel *= factor;
                                }
                            }
                        }
                        target.light.extend(lights);
                        let flip_diag = (aos[0] + aos[3]) > (aos[1] + aos[2]);
                        target.push_quad(pts, nrm, uvs, cols, flip_diag);
                    }

                    // Better Leaves fluffy crossed diagonal fronds on exposed leaf blocks
                    if is_foliage && leaf_exposed {
                        let frond_a = leaf_frond_uv(leaf_slot, false);
                        let frond_b = leaf_frond_uv(leaf_slot, true);
                        let cell_i = Chunk::idx(lx, y, data_z);
                        let f_sky = leaf_max_sky.max(c.sky_light[cell_i]) as f32 / 15.0;
                        let f_blk = leaf_max_blk.max(c.block_light[cell_i]) as f32 / 15.0;
                        let y_top = wy as f32 + 1.3125;
                        let y_bot = if leaf_solid_below {
                            wy as f32
                        } else {
                            wy as f32 - 0.1875
                        };
                        let fcx = wx as f32 + 0.5;
                        let fcz = wz as f32 + 0.5;
                        let yaw_jitter = (((leaf_hash >> 16) & 255) as f32 / 255.0 - 0.5) * 0.34;
                        let flip_a = ((leaf_hash >> 24) & 1) != 0;
                        let flip_b = ((leaf_hash >> 25) & 1) != 0;
                        let tilt_sign = if ((leaf_hash >> 26) & 1) != 0 {
                            1.0_f32
                        } else {
                            -1.0_f32
                        };

                        for &(angle, fuv, flip_u, tilt_amt, b_top, b_bot) in &[
                            (
                                std::f32::consts::FRAC_PI_4 + yaw_jitter,
                                frond_a,
                                flip_a,
                                0.08 * tilt_sign,
                                0.98_f32,
                                0.84_f32,
                            ),
                            (
                                std::f32::consts::FRAC_PI_4 * 3.0 + yaw_jitter,
                                frond_b,
                                flip_b,
                                -0.08 * tilt_sign,
                                0.96_f32,
                                0.82_f32,
                            ),
                        ] {
                            let ca = angle.cos();
                            let sa = angle.sin();
                            let px = -sa * tilt_amt;
                            let pz = ca * tilt_amt;
                            let ax = fcx - ca;
                            let az = fcz - sa;
                            let bx2 = fcx + ca;
                            let bz2 = fcz + sa;
                            let (u_l, u_r) = if flip_u {
                                (fuv.u1, fuv.u0)
                            } else {
                                (fuv.u0, fuv.u1)
                            };
                            let v_b = if leaf_solid_below {
                                fuv.v_bot_floor
                            } else {
                                fuv.v_bot_air
                            };
                            let v_t = fuv.v_top;
                            let pts = [
                                [ax - px, y_bot, az - pz],
                                [bx2 - px, y_bot, bz2 - pz],
                                [ax + px, y_top, az + pz],
                                [bx2 + px, y_top, bz2 + pz],
                            ];
                            let uvs = [[u_l, v_b], [u_r, v_b], [u_l, v_t], [u_r, v_t]];
                            let mut ct = tint(b_top, 1.0);
                            let mut cb = tint(b_bot, 1.0);
                            out.leaves.light.extend([[f_sky, f_blk]; 4]);
                            for k in 0..3 {
                                ct[k] *= leaf_tint[k];
                                cb[k] *= leaf_tint[k];
                            }
                            out.leaves.push_quad(
                                pts,
                                [0.0, 1.0, 0.0],
                                uvs,
                                [cb, cb, ct, ct],
                                false,
                            );
                        }
                    }
                }
            }
        }

        Some(())
    }
}

impl BlockAccess for World {
    fn get_block(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get_block_raw(x, y, z)
    }

    fn get_meta(&self, x: i32, y: i32, z: i32) -> u8 {
        let p = surface_block(x, z, self.terrain.surface_size.unwrap_or_default());
        let meta = self.meta.get(&(p.x, y, p.z)).copied().unwrap_or(0);
        if p.flip_z {
            mirror_block_facing(self.get_block_raw(p.x, y, p.z), meta)
        } else {
            meta
        }
    }

    fn wood_bounds(&self, x: i32, y: i32, z: i32) -> Option<crate::shapes::ShapeBox> {
        let kind = self.tree_part((x, y, z))?.kind;
        let mirrored = surface_block(x, z, self.terrain.surface_size.unwrap_or_default()).flip_z;
        if mirrored { kind.mirrored() } else { kind }.bounds()
    }

    fn surface_size(&self) -> Option<i32> {
        self.terrain.surface_size
    }
}

impl FluidWorld for World {
    fn set_block_and_meta(&mut self, x: i32, y: i32, z: i32, id: u8, meta: u8) {
        self.set_block(x, y, z, id, meta);
    }
}
