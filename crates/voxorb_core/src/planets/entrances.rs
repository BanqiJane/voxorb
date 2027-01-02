//! Sloping entrances from dry ground into the existing underground tunnels.
use super::{smooth01, ColumnSample, PlanetTerrain, PlanetType, HOME_X, HOME_Z};
use crate::block_ids::block;
use crate::noise::{hash2, value_noise_2d};
use crate::terrain_common::{CHUNK, CHUNK_USIZE};
use std::{
    collections::HashMap,
    f64::consts::{PI, TAU},
    sync::{Arc, RwLock},
};

const SPACING: i32 = 64;
const MAX_LENGTH: i32 = 40;
const MARGIN: i32 = 14; // bend, flared mouth and rough edges
const LAYER: usize = CHUNK_USIZE * CHUNK_USIZE;

// Many chunk workers and distant tree tiles probe the same few sites.
// Keep both hits and misses, bounded independently of planet size.
pub(super) type EntranceCache = Arc<RwLock<HashMap<(i32, i32), Option<Entrance>>>>;

#[derive(Clone, Copy, Debug)]
pub(super) struct Entrance {
    x: i32,
    z: i32,
    ground: i32,
    dx: f64,
    dz: f64,
    length: f64,
    descent: f64,
    bend: f64,
    width: f64,
    seed: i32,
}

struct Cut {
    floor: i32,
    roof: i32,
    ledge: i32,
}

impl Cut {
    // Break through thin caps of soil so the opening has no floating lip.
    fn opens_at(&self, ground: i32) -> bool {
        self.floor < ground && self.roof >= ground - 1
    }
}

impl Entrance {
    fn cut(&self, x: i32, z: i32) -> Option<Cut> {
        let (u, v) = ((x - self.x) as f64, (z - self.z) as f64);
        let along = u * self.dx + v * self.dz;
        if along < -4.0 || along > self.length + 3.0 {
            return None;
        }
        let t = (along / self.length).clamp(0.0, 1.0);
        let side = v * self.dx - u * self.dz - self.bend * (PI * t).sin();
        let distance = side.hypot(along - self.length * t);
        if distance > 8.0 {
            return None;
        }

        // A broad, irregular arch at the surface contracts into a winding tube.
        let flare = 1.0 - smooth01((t - 0.12) / 0.48);
        let rough = value_noise_2d(x as f64 * 0.22, z as f64 * 0.22, self.seed) - 0.5;
        let radius = self.width + 2.2 * flare + 2.0 * rough;
        let r = distance / radius;
        if r >= 1.0 {
            return None;
        }
        let arch = (1.0 - r * r).sqrt();
        // Sink the lip one block into the hillside. Keep the central part of
        // each step level across the slope, including on diagonal approaches.
        let drop = (1.0 + along.min(0.0) * 0.4).max(0.0)
            + (self.descent - 1.0) * t
            + 0.6 * (TAU * t).sin();
        let floor = self.ground - drop.round() as i32 + (3.2 * (1.0 - arch)) as i32;
        let height = (self.width + 1.5 + 2.5 * flare + rough) * arch;
        let roof = floor + (height.round() as i32).max(1);
        Some(Cut {
            floor,
            roof,
            // Retain a rocky sill where a shallower void crosses the ramp.
            ledge: (radius - distance)
                .min(3.0)
                .min((self.length + 1.0 - along).max(0.0))
                .round() as i32,
        })
    }

    pub(super) fn blocks_tree(&self, x: i32, z: i32, ground: i32) -> bool {
        (x - self.x).abs().max((z - self.z).abs()) <= 3
            || self.cut(x, z).is_some_and(|c| c.opens_at(ground))
    }
}

impl PlanetTerrain {
    fn dry_ground(&self, x: i32, z: i32, col: &ColumnSample) -> bool {
        col.height > self.config.sea_level
            && col.under_water_depth == 0
            && !col.has_ice_cap
            && !matches!(col.biome_name, "热带沼泽" | "温带沼泽")
            && !self.near_waterfall(x, z)
    }

    fn entrance_at(&self, x: i32, z: i32) -> Option<Entrance> {
        if let Some(&site) = self.entrances.read().unwrap().get(&(x, z)) {
            return site;
        }
        let site = self.plan_entrance(x, z);
        let mut cache = self.entrances.write().unwrap();
        if cache.len() >= 2048 {
            cache.clear();
        }
        cache.insert((x, z), site);
        site
    }

    fn plan_entrance(&self, x: i32, z: i32) -> Option<Entrance> {
        let start = self.column_at(x, z);
        if !self.dry_ground(x, z, &start)
            || start.height < self.config.sea_level + 3
            || (x - HOME_X).abs().max((z - HOME_Z).abs()) < 24
        {
            return None;
        }
        let roll = |salt| hash2(x, z, self.seed ^ salt);
        let angle = TAU * roll(0x47dc);
        let bend = (roll(0x17d8) - 0.5) * 11.0;
        // Favor the uphill side of a valley, but try other directions if the
        // hillside has no accessible gallery or the path crosses a river.
        let mut directions = std::array::from_fn::<_, 6, _>(|i| {
            let (dz, dx) = (angle + TAU * i as f64 / 6.0).sin_cos();
            let rise = self.height_at(
                x + (dx * 10.0).round() as i32,
                z + (dz * 10.0).round() as i32,
            ) - start.height;
            (rise, dx, dz)
        });
        directions.sort_by_key(|&(rise, ..)| -rise);
        for (rise, dx, dz) in directions {
            if rise < -2 {
                break;
            }
            for length in (28..=MAX_LENGTH).rev().step_by(3) {
                let ex = x + (dx * length as f64).round() as i32;
                let ez = z + (dz * length as f64).round() as i32;
                if ex.abs().max(ez.abs()) + MARGIN >= self.half_size {
                    continue;
                }
                let end = self.column_at(ex, ez);
                if !self.dry_ground(ex, ez, &end) {
                    continue;
                }
                let Some(y) = self.tunnel_landing(
                    ex,
                    ez,
                    &end,
                    start.height + 1 - length * 3 / 5,
                    start.height + 1 - length * 2 / 5,
                ) else {
                    continue;
                };
                let length = ((ex - x) as f64).hypot((ez - z) as f64);
                let (dx, dz) = ((ex - x) as f64 / length, (ez - z) as f64 / length);
                let descent = (start.height + 1 - y) as f64;
                let clear = (1..=16).all(|i| {
                    let t = i as f64 / 16.0;
                    let side = bend * (PI * t).sin();
                    let px = x + (dx * length * t - dz * side).round() as i32;
                    let pz = z + (dz * length * t + dx * side).round() as i32;
                    let col = self.column_at(px, pz);
                    self.dry_ground(px, pz, &col)
                        && col.height >= start.height - (descent * t * 0.65).ceil() as i32
                        && (px - HOME_X).abs().max((pz - HOME_Z).abs()) >= 20
                });
                if clear {
                    return Some(Entrance {
                        x,
                        z,
                        ground: start.height,
                        dx,
                        dz,
                        length,
                        descent,
                        bend,
                        width: 3.2 + 1.5 * roll(0xf3a1),
                        seed: self.seed ^ 0x623e,
                    });
                }
            }
        }
        None
    }

    /// Replay nearby sites in canonical coordinates, including roots whose
    /// crowns reach this chunk. No neighbor needs to have generated first.
    pub(super) fn cave_entrances(&self, cx: i32, cz: i32) -> Vec<Entrance> {
        let (mx, mz) = self.canonical_xz(cx * CHUNK + CHUNK / 2, cz * CHUNK + CHUNK / 2);
        let reach = MAX_LENGTH + MARGIN + CHUNK / 2 + crate::trees::REACH;
        let cells = |p: i32| (p - reach).div_euclid(SPACING)..=(p + reach).div_euclid(SPACING);
        let mut sites = Vec::new();
        for j in cells(mz) {
            for i in cells(mx) {
                let offset =
                    |salt| 8 + (hash2(i, j, self.seed ^ salt) * (SPACING - 16) as f64) as i32;
                let x = i * SPACING + offset(0x1ac7);
                let z = j * SPACING + offset(0x33eb);
                if (x - mx).abs().max((z - mz).abs()) > reach
                    || x.abs().max(z.abs()) + MARGIN >= self.half_size
                {
                    continue;
                }
                if let Some(site) = self.entrance_at(x, z) {
                    sites.push(site);
                }
            }
        }
        sites
    }

    // Preserve the side wall even where a steep bank meets a liquid
    // column in a different chunk.
    fn can_carve(&self, x: i32, z: i32, col: &ColumnSample) -> bool {
        self.dry_ground(x, z, col)
            && (matches!(
                self.config.planet_type,
                PlanetType::Mineral | PlanetType::Desert
            ) || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .all(|(dx, dz)| {
                    let other = self.column_at(x + dx, z + dz);
                    other.under_water_depth == 0
                        && !other.has_ice_cap
                        && other.height >= self.config.sea_level
                }))
    }

    /// Return the ramp floor only where the cut breaks through to daylight.
    pub(super) fn carve_entrances(
        &self,
        sites: &[Entrance],
        column: &mut [u8],
        x: i32,
        z: i32,
        col: &ColumnSample,
    ) -> Option<i32> {
        let mut floor = col.height;
        for cut in sites.iter().filter_map(|site| site.cut(x, z)) {
            if cut.floor >= col.height {
                continue;
            }
            if !self.can_carve(x, z, col) {
                return None;
            }
            for y in cut.floor + 1 - cut.ledge..=cut.floor {
                let slot = &mut column[y as usize * LAYER];
                if *slot == block::AIR {
                    *slot = block::STONE;
                }
            }
            let roof = if cut.opens_at(col.height) {
                floor = floor.min(cut.floor);
                col.height
            } else {
                cut.roof
            };
            for y in cut.floor + 1..=roof {
                column[y as usize * LAYER] = block::AIR;
            }
        }
        (floor < col.height).then_some(floor)
    }

    /// An opening just outside this chunk can expose a wall inside it.
    pub(super) fn bordering_openings(
        &self,
        sites: &[Entrance],
        x0: i32,
        z0: i32,
        openings: &mut Vec<(i32, i32, i32, i32)>,
    ) {
        for i in 0..CHUNK {
            for (lx, lz) in [(-1, i), (CHUNK, i), (i, -1), (i, CHUNK)] {
                let (x, z) = self.canonical_xz(x0 + lx, z0 + lz);
                for cut in sites.iter().filter_map(|site| site.cut(x, z)) {
                    let col = self.column_at(x, z);
                    if cut.opens_at(col.height) && self.can_carve(x, z, &col) {
                        openings.push((lx, lz, cut.floor, col.height));
                    }
                }
            }
        }
    }
}
