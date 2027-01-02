//! Shared column sampling, cave carving and six-connected ore veins.
use super::{
    ColumnSample, PlanetTerrain, PlanetType, LAVA_LEVEL, TUNNEL_MIN_Y, TUNNEL_SETS, TUNNEL_WALL,
};
use crate::block_ids::block;
use crate::noise::{hash2, hash3, lerp, ColumnNoise3D, Mulberry32};
use crate::surface_topology::surface_block;
use crate::terrain_common::{CHUNK, CHUNK_USIZE, DEPTH, HEIGHT};

const WATER_BED_ROOF: i32 = 6;
const MIN_DRY_CAVE_DEPTH: i32 = 16;
const LIFE_DIAMOND_MAX_Y: i32 = 60;
const LIFE_DIAMOND_SHARE: f64 = 0.012;
const LIFE_GOLD_FRACTION: f64 = 0.4;
const LIFE_EXTRA_COAL_SHARE: f64 = 0.025;
const RIDGE_COAL_CHANCE: f64 = 0.035;
const MOUTH_COAL_CHANCE: f64 = 0.10;
// Most chunks have no closed depression at the sampled height or below.
const POOL_ATTEMPT_CHANCE: f64 = 0.32;
const MAX_POOL_VOLUME: usize = 48;
const LAYER: usize = CHUNK_USIZE * CHUNK_USIZE;

/// Flood a candidate depression without writing to the chunk. Reject the whole
/// basin if it spills into an unloaded neighbor, a shaft or the base lava lake.
fn contained_pool(data: &[u8], start: usize, cells: &mut Vec<usize>) -> bool {
    let surface = start / LAYER * LAYER;
    // Include at most two layers under the pool's surface.
    let bottom = (surface - 2 * LAYER).max((LAVA_LEVEL + 1) as usize * LAYER);
    let mut exposed = 0;
    let mut bank = false;
    cells.clear();
    cells.push(start);
    let mut cursor = 0;
    while cursor < cells.len() {
        let i = cells[cursor];
        cursor += 1;
        let x = i % CHUNK_USIZE;
        let z = i % LAYER / CHUNK_USIZE;
        if x == 0 || x == CHUNK_USIZE - 1 || z == 0 || z == CHUNK_USIZE - 1 {
            return false;
        }
        if i >= surface && data[i + LAYER] == block::AIR {
            exposed += 1;
        }
        for j in [
            i - 1,
            i + 1,
            i - CHUNK_USIZE,
            i + CHUNK_USIZE,
            i - LAYER,
            i + LAYER,
        ] {
            if j >= surface + LAYER {
                continue;
            }
            match data[j] {
                id if id == block::LAVA || crate::block_ids::is_water(id) => return false,
                block::AIR if cells.contains(&j) => {}
                block::AIR => {
                    if j < bottom || cells.len() >= MAX_POOL_VOLUME {
                        return false;
                    }
                    cells.push(j);
                }
                _ => {
                    bank |= j >= surface
                        && data[j + LAYER] == block::AIR
                        && data[j + 2 * LAYER] == block::AIR;
                }
            }
        }
    }
    exposed >= 5 && bank
}

struct Field {
    main: ColumnNoise3D,
    seam: Option<(ColumnNoise3D, f64)>,
}
impl Field {
    fn sample(&mut self, y: i32) -> f64 {
        let a = self.main.sample(y as f64);
        match &mut self.seam {
            Some((b, t)) => lerp(a, b.sample(y as f64), *t),
            None => a,
        }
    }
}

struct RockColumn {
    cave: Field,
    cavern: Field,
    pillars: Field,
    tubes: [(Field, Field, f64); 3],
}

impl RockColumn {
    fn new(t: &PlanetTerrain, x: i32, z: i32) -> Self {
        let seam = t.longitude_blend(x);
        let field = |scale: f64, vertical: f64, ox: f64, oy: f64, oz: f64, seed: i32| {
            let build = |x: i32| {
                ColumnNoise3D::new(
                    x as f64 * scale + ox,
                    z as f64 * scale + oz,
                    vertical,
                    oy,
                    t.seed ^ seed,
                )
            };
            Field {
                main: build(x),
                seam: (seam > 0.0).then(|| (build(x - t.surface_size.unwrap()), seam)),
            }
        };
        Self {
            cave: field(0.057, 0.085, 0.0, 0.0, 0.0, 0x8034),
            cavern: field(0.018, 0.030, 0.0, 0.0, 0.0, 0x4c71),
            pillars: field(0.070, 0.009, 0.0, 0.0, 0.0, 0xb462),
            tubes: TUNNEL_SETS.map(|p| {
                (
                    field(p.scale, p.y_scale, p.ax, p.ay, p.az, p.a_salt),
                    field(p.scale, p.y_scale, p.bx, p.by, p.bz, p.b_salt),
                    p.band,
                )
            }),
        }
    }

    fn in_cavern(&mut self, y: i32, ceiling: i32, detail: f64, limit: f64) -> bool {
        // Taper large halls near the roof and bedrock so their footprints
        // don't turn into flat ceilings or entire lakes of lava.
        let edge = (1.0 - y.min(ceiling - y) as f64 / 20.0).max(0.0);
        let hall = lerp(detail, self.cavern.sample(y), 0.8) - 0.32 * edge * edge;
        if hall <= limit {
            return false;
        }
        // This field varies slowly with height. Leave rock pillars in the
        // halls, but let existing passages cut through them.
        let pillar = (self.pillars.sample(y) - 0.68).max(0.0);
        hall - 1.4 * pillar > limit
    }

    fn tunnel(&mut self, y: i32) -> f64 {
        let mut best = f64::INFINITY;
        for (a, b, band) in &mut self.tubes {
            let da = (a.sample(y) - 0.5).abs() / *band;
            if da >= best {
                continue;
            }
            let db = (b.sample(y) - 0.5).abs() / *band;
            best = best.min(da.max(db));
        }
        best
    }
}

impl PlanetTerrain {
    // Offset the two-block cells so small outcrops can straddle chunk edges.
    fn exposed_coal(&self, x: i32, y: i32, z: i32, chance: f64) -> bool {
        hash3((x + 1) >> 1, y >> 1, (z + 1) >> 1, self.seed ^ 0x38d1) < chance
            && hash3(x, y, z, self.seed ^ 0x72ce) < 0.83
    }

    pub(super) fn ridge_coal(&self, x: i32, y: i32, z: i32) -> bool {
        self.exposed_coal(x, y, z, RIDGE_COAL_CHANCE)
    }

    /// Only the ramp and rock faces bordering an open cut receive extra coal.
    /// Run after the underground veins so existing ores always take priority.
    pub(super) fn place_mouth_coal(
        &self,
        data: &mut [u8],
        x0: i32,
        z0: i32,
        openings: &[(i32, i32, i32, i32)],
    ) {
        let mut place = |lx: i32, y: i32, lz: i32| {
            if !(0..CHUNK).contains(&lx) || !(0..CHUNK).contains(&lz) {
                return;
            }
            let slot = &mut data[y as usize * LAYER + (lz * CHUNK + lx) as usize];
            let ore = match *slot {
                block::STONE => block::COAL_ORE,
                block::DEEPSLATE => block::DEEPSLATE_COAL_ORE,
                _ => return,
            };
            let (x, z) = self.canonical_xz(x0 + lx, z0 + lz);
            if self.exposed_coal(x, y, z, MOUTH_COAL_CHANCE) {
                *slot = ore;
            }
        };
        for &(lx, lz, floor, ground) in openings {
            place(lx, floor, lz);
            for y in floor + 1..=ground {
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    place(lx + dx, y, lz + dz);
                }
            }
        }
    }

    pub fn tunnel_metric_at(&self, x: i32, y: i32, z: i32) -> f64 {
        RockColumn::new(self, x, z).tunnel(y)
    }

    /// Find headroom in an existing tunnel, staying below even the thicker
    /// lowland roof. Prefer the bottom of the passage over a drop into it.
    pub(super) fn tunnel_landing(
        &self,
        x: i32,
        z: i32,
        col: &ColumnSample,
        low: i32,
        high: i32,
    ) -> Option<i32> {
        let ceiling = col.height - col.cover_depth - WATER_BED_ROOF;
        let mut rock = RockColumn::new(self, x, z);
        let mut air = 0;
        for y in low.max(LAVA_LEVEL + 1)..=ceiling.min(high + 2) {
            if rock.tunnel(y) < 1.0 {
                air += 1;
                if air == 3 {
                    return Some(y - 2);
                }
            } else {
                air = 0;
            }
        }
        None
    }

    pub(super) fn fill_rock(
        &self,
        data: &mut [u8],
        column: usize,
        x: i32,
        z: i32,
        col: &ColumnSample,
        top: i32,
    ) {
        let ty = self.config.planet_type;
        let rich = matches!(ty, PlanetType::Mineral | PlanetType::Scorched);
        let threshold = if rich {
            0.72
        } else if ty.is_mine_type() {
            0.79
        } else {
            0.77
        };
        let lowland = col.height < self.config.sea_level + 6;
        let island_slope = ty == PlanetType::Ocean
            && self.config.generation.has_deep_oceans()
            && col.under_water_depth > 0;
        let (ceiling, lava_level) =
            if island_slope || (ty == PlanetType::Life && (lowland || col.under_water_depth > 0)) {
                let mut ceiling = top - WATER_BED_ROOF;
                if island_slope {
                    // A single step off an island can exceed the roof thickness.
                    // Keep the tunnel wall behind the adjacent seabed, even at chunk edges.
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        ceiling = ceiling.min(self.height_at(x + dx, z + dz) - 1);
                    }
                }
                // Keep room for dry tunnels even under the deepest trenches.
                (ceiling, LAVA_LEVEL.min(ceiling - MIN_DRY_CAVE_DEPTH))
            } else if ty.is_mine_type() {
                (top - 4, LAVA_LEVEL)
            } else {
                (col.height - (col.cover_depth + 2).max(4), LAVA_LEVEL)
            };
        let mut fields = RockColumn::new(self, x, z);
        let mut basalt = ColumnNoise3D::new(
            x as f64 * 0.052 + 17.0,
            z as f64 * 0.052 + 43.0,
            0.043,
            -29.0,
            self.seed ^ 0x6b3f,
        );
        let mut gravel = ColumnNoise3D::new(
            x as f64 * 0.08 + 13.0,
            z as f64 * 0.08 + 29.0,
            0.12,
            -7.0,
            self.seed ^ 0x5f2b,
        );
        // Broad, shallow sedimentary beds. Only replace ordinary stone, after
        // cave carving, ore selection and the transition to deepslate.
        let mut limestone = ColumnNoise3D::new(
            x as f64 * 0.065,
            z as f64 * 0.065,
            0.21,
            0.0,
            self.seed ^ 0x73ac,
        );
        data[column] = block::BEDROCK;
        for y in 1..=top {
            let i = column + y as usize * 256;
            let deep = self.is_deepslate_at(x, y, z);
            let mut distance = f64::INFINITY;
            if (3..=ceiling).contains(&y) {
                if y >= TUNNEL_MIN_Y {
                    distance = fields.tunnel(y);
                }
                let density = fields.cave.sample(y);
                let limit = threshold - if deep { 0.03 } else { 0.0 };
                if distance < 1.0 || density > limit || fields.in_cavern(y, ceiling, density, limit)
                {
                    if y <= lava_level {
                        data[i] = block::LAVA;
                    }
                    continue;
                }
                if y <= lava_level + 2
                    && density > limit - 0.035
                    && hash3(x, y, z, self.seed ^ 0x9a31) < 0.35
                {
                    data[i] = block::MAGMA_BLOCK;
                    continue;
                }
            }
            data[i] = if let Some(ore) = self.ore_at(x, y, z, deep, distance < TUNNEL_WALL) {
                ore
            } else if y > 2
                && (basalt.sample(y as f64) - 0.5).abs() <= 0.028
                && hash3(x >> 2, y >> 2, z >> 2, self.seed ^ 0x9a27) < 0.42
            {
                block::BASALT
            } else if y > 2 && gravel.sample(y as f64) > 0.76 {
                block::GRAVEL
            } else if deep {
                block::DEEPSLATE
            } else if matches!(ty, PlanetType::Life | PlanetType::Mineral)
                && limestone.sample(y as f64) > 0.72
            {
                block::LIMESTONE
            } else {
                block::STONE
            };
        }
        // Continue the surface patches down exposed steps on steep ridges.
        if col.biome_name == "岩岭" {
            for y in top - 2..=top {
                let slot = &mut data[column + y as usize * LAYER];
                if *slot == block::STONE
                    && self.ridge_coal(x, y, z)
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .into_iter()
                        .any(|(dx, dz)| self.height_at(x + dx, z + dz) < y)
                {
                    *slot = block::COAL_ORE;
                }
            }
        }
    }

    pub(super) fn place_lava_pool(&self, data: &mut [u8], x0: i32, z0: i32, rock_top: i32) {
        let origin = surface_block(x0, z0, self.surface_size.unwrap_or_default());
        let (cx, cz) = (origin.x.div_euclid(CHUNK), origin.z.div_euclid(CHUNK));
        if hash2(cx, cz, self.seed ^ 0x218b) >= POOL_ATTEMPT_CHANCE {
            return;
        }
        // Search downward from a random height. Deep basins get more chances,
        // and even the highest pool must be below the entire chunk's rock roof.
        let range = rock_top - WATER_BED_ROOF - LAVA_LEVEL;
        let top = LAVA_LEVEL + (hash2(cx, cz, self.seed ^ 0x95da) * range as f64) as i32;
        let mut cells = Vec::with_capacity(MAX_POOL_VOLUME);
        for y in (LAVA_LEVEL + 1..=top).rev() {
            for z in (1..CHUNK_USIZE - 1).step_by(2) {
                let lz = if origin.flip_z {
                    CHUNK_USIZE - 1 - z
                } else {
                    z
                };
                for x in (1..CHUNK_USIZE - 1).step_by(2) {
                    let i = y as usize * LAYER + lz * CHUNK_USIZE + x;
                    if data[i] == block::AIR
                        && data[i + LAYER] == block::AIR
                        && data[i + 2 * LAYER] == block::AIR
                        && data[i - LAYER] != block::AIR
                        && contained_pool(data, i, &mut cells)
                    {
                        for cell in cells {
                            data[cell] = block::LAVA;
                        }
                        return;
                    }
                }
            }
        }
    }

    fn ore_at(&self, x: i32, y: i32, z: i32, deepslate: bool, in_wall: bool) -> Option<u8> {
        let vein = match (self.config.planet_type, in_wall) {
            (PlanetType::Mineral, false) => 0.075,
            (PlanetType::Mineral, true) => 0.095,
            (PlanetType::Scorched, false) => 0.070,
            (PlanetType::Scorched, true) => 0.090,
            (PlanetType::Life, false) => 0.008,
            (PlanetType::Life, true) => 0.050,
            (_, false) => 0.0,
            (_, true) => 0.075,
        };
        if vein <= 0.0 {
            return None;
        }
        let scale = if self.config.planet_type == PlanetType::Mineral {
            3
        } else {
            2
        };
        let r = hash3(
            x.div_euclid(scale),
            y >> 1,
            z.div_euclid(scale),
            self.seed ^ 0x6957,
        );
        // Only change the final (coal) interval. Keep the same roll and
        // thresholds for all other ores in both rock layers.
        let life = self.config.planet_type == PlanetType::Life;
        let cutoff = if life {
            vein * (1.0 + LIFE_EXTRA_COAL_SHARE)
        } else {
            vein
        };
        if r >= cutoff || hash3(x, y, z, self.seed ^ 0xb97e) >= 0.83 {
            return None;
        }
        let u = r / vein;
        let ore = match self.config.planet_type {
            PlanetType::Mineral => {
                if u >= 0.79 {
                    return None;
                }
                if deepslate {
                    if u < 0.075 {
                        block::DEEPSLATE_DIAMOND_ORE
                    } else if u < 0.2417 {
                        block::DEEPSLATE_GOLD_ORE
                    } else if u < 0.46 {
                        block::DEEPSLATE_IRON_ORE
                    } else if u < 0.64 {
                        block::DEEPSLATE_COPPER_ORE
                    } else {
                        block::DEEPSLATE_ALUMINUM_ORE
                    }
                } else if u < 0.1083 && y <= 54 + DEPTH {
                    block::GOLD_ORE
                } else if u < 0.46 {
                    block::IRON_ORE
                } else if u < 0.64 {
                    block::COPPER_ORE
                } else {
                    block::ALUMINUM_ORE
                }
            }
            PlanetType::Scorched => {
                if u >= 0.80 {
                    return None;
                }
                if deepslate {
                    if u < 0.10 {
                        block::DEEPSLATE_DIAMOND_ORE
                    } else if u < 0.3182 {
                        block::DEEPSLATE_GOLD_ORE
                    } else if u < 0.49 {
                        block::DEEPSLATE_IRON_ORE
                    } else if u < 0.66 {
                        block::DEEPSLATE_COPPER_ORE
                    } else {
                        block::DEEPSLATE_ALUMINUM_ORE
                    }
                } else if u < 0.1364 && y <= 54 + DEPTH {
                    block::GOLD_ORE
                } else if u < 0.49 {
                    block::IRON_ORE
                } else if u < 0.66 {
                    block::COPPER_ORE
                } else {
                    block::ALUMINUM_ORE
                }
            }
            _ => {
                const DEEP_GOLD_START: f64 = 0.0789;
                const DEEP_GOLD_END: f64 = 0.2368;
                const SHALLOW_GOLD_END: f64 = 0.0579;

                // Trim each interval in place so rejected veins stay rock.
                if deepslate {
                    if u < DEEP_GOLD_START {
                        if life && (y > LIFE_DIAMOND_MAX_Y || u >= LIFE_DIAMOND_SHARE) {
                            return None;
                        }
                        block::DEEPSLATE_DIAMOND_ORE
                    } else if u < DEEP_GOLD_END {
                        if life && u >= lerp(DEEP_GOLD_START, DEEP_GOLD_END, LIFE_GOLD_FRACTION) {
                            return None;
                        }
                        block::DEEPSLATE_GOLD_ORE
                    } else if u < 0.48 {
                        block::DEEPSLATE_IRON_ORE
                    } else if u < 0.64 {
                        block::DEEPSLATE_COPPER_ORE
                    } else if u < 0.78 {
                        block::DEEPSLATE_ALUMINUM_ORE
                    } else {
                        block::DEEPSLATE_COAL_ORE
                    }
                } else if u < SHALLOW_GOLD_END && y <= 48 + DEPTH {
                    if life && u >= SHALLOW_GOLD_END * LIFE_GOLD_FRACTION {
                        return None;
                    }
                    block::GOLD_ORE
                } else if u < 0.30 && y <= 64 + DEPTH {
                    block::IRON_ORE
                } else if u < 0.54 && y <= 72 + DEPTH {
                    block::COPPER_ORE
                } else if u < 0.74 && y <= 68 + DEPTH {
                    block::ALUMINUM_ORE
                } else {
                    block::COAL_ORE
                }
            }
        };
        Some(ore)
    }

    /// Reproduce vein walks from neighboring anchors without seams.
    pub(super) fn place_ore_veins(&self, data: &mut [u8], cx: i32, cz: i32) {
        let x0 = cx * CHUNK;
        let z0 = cz * CHUNK;
        let veins: [(u8, u8, usize, f64, i32, usize, usize); 6] = [
            (
                block::COAL_ORE,
                block::DEEPSLATE_COAL_ORE,
                7,
                1.0,
                72 + DEPTH,
                5,
                9,
            ),
            (
                block::IRON_ORE,
                block::DEEPSLATE_IRON_ORE,
                5,
                1.0,
                60 + DEPTH,
                4,
                8,
            ),
            (
                block::COPPER_ORE,
                block::DEEPSLATE_COPPER_ORE,
                5,
                1.0,
                68 + DEPTH,
                4,
                8,
            ),
            (
                block::ALUMINUM_ORE,
                block::DEEPSLATE_ALUMINUM_ORE,
                4,
                1.0,
                64 + DEPTH,
                4,
                7,
            ),
            (
                block::GOLD_ORE,
                block::DEEPSLATE_GOLD_ORE,
                2,
                1.0,
                46 + DEPTH,
                3,
                6,
            ),
            (
                block::DIAMOND_ORE,
                block::DEEPSLATE_DIAMOND_ORE,
                1,
                0.6,
                22 + DEPTH,
                3,
                5,
            ),
        ];

        let on_wall =
            |[x, y, z]: [i32; 3]| y >= TUNNEL_MIN_Y && self.tunnel_metric_at(x, y, z) < TUNNEL_WALL;
        let mut place = |[x, y, z]: [i32; 3], ore: u8, deep: u8| {
            let (lx, lz) = (x - x0, z - z0);
            if !(0..CHUNK).contains(&lx)
                || !(0..CHUNK).contains(&lz)
                || !(2..HEIGHT).contains(&y)
                || !on_wall([x, y, z])
            {
                return;
            }
            let slot = &mut data[(y * 256 + lz * CHUNK + lx) as usize];
            match *slot {
                block::DEEPSLATE => *slot = deep,
                block::STONE if ore != block::DIAMOND_ORE => *slot = ore,
                _ => {}
            }
        };
        // Every neighbor repeats the same walk. Only writes to this chunk are kept.
        for sz in cz - 1..=cz + 1 {
            for sx in cx - 1..=cx + 1 {
                let mut rng =
                    Mulberry32::new((hash2(sx, sz, self.seed ^ 0x4d17) * 4294967296.0) as u32);
                let mut random = || rng.next_f64();
                let (bx, bz) = (sx * CHUNK, sz * CHUNK);
                let mut ground = HEIGHT;
                for z in (0..=CHUNK).step_by(4) {
                    for x in (0..=CHUNK).step_by(4) {
                        ground = ground.min(self.height_at(bx + x, bz + z));
                    }
                }
                for (ore, deep, count, chance, max_y, min_len, max_len) in veins {
                    if chance < 1.0 && random() >= chance {
                        continue;
                    }
                    for _ in 0..count {
                        let ceiling = max_y.min((ground - 24).max(6)) as f64;
                        let steps = min_len + (random() * (max_len - min_len + 1) as f64) as usize;
                        let mut dir = [
                            random() * 2.0 - 1.0,
                            (random() * 2.0 - 1.0) * 0.6,
                            random() * 2.0 - 1.0,
                        ];
                        normalize(&mut dir);
                        let anchor = (0..6).find_map(|_| {
                            let x = bx as f64 + random() * CHUNK as f64;
                            let z = bz as f64 + random() * CHUNK as f64;
                            let y = 5.0 + random() * (ceiling - 5.0);
                            let point = [x, y, z];
                            on_wall(floor(point)).then_some(point)
                        });
                        let Some(mut pos) = anchor else {
                            continue;
                        };
                        let mut cell = floor(pos);
                        let mut misses = 0;
                        for _ in 0..steps {
                            if misses >= 2 {
                                break;
                            }
                            if on_wall(cell) {
                                misses = 0;
                                place(cell, ore, deep);
                                if random() < 0.55 {
                                    let mut neighbor = cell;
                                    // The order of the axis and sign draws affects every vein.
                                    let axis = (random() * 3.0) as usize;
                                    let sign = if random() < 0.5 { -1 } else { 1 };
                                    neighbor[axis] += sign;
                                    place(neighbor, ore, deep);
                                }
                            } else {
                                misses += 1;
                            }
                            for (d, s) in dir.iter_mut().zip([0.5, 0.32, 0.5]) {
                                *d += (random() - 0.5) * s;
                            }
                            normalize(&mut dir);
                            for i in 0..3 {
                                pos[i] += dir[i];
                            }
                            if pos[1] < 3.0 {
                                pos[1] = 3.0;
                                dir[1] = dir[1].abs();
                            }
                            if pos[1] > ceiling {
                                pos[1] = ceiling;
                                dir[1] = -dir[1].abs();
                            }
                            // Fill each intermediate voxel on a diagonal step.
                            let next = floor(pos);
                            for i in [0, 2, 1] {
                                if next[i] != cell[i] {
                                    cell[i] = next[i];
                                    place(cell, ore, deep);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn floor(point: [f64; 3]) -> [i32; 3] {
    point.map(|v| v.floor() as i32)
}

fn normalize(v: &mut [f64; 3]) {
    let len = v[0].hypot(v[1]).hypot(v[2]);
    if len > 0.0 {
        for d in v {
            *d /= len;
        }
    }
}
