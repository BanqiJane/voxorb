//! Planted trees count down in loaded chunks. Wild trees, other plants and
//! leaf decay use the section random ticks sampled at 20 Hz.
use crate::block_ids::{
    block, is_leaves_block, is_log_block, is_plant_block, is_tree_soil_block, leaves_to_sapling,
    sapling_to_species, TreeSpeciesId, LOG_BLOCKS, SAPLING_BLOCKS,
};
use crate::blocks::BLOCKS;
use crate::noise::{hash2, hash3_u32};
use crate::surface_topology::surface_block;
use crate::terrain_common::{pick_poplar_leaves, tree_species_spec, CHUNK, HEIGHT};
use crate::trees::{tree_at_stage, Foliage, TreeCell, TreeKind, TreePart, REACH};
use crate::world::{BlockPos, Chunk, World};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

mod bone_meal;
pub use bone_meal::{BoneMealResult, ROOTED_DIRT_PERCENT};

const FACES: [BlockPos; 6] = [
    (-1, 0, 0),
    (1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
];
const LEAF_DISTANCE: u8 = 6;

enum LeafSupport {
    Log(BlockPos, u8),
    Unknown,
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeStage {
    Sapling,
    Young,
    Branching,
    /// Only for old saves with an unfinished four-sapling tree.
    Tall,
    Mature,
    Giant,
}

impl TreeStage {
    pub(crate) fn duration_secs(self) -> u32 {
        match self {
            Self::Sapling => 40,
            Self::Young => 80,
            Self::Branching => 120,
            Self::Tall | Self::Mature | Self::Giant => 0,
        }
    }

    pub fn grows_naturally(self) -> bool {
        self.duration_secs() != 0
    }

    pub fn bone_meal_percent(self) -> f64 {
        match self {
            Self::Sapling => 40.0,
            Self::Young => 30.0,
            Self::Branching => 20.0,
            Self::Tall | Self::Mature => 0.5,
            Self::Giant => 0.0,
        }
    }
}

/// Keep the seed and original base after the natural growth clock stops.
/// The giant flag is also read from legacy multi-sapling saves.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GrowingTree {
    pub stage: TreeStage,
    pub seconds_left: u32,
    #[serde(default)]
    stage_duration: u32,
    sapling: u8,
    seed: i32,
    giant: bool,
    flip_z: bool,
    /// Wild trees are reconstructed from their seed and compact stage record.
    #[serde(skip)]
    pub(crate) wild: bool,
}

impl GrowingTree {
    pub(crate) fn new(sapling: u8) -> Self {
        Self {
            stage: TreeStage::Sapling,
            seconds_left: TreeStage::Sapling.duration_secs(),
            stage_duration: TreeStage::Sapling.duration_secs(),
            sapling,
            seed: 0,
            giant: false,
            flip_z: false,
            wild: false,
        }
    }

    pub(crate) fn wild(sapling: u8, seed: i32, stage: TreeStage) -> Self {
        Self {
            stage,
            seconds_left: 0,
            stage_duration: 0,
            seed,
            wild: true,
            ..Self::new(sapling)
        }
    }

    pub fn is_wild(&self) -> bool {
        self.wild
    }

    /// Saves from before the timing change had half-length stages and
    /// stored only the time left. Preserve the completed fraction on load.
    pub(crate) fn restore_clock(mut self) -> Self {
        let duration = self.stage.duration_secs();
        // Discard the former 24-hour giant timer, even if it was already due.
        if duration == 0 {
            self.seconds_left = 0;
            self.stage_duration = 0;
            return self;
        }
        let previous = if self.stage_duration == 0 {
            duration / 2
        } else {
            self.stage_duration
        };
        if previous > 0 {
            self.seconds_left = (u64::from(self.seconds_left.min(previous)) * u64::from(duration))
                .div_ceil(u64::from(previous)) as u32;
        }
        self.stage_duration = duration;
        self
    }

    fn advance(&mut self, trigger: GrowthTrigger) -> Option<()> {
        use TreeStage::*;
        self.stage = match self.stage {
            Sapling => Young,
            Young => Branching,
            Branching if self.giant => Tall,
            Branching => Mature,
            Tall | Mature if matches!(trigger, GrowthTrigger::BoneMeal) => Giant,
            _ => return None,
        };
        self.giant |= self.stage == Giant;
        self.stage_duration = self.stage.duration_secs();
        self.seconds_left = self.stage_duration;
        Some(())
    }
}

#[derive(Clone, Copy)]
enum GrowthTrigger {
    Natural(i32),
    BoneMeal,
}

struct GrowthPlan {
    base: BlockPos,
    from: TreeStage,
    tree: GrowingTree,
    next: Vec<TreeCell>,
    obsolete: Vec<BlockPos>,
}

impl World {
    pub(crate) fn receives_random_ticks(id: u8) -> bool {
        matches!(
            id,
            block::GRASS | block::SAVANNA_GRASS | block::CROP1 | block::CROP2
        ) || is_leaves_block(id)
    }

    fn growth_at_base(&self, base @ (x, y, z): BlockPos) -> Option<&GrowingTree> {
        self.growing.get(&base).or_else(|| {
            let (key, lx, lz) = Self::chunk_of(x, z);
            if !(0..HEIGHT).contains(&y) {
                return None;
            }
            let index = Chunk::idx(lx, y as usize, lz);
            self.chunks.get(&key)?.wild_roots.get(&(index as u16))
        })
    }

    /// Terminal giants and species without a giant form need no stored timer.
    pub fn tree_stage(&self, pos: BlockPos) -> Option<TreeStage> {
        let (x, y, z) = pos;
        let base = self
            .tree_part(pos)
            .map_or_else(|| self.canonical_pos(x, y, z), |p| p.base);
        if let Some(tree) = self.growth_at_base(base) {
            return Some(tree.stage);
        }
        match self.tree_part(base)?.kind {
            TreeKind::Trunk { corner: [0, 0], .. } => Some(TreeStage::Mature),
            TreeKind::Trunk { .. } => Some(TreeStage::Giant),
            _ => None,
        }
    }

    /// Wild and older mature trees can still receive bone meal without a clock.
    pub fn tree_growth(&self, pos: BlockPos) -> Option<GrowingTree> {
        let (x, y, z) = pos;
        let base = self
            .tree_part(pos)
            .map_or_else(|| self.canonical_pos(x, y, z), |part| part.base);
        if let Some(&tree) = self.growth_at_base(base) {
            return Some(tree);
        }
        let TreeKind::Trunk { corner, .. } = self.tree_part(base)?.kind else {
            return None;
        };
        if corner != [0, 0] {
            return None;
        }
        let (x, y, z) = base;
        let log = self.get_block_raw(x, y, z);
        let sapling = SAPLING_BLOCKS[LOG_BLOCKS.iter().position(|&id| id == log)?];
        if !tree_species_spec(sapling_to_species(sapling)?).can_giant {
            return None;
        }
        Some(GrowingTree {
            stage: TreeStage::Mature,
            seconds_left: 0,
            stage_duration: 0,
            seed: self.terrain.seed,
            ..GrowingTree::new(sapling)
        })
    }

    /// Planted trees retain their countdowns. Wild trees only participate
    /// when their unique base is sampled by a section random tick.
    fn tick_trees(&mut self, tick: u64, wild: Option<BlockPos>) {
        if tick % 20 == 19 {
            let mut due = Vec::new();
            let queued: HashSet<_> = self.due_trees.iter().copied().collect();
            for (&base @ (x, _, z), tree) in &mut self.growing {
                if !tree.stage.grows_naturally()
                    || self
                        .chunks
                        .get(&Self::chunk_of(x, z).0)
                        .is_none_or(|c| c.mesh_revision == 0)
                {
                    continue;
                }
                tree.seconds_left = tree.seconds_left.saturating_sub(1);
                if tree.seconds_left == 0 && !queued.contains(&base) {
                    due.push(base);
                }
            }
            due.sort_unstable();
            self.due_trees.extend(due);
        }
        // Bound both the queue work and the resulting lighting changes. A
        // blocked planting must not keep a sampled wild tree from growing.
        let seed = self.terrain.seed ^ tick as i32;
        if let Some(base) = self.due_trees.pop_front() {
            if self
                .growing
                .get(&base)
                .is_some_and(|tree| tree.stage.grows_naturally() && tree.seconds_left == 0)
                && self.cell_loaded(base.0, base.2)
                && self.grow_sapling(base, seed)
            {
                return;
            }
        }
        if let Some(base) = wild {
            self.grow_sapling(base, seed);
        }
    }

    /// Natural growth stops at maturity, even for explicit single-step updates.
    pub fn grow_sapling(&mut self, pos: BlockPos, seed: i32) -> bool {
        let Some(plan) = self.plan_growth(pos, GrowthTrigger::Natural(seed)) else {
            return false;
        };
        self.apply_growth(plan);
        true
    }

    /// Inspect the actual crown before widening a mature trunk. Procedural
    /// trees and old plantings need not match the current generation recipe.
    fn crown_positions(&self, base: BlockPos) -> Option<Vec<BlockPos>> {
        let range = |n: i32| (n - REACH).div_euclid(CHUNK)..=(n + REACH).div_euclid(CHUNK);
        let mut positions = Vec::new();
        for cz in range(base.2) {
            for cx in range(base.0) {
                let key = self.chunk_key(cx, cz);
                let chunk = self.chunks.get(&key)?;
                for (&index, part) in &chunk.trees {
                    if part.base == base {
                        let i = i32::from(index);
                        positions.push((
                            key.0 * CHUNK + i % 16,
                            i / 256,
                            key.1 * CHUNK + i / 16 % 16,
                        ));
                    }
                }
            }
        }
        Some(positions)
    }

    fn plan_growth(&self, pos @ (x, y, z): BlockPos, trigger: GrowthTrigger) -> Option<GrowthPlan> {
        let size = self.terrain.surface_size.unwrap_or_default();
        let id = self.get_block_raw(x, y, z);
        let (base, mut tree) = if sapling_to_species(id).is_some() {
            // Each new sapling grows independently, even in a 2x2 planting.
            let p = surface_block(x, z, size);
            (
                (p.x, y, p.z),
                GrowingTree {
                    seed: match trigger {
                        GrowthTrigger::Natural(seed) => seed,
                        GrowthTrigger::BoneMeal => self.terrain.seed ^ y,
                    },
                    flip_z: p.flip_z,
                    ..self
                        .growth_at_base((p.x, y, p.z))
                        .copied()
                        .filter(|clock| clock.wild)
                        .unwrap_or_else(|| GrowingTree::new(id))
                },
            )
        } else {
            let part = self.tree_part(pos)?;
            let tree = self.tree_growth(pos)?;
            if matches!(tree.stage, TreeStage::Sapling | TreeStage::Giant) {
                return None;
            }
            (part.base, tree)
        };
        let (rx, y, rz) = base;
        if tree.wild {
            // Match the procedural tree on both sides of every chart seam.
            tree.seed = self.terrain.seed;
            tree.flip_z = false;
        }
        let species = sapling_to_species(tree.sapling)?;
        let spec = tree_species_spec(species);
        let prev = tree.stage;
        let widening = prev == TreeStage::Mature;
        if widening && tree.giant {
            return None;
        }
        tree.advance(trigger)?;
        if tree.giant && !spec.can_giant {
            return None;
        }
        let (lo, hi) = if tree.giant {
            (spec.giant_min, spec.giant_max)
        } else {
            (spec.min_trunk, spec.max_trunk)
        };
        let height_seed = if tree.wild {
            tree.seed ^ 0x6529
        } else {
            tree.seed
        };
        let height = lo + (hash2(rx, rz, height_seed) * (hi - lo + 1) as f64) as i32;
        let old = if widening {
            self.crown_positions(base)?
        } else {
            Vec::new()
        };
        let leaves = (species == TreeSpeciesId::Poplar).then(|| {
            old.iter()
                .find_map(|&(xx, yy, zz)| {
                    let id = self.get_block_raw(xx, yy, zz);
                    is_leaves_block(id).then_some(id)
                })
                .unwrap_or_else(|| pick_poplar_leaves(hash2(rx, rz, tree.seed ^ 0x4b93)))
        });
        let foliage = Foliage::at(&self.terrain, base, leaves.unwrap_or(spec.leaves));
        let make = |stage| {
            tree_at_stage(
                species,
                (rx, y - 1, rz),
                height,
                tree.seed,
                tree.giant,
                foliage,
                stage,
            )
        };
        let next = make(tree.stage);
        if next.is_empty() || next.iter().any(|c| c.y >= HEIGHT - 2) {
            return None;
        }
        let sign = if tree.flip_z { -1 } else { 1 };
        let old = if widening {
            old
        } else {
            let mut cells = Vec::new();
            for c in make(prev) {
                if c.kind == TreeKind::Root {
                    continue;
                }
                let p = self.canonical_pos(rx + c.dx, c.y, rz + sign * c.dz);
                if !self.cell_loaded(p.0, p.2) {
                    return None;
                }
                if self.tree_part(p).is_some_and(|part| part.base == base) {
                    cells.push(p);
                }
            }
            cells
        };
        // Never relocate the original trunk. Try each of its four possible
        // corners, validating the entire new footprint and canopy before edits.
        let width = i32::from(tree.giant);
        let fits = |&(sx, sz): &(i32, i32)| {
            for dx in 0..=width {
                for dz in 0..=width {
                    let (xx, zz) = (rx + sx * dx, rz + sz * dz);
                    if !is_tree_soil_block(self.get_block_raw(xx, y - 1, zz)) {
                        return false;
                    }
                    if prev != TreeStage::Sapling
                        && (!widening || (dx == 0 && dz == 0))
                        && (self.get_block_raw(xx, y, zz) != spec.log
                            || self.tree_part((xx, y, zz)).is_none_or(|p| p.base != base))
                    {
                        return false;
                    }
                }
            }
            next.iter().all(|c| {
                let (xx, zz) = (rx + c.dx * sx, rz + c.dz * sz);
                if !self.cell_loaded(xx, zz) {
                    return false;
                }
                if c.kind == TreeKind::Root {
                    return true;
                }
                let cur = self.get_block_raw(xx, c.y, zz);
                matches!(cur, block::AIR | block::SNOW_LAYER)
                    || is_plant_block(cur)
                    || (prev == TreeStage::Sapling && (xx, c.y, zz) == base && cur == tree.sapling)
                    || (prev != TreeStage::Sapling
                        && self
                            .tree_part((xx, c.y, zz))
                            .is_some_and(|p| p.base == base))
            })
        };
        let (sx, sz) = [(1, sign), (-1, sign), (1, -sign), (-1, -sign)]
            .into_iter()
            .take(if widening { 4 } else { 1 })
            .find(fits)?;
        let mut next = next;
        let mut occupied = HashSet::with_capacity(next.len());
        for cell in &mut next {
            if sx < 0 {
                cell.dx = -cell.dx;
                cell.kind = cell.kind.mirrored_x();
            }
            if cell.kind != TreeKind::Root {
                occupied.insert(self.canonical_pos(rx + cell.dx, cell.y, rz + sz * cell.dz));
            }
        }
        tree.flip_z = sz < 0;
        let obsolete = old.into_iter().filter(|p| !occupied.contains(p)).collect();
        Some(GrowthPlan {
            base,
            from: prev,
            tree,
            next,
            obsolete,
        })
    }

    fn apply_growth(&mut self, plan: GrowthPlan) {
        let GrowthPlan {
            base,
            tree,
            next,
            obsolete,
            ..
        } = plan;
        let (rx, _, rz) = base;
        let size = self.terrain.surface_size.unwrap_or_default();
        let sign = if tree.flip_z { -1 } else { 1 };
        for (xx, yy, zz) in obsolete {
            // A rising wild crown uncovers the same grass tip that terrain
            // generation would place when rebuilding this stage on reload.
            let pos = (xx, yy, zz);
            let uncovered = if tree.wild
                && self.get_block_raw(xx, yy - 1, zz) == block::TALL_GRASS
                && self.terrain.double_grass_at(xx, zz)
                && self.has_support_at(block::TALL_GRASS, pos)
            {
                block::TALL_GRASS
            } else {
                block::AIR
            };
            self.change_block(pos, uncovered, 0, tree.wild);
        }
        for c in next {
            let (xx, zz) = (rx + c.dx, rz + sign * c.dz);
            if c.kind == TreeKind::Root {
                let soil = self.get_block_raw(xx, c.y, zz);
                if soil != block::ROOTED_DIRT
                    && is_tree_soil_block(soil)
                    && !crate::block_ids::is_water(self.get_block_raw(xx, c.y + 1, zz))
                {
                    self.change_block((xx, c.y, zz), c.id, 0, tree.wild);
                }
                continue;
            }
            self.change_block((xx, c.y, zz), c.id, 0, tree.wild);
            let p = surface_block(xx, zz, size);
            let kind = if p.flip_z != tree.flip_z {
                c.kind.mirrored()
            } else {
                c.kind
            };
            self.register_tree_part((p.x, c.y, p.z), TreePart { base, kind }, tree.wild);
            // A branch may have replaced a leaf cube under an attachment.
            if is_log_block(c.id) {
                self.check_wall_torches((xx, c.y, zz));
                self.check_stack((xx, c.y + 1, zz));
            }
        }
        if tree.wild {
            self.terrain.forest.record(base, tree.stage);
            if tree.stage.grows_naturally() {
                let (key, lx, lz) = Self::chunk_of(rx, rz);
                self.chunks
                    .get_mut(&key)
                    .unwrap()
                    .register_wild_tree(Chunk::idx(lx, base.1 as usize, lz), tree);
            }
            return;
        }
        let terminal = tree.stage == TreeStage::Giant
            || (tree.stage == TreeStage::Mature
                && sapling_to_species(tree.sapling)
                    .is_none_or(|id| !tree_species_spec(id).can_giant));
        if !terminal {
            self.growing.insert(base, tree);
        }
    }

    fn register_tree_part(&mut self, pos @ (x, y, z): BlockPos, part: TreePart, wild: bool) {
        if !wild {
            self.planted.insert(pos, part);
        }
        let (key, lx, lz) = Self::chunk_of(x, z);
        let index = Chunk::idx(lx, y as usize, lz);
        self.chunks
            .get_mut(&key)
            .unwrap()
            .trees
            .insert(index as u16, part);
    }

    fn leaf_support(&self, pos: BlockPos) -> LeafSupport {
        let mut seen = HashSet::from([pos]);
        let mut queue = VecDeque::from([(pos, 0)]);
        let mut support = LeafSupport::Missing;
        while let Some(((x, y, z), d)) = queue.pop_front() {
            if d >= LEAF_DISTANCE {
                continue;
            }
            for (dx, dy, dz) in FACES {
                let p = self.canonical_pos(x + dx, y + dy, z + dz);
                if !seen.insert(p) {
                    continue;
                }
                // An unloaded neighbor defers decay but cannot support new growth.
                if !self.cell_loaded(p.0, p.2) {
                    support = LeafSupport::Unknown;
                    continue;
                }
                let id = self.get_block_raw(p.0, p.1, p.2);
                if is_log_block(id) {
                    return LeafSupport::Log(p, d + 1);
                }
                if is_leaves_block(id) {
                    queue.push_back((p, d + 1));
                }
            }
        }
        support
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
            _ if is_leaves_block(id)
                && !self.persistent_leaves.contains(&pos)
                && matches!(self.leaf_support(pos), LeafSupport::Missing) =>
            {
                self.set_block(x, y, z, block::AIR, 0);
                if hash2(x, z, seed) < 0.15 {
                    return leaves_to_sapling(id);
                }
            }
            _ => {}
        }
        None
    }

    pub fn random_tick(&mut self, tick: u64, center: (i32, i32)) -> Vec<(BlockPos, u8)> {
        let mut wild: Option<(u32, BlockPos)> = None;
        let mut candidates = Vec::new();
        for (&key, c) in &self.chunks {
            if c.mesh_revision == 0 {
                continue;
            }
            let image = self.chunk_image(key, center);
            // Only the inner 9x9 chunks simulate wild growth, regardless of view distance.
            let nearby = !c.wild_roots.is_empty()
                && (image.0 - center.0).abs().max((image.1 - center.1).abs()) <= 4;
            for (section, &n) in c.tick_counts.iter().enumerate() {
                if n == 0 {
                    continue;
                }
                for sample in 0..3 {
                    let seed = self.terrain.seed ^ (tick as i32).wrapping_mul(0x37973);
                    let bits = hash3_u32(key.0, section as i32 * 3 + sample, key.1, seed);
                    let i = section * 4096 + (bits as usize & 4095);
                    if i >= c.data.len() {
                        continue;
                    }
                    if !Self::receives_random_ticks(c.data[i]) {
                        if nearby
                            && (is_log_block(c.data[i])
                                || crate::block_ids::is_sapling_block(c.data[i]))
                            && c.wild_roots.contains_key(&(i as u16))
                        {
                            let pos = (
                                key.0 * 16 + (i & 15) as i32,
                                (i >> 8) as i32,
                                key.1 * 16 + ((i >> 4) & 15) as i32,
                            );
                            // Upper bits break ties independently of hash map iteration order.
                            wild = wild.max(Some((bits >> 12, pos)));
                        }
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
        self.tick_trees(tick, wild.map(|(_, pos)| pos));
        candidates.sort_unstable();
        candidates
            .into_iter()
            .filter_map(|(pos, seed, image)| self.tick_plant(pos, seed).map(|sap| (image, sap)))
            .collect()
    }
}
