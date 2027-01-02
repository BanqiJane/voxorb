//! Water & lava cellular fluid simulation, reactions (obsidian/cobble/stone), corner heights, and currents.

use crate::block_ids::{block, is_sapling_block};
use crate::planets::WaterColor;
use crate::shapes::BlockAccess;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, VecDeque};

pub const WATER_MAX_LEVEL: u8 = 7;
pub const LAVA_MAX_LEVEL: u8 = 3;
pub const FLUID_FALLING: u8 = 8;
pub const WATER_TICK_MS: u64 = 250;
pub const LAVA_TICK_MS: u64 = 1500;

/// The atlas supplies nearly white wave detail with 209/255 alpha. Both mesh
/// resolutions apply the same linear tint. Water becomes opaque at 24 blocks
/// to hide the differently lit seabeds, but keeps darkening out to the trenches.
const OPAQUE_DEPTH: i32 = 24;
pub const WATER_TINT_DEPTH: i32 = 100;

pub fn water_tint(depth: i32) -> [f32; 4] {
    WaterColor::OCEAN.surface_tint(depth)
}

impl WaterColor {
    pub fn surface_tint(self, depth: i32) -> [f32; 4] {
        let t = (depth as f32 / OPAQUE_DEPTH as f32).clamp(0.0, 1.0);
        let shallow = (1.0 - t).powi(2);
        let deep = ((depth - OPAQUE_DEPTH) as f32 / (WATER_TINT_DEPTH - OPAQUE_DEPTH) as f32)
            .clamp(0.0, 1.0);
        // Approximate display RGB in linear light. Give river channels a
        // green deep end so increasing depth alone cannot turn them blue.
        let [r, g, b] = self.rgb().map(|v| v * v);
        let fresh = self.fresh_weight();
        let clarity = 0.46 + 0.15 * self.swamp_weight();
        let shade =
            |surface, basin, trench| basin + (surface - basin) * shallow + (trench - basin) * deep;
        [
            shade(r, 0.012, 0.004),
            shade(g, 0.125 + 0.04 * fresh, 0.027),
            shade(b, 0.36 - 0.23 * fresh, 0.125),
            (1.0 - clarity * shallow) * (255.0 / 209.0),
        ]
    }
}

/// Plants rooted in source water keep both the current and surface continuous.
#[inline]
fn fluid_cell<W: BlockAccess + ?Sized>(world: &W, x: i32, y: i32, z: i32) -> u8 {
    let id = world.get_block(x, y, z);
    if crate::block_ids::waterlogged(id) {
        block::WATER
    } else {
        id
    }
}

#[inline]
pub fn is_water_replaceable(id: u8) -> bool {
    matches!(
        id,
        block::AIR | block::SNOW_LAYER | block::CROP1 | block::CROP2 | block::CROP3 | block::TORCH
    ) || is_sapling_block(id)
        || crate::block_ids::is_plant_block(id)
        || crate::block_ids::is_floating_plant(id)
}

#[inline]
pub fn is_fluid_support_solid(id: u8) -> bool {
    id > 0
        && !crate::block_ids::is_water(id)
        && id != block::LAVA
        && id != block::SIGN
        && !is_water_replaceable(id)
}

#[inline]
pub fn fluid_max_level(fluid: u8) -> u8 {
    if fluid == block::LAVA {
        LAVA_MAX_LEVEL
    } else {
        WATER_MAX_LEVEL
    }
}

#[inline]
pub fn fluid_tick_ms(fluid: u8) -> u64 {
    if fluid == block::LAVA {
        LAVA_TICK_MS
    } else {
        WATER_TICK_MS
    }
}

#[inline]
pub fn fluid_top_height(fluid: u8, meta: u8, above_same: bool) -> f32 {
    if above_same || meta == FLUID_FALLING {
        return 1.0;
    }
    if fluid == block::LAVA {
        let lv = meta.min(LAVA_MAX_LEVEL);
        ((8.0 - (lv as f32) * 2.0) / 9.0).max(2.0 / 9.0)
    } else {
        let lv = meta.min(WATER_MAX_LEVEL);
        ((8.0 - lv as f32) / 9.0).max(1.0 / 9.0)
    }
}

/// Computes smoothed heights for the 4 top corners `(00, 10, 01, 11)` of a fluid block.
pub fn fluid_corner_heights<W: BlockAccess + ?Sized>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    fluid: u8,
) -> [f32; 4] {
    let own = fluid_top_height(
        fluid,
        world.get_meta(x, y, z),
        fluid_cell(world, x, y + 1, z) == fluid,
    );
    let corner = |cx: i32, cz: i32| -> f32 {
        let mut sum = 0.0;
        let mut cnt = 0;
        for ox in 0..=1 {
            for oz in 0..=1 {
                let nx = x + cx + ox - 1;
                let nz = z + cz + oz - 1;
                if fluid_cell(world, nx, y, nz) == fluid {
                    let h = fluid_top_height(
                        fluid,
                        world.get_meta(nx, y, nz),
                        fluid_cell(world, nx, y + 1, nz) == fluid,
                    );
                    if h >= 0.999 {
                        return 1.0;
                    }
                    sum += h;
                    cnt += 1;
                }
            }
        }
        if cnt > 0 {
            sum / cnt as f32
        } else {
            own
        }
    };
    [corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1)]
}

/// Computes horizontal flow push vector `(vx, vz)` at `(x, y, z)` for `fluid`.
pub fn fluid_current<W: BlockAccess + ?Sized>(
    world: &W,
    x: i32,
    y: i32,
    z: i32,
    fluid: u8,
) -> Option<(f32, f32)> {
    if fluid_cell(world, x, y, z) != fluid {
        return None;
    }
    let max_lv = fluid_max_level(fluid) as i32;
    let eff = |m: u8| -> i32 {
        if m == FLUID_FALLING {
            max_lv + 1
        } else {
            (m as i32).min(max_lv)
        }
    };
    let my = eff(world.get_meta(x, y, z));
    let mut fx = 0.0_f32;
    let mut fz = 0.0_f32;
    let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for (dx, dz) in dirs {
        let nb = fluid_cell(world, x + dx, y, z + dz);
        if nb == fluid {
            let n = eff(world.get_meta(x + dx, y, z + dz));
            let diff = (n - my).signum();
            fx += (dx * diff) as f32;
            fz += (dz * diff) as f32;
        } else if is_water_replaceable(nb) && my < max_lv {
            fx += dx as f32;
            fz += dz as f32;
        }
    }
    let len = (fx * fx + fz * fz).sqrt();
    if len < 1e-4 {
        return None;
    }
    let strength = if fluid == block::LAVA { 0.55 } else { 1.4 };
    Some((fx / len * strength, fz / len * strength))
}

/// Trait for fluid simulator mutations on a voxel world.
pub trait FluidWorld: BlockAccess {
    fn set_block_and_meta(&mut self, x: i32, y: i32, z: i32, id: u8, meta: u8);
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct FluidEvent {
    time_ms: u64,
    seq: u64,
    x: i32,
    y: i32,
    z: i32,
    fluid: u8,
}

impl Ord for FluidEvent {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap by time_ms, then seq
        other
            .time_ms
            .cmp(&self.time_ms)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for FluidEvent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Default)]
pub struct WaterSim {
    heap: BinaryHeap<FluidEvent>,
    scheduled: HashMap<(u8, i32, i32, i32), u64>,
    seq: u64,
}

impl WaterSim {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schedule(&mut self, x: i32, y: i32, z: i32, fluid: u8, at_ms: u64) {
        if !(1..crate::terrain_common::HEIGHT - 1).contains(&y) {
            return;
        }
        let key = (fluid, x, y, z);
        if let Some(&prev) = self.scheduled.get(&key) {
            if prev <= at_ms {
                return;
            }
        }
        self.scheduled.insert(key, at_ms);
        self.seq += 1;
        self.heap.push(FluidEvent {
            time_ms: at_ms,
            seq: self.seq,
            x,
            y,
            z,
            fluid,
        });
    }

    pub fn on_block_change<W: FluidWorld>(
        &mut self,
        world: &mut W,
        x: i32,
        y: i32,
        z: i32,
        now_ms: u64,
    ) {
        let id = fluid_cell(world, x, y, z);
        if id == block::WATER {
            self.check_lava_reactions(world, x, y, z);
            if fluid_cell(world, x, y, z) == block::WATER {
                self.schedule(x, y, z, block::WATER, now_ms + 50);
            }
        } else if id == block::LAVA {
            self.check_lava_reactions(world, x, y, z);
            if fluid_cell(world, x, y, z) == block::LAVA {
                self.schedule(x, y, z, block::LAVA, now_ms + 150);
            }
        }

        let neighbors = [
            (0, 1, 0),
            (0, -1, 0),
            (1, 0, 0),
            (-1, 0, 0),
            (0, 0, 1),
            (0, 0, -1),
        ];
        for (dx, dy, dz) in neighbors {
            let nx = x + dx;
            let ny = y + dy;
            let nz = z + dz;
            let nb = fluid_cell(world, nx, ny, nz);
            if nb == block::WATER || nb == block::LAVA {
                self.schedule(nx, ny, nz, nb, now_ms + fluid_tick_ms(nb));
            }
        }
        // Also schedule self if air/replaceable and adjacent to fluid
        if is_water_replaceable(id) {
            for (dx, dy, dz) in neighbors {
                let nb = fluid_cell(world, x + dx, y + dy, z + dz);
                if nb == block::WATER || nb == block::LAVA {
                    self.schedule(x, y, z, nb, now_ms + fluid_tick_ms(nb));
                }
            }
        }
    }

    fn check_lava_reactions<W: FluidWorld>(&mut self, world: &mut W, x: i32, y: i32, z: i32) {
        let id = fluid_cell(world, x, y, z);
        if id == block::WATER {
            // Water touching lava
            for (dx, dy, dz) in [(0, -1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                if fluid_cell(world, nx, ny, nz) == block::LAVA {
                    let lmeta = world.get_meta(nx, ny, nz);
                    let result = if lmeta == 0 {
                        block::OBSIDIAN
                    } else {
                        block::COBBLE
                    };
                    world.set_block_and_meta(nx, ny, nz, result, 0);
                }
            }
        } else if id == block::LAVA {
            // Lava falling onto water -> stone
            if fluid_cell(world, x, y - 1, z) == block::WATER {
                world.set_block_and_meta(x, y - 1, z, block::STONE, 0);
            }
            // Lava touching water on top or sides -> obsidian (if source) or cobble
            for (dx, dy, dz) in [(0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)] {
                if fluid_cell(world, x + dx, y + dy, z + dz) == block::WATER {
                    let lmeta = world.get_meta(x, y, z);
                    let result = if lmeta == 0 {
                        block::OBSIDIAN
                    } else {
                        block::COBBLE
                    };
                    world.set_block_and_meta(x, y, z, result, 0);
                    return;
                }
            }
        }
    }

    pub fn process<W: FluidWorld>(&mut self, world: &mut W, now_ms: u64, force: bool) -> usize {
        let limit = if force { 500_000 } else { 4096 };
        let mut steps = 0;
        while steps < limit {
            let Some(top) = self.heap.peek() else {
                break;
            };
            if !force && top.time_ms > now_ms {
                break;
            }
            let ev = self.heap.pop().unwrap();
            let key = (ev.fluid, ev.x, ev.y, ev.z);
            if let Some(&sched_t) = self.scheduled.get(&key) {
                if sched_t != ev.time_ms {
                    continue;
                }
                self.scheduled.remove(&key);
            }
            self.step_cell(world, ev.x, ev.y, ev.z, ev.fluid, ev.time_ms);
            steps += 1;
        }
        steps
    }

    fn step_cell<W: FluidWorld>(
        &mut self,
        world: &mut W,
        x: i32,
        y: i32,
        z: i32,
        fluid: u8,
        now_ms: u64,
    ) {
        let other = if fluid == block::WATER {
            block::LAVA
        } else {
            block::WATER
        };
        let cur_id = fluid_cell(world, x, y, z);
        let cur_meta = if cur_id == fluid {
            Some(world.get_meta(x, y, z))
        } else {
            None
        };

        // Reaction when lava flows into water
        if fluid == block::LAVA && cur_id == block::WATER {
            if fluid_cell(world, x, y + 1, z) == block::LAVA {
                world.set_block_and_meta(x, y, z, block::STONE, 0);
            } else {
                world.set_block_and_meta(x, y, z, block::COBBLE, 0);
            }
            return;
        }
        // Reaction when water flows into lava
        if fluid == block::WATER && cur_id == block::LAVA {
            let result = if world.get_meta(x, y, z) == 0 {
                block::OBSIDIAN
            } else {
                block::COBBLE
            };
            world.set_block_and_meta(x, y, z, result, 0);
            return;
        }

        if cur_meta.is_none() && !is_water_replaceable(cur_id) {
            return;
        }

        // Source block stays source and spreads
        if cur_meta == Some(0) {
            self.spread(world, (x, y, z), fluid, 0, now_ms);
            return;
        }

        let target = self.compute_target_level(world, x, y, z, fluid, other);

        match (cur_meta, target) {
            (Some(old_m), None) => {
                // Drain
                let _ = old_m;
                world.set_block_and_meta(x, y, z, block::AIR, 0);
                self.schedule_neighbors(world, x, y, z, fluid, now_ms);
            }
            (None, Some(new_m)) => {
                world.set_block_and_meta(x, y, z, fluid, new_m);
                self.check_lava_reactions(world, x, y, z);
                if fluid_cell(world, x, y, z) == fluid {
                    self.spread(world, (x, y, z), fluid, new_m, now_ms);
                }
            }
            (Some(old_m), Some(new_m)) => {
                if old_m != new_m {
                    world.set_block_and_meta(x, y, z, fluid, new_m);
                    self.schedule_neighbors(world, x, y, z, fluid, now_ms);
                }
                self.spread(world, (x, y, z), fluid, new_m, now_ms);
            }
            (None, None) => {}
        }
    }

    fn compute_target_level<W: FluidWorld>(
        &self,
        world: &W,
        x: i32,
        y: i32,
        z: i32,
        fluid: u8,
        other: u8,
    ) -> Option<u8> {
        let max_lv = fluid_max_level(fluid);
        let above_same = fluid_cell(world, x, y + 1, z) == fluid;
        let above_source = above_same && world.get_meta(x, y + 1, z) == 0;

        let mut adj_sources = 0u8;
        let mut best: Option<u8> = None;

        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = x + dx;
            let nz = z + dz;
            if fluid_cell(world, nx, y, nz) != fluid {
                continue;
            }
            let nm = world.get_meta(nx, y, nz);
            if nm == 0 {
                adj_sources += 1;
            }
            // Non-source neighbor pouring downward does not feed horizontally
            if nm != 0 {
                let nb_below = fluid_cell(world, nx, y - 1, nz);
                if is_water_replaceable(nb_below)
                    || nb_below == other
                    || (nb_below == fluid && world.get_meta(nx, y - 1, nz) != 0)
                {
                    continue;
                }
            }
            let cand = if nm == 0 || nm == FLUID_FALLING {
                1
            } else {
                nm + 1
            };
            if cand <= max_lv {
                best = Some(best.map_or(cand, |b| b.min(cand)));
            }
        }

        // Infinite water rule (water only, never lava)
        if fluid == block::WATER {
            let below = fluid_cell(world, x, y - 1, z);
            let supported = is_fluid_support_solid(below)
                || (below == block::WATER && world.get_meta(x, y - 1, z) == 0);
            if supported && (adj_sources >= 2 || (adj_sources >= 1 && above_source)) {
                return Some(0);
            }
        }

        if above_same {
            return Some(FLUID_FALLING);
        }

        best
    }

    fn spread<W: FluidWorld>(
        &mut self,
        world: &W,
        (x, y, z): (i32, i32, i32),
        fluid: u8,
        meta: u8,
        now_ms: u64,
    ) {
        let tick = fluid_tick_ms(fluid);
        let other = if fluid == block::WATER {
            block::LAVA
        } else {
            block::WATER
        };
        let below = fluid_cell(world, x, y - 1, z);
        if is_water_replaceable(below) || below == other {
            self.schedule(x, y - 1, z, fluid, now_ms + tick);
            if meta != 0 {
                return;
            }
        }
        if meta != 0 && below == fluid && world.get_meta(x, y - 1, z) != 0 {
            return;
        }
        let max_lv = fluid_max_level(fluid);
        let out = if meta == 0 || meta == FLUID_FALLING {
            1
        } else {
            meta + 1
        };
        if out > max_lv {
            return;
        }

        let search_r = if fluid == block::LAVA { 2 } else { 4 };
        let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        let mut weights = [u8::MAX; 4];
        let mut min_w = u8::MAX;

        for (i, &(dx, dz)) in dirs.iter().enumerate() {
            let nx = x + dx;
            let nz = z + dz;
            let nb = fluid_cell(world, nx, y, nz);
            if !is_water_replaceable(nb) && nb != fluid && nb != other {
                continue;
            }
            let w = self.flow_weight(world, (nx, y, nz), fluid, other, search_r);
            weights[i] = w;
            min_w = min_w.min(w);
        }

        for (i, &(dx, dz)) in dirs.iter().enumerate() {
            if weights[i] == min_w && min_w < u8::MAX {
                self.schedule(x + dx, y, z + dz, fluid, now_ms + tick);
            }
        }
    }

    fn flow_weight<W: FluidWorld>(
        &self,
        world: &W,
        (sx, y, sz): (i32, i32, i32),
        fluid: u8,
        other: u8,
        max_dist: u8,
    ) -> u8 {
        let mut q = VecDeque::new();
        let mut visited = Vec::with_capacity(32);
        q.push_back((sx, sz, 0u8));
        visited.push((sx, sz));

        while let Some((cx, cz, dist)) = q.pop_front() {
            let below = fluid_cell(world, cx, y - 1, cz);
            if is_water_replaceable(below) || below == fluid || below == other {
                return dist;
            }
            if dist >= max_dist {
                continue;
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = cx + dx;
                let nz = cz + dz;
                if visited.contains(&(nx, nz)) {
                    continue;
                }
                let nb = fluid_cell(world, nx, y, nz);
                if is_water_replaceable(nb) || nb == fluid || nb == other {
                    visited.push((nx, nz));
                    q.push_back((nx, nz, dist + 1));
                }
            }
        }
        max_dist + 1
    }

    fn schedule_neighbors<W: FluidWorld>(
        &mut self,
        world: &W,
        x: i32,
        y: i32,
        z: i32,
        fluid: u8,
        now_ms: u64,
    ) {
        let tick = fluid_tick_ms(fluid);
        for (dx, dy, dz) in [(0, -1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)] {
            let nx = x + dx;
            let ny = y + dy;
            let nz = z + dz;
            if fluid_cell(world, nx, ny, nz) == fluid {
                self.schedule(nx, ny, nz, fluid, now_ms + tick);
            }
        }
    }
}
