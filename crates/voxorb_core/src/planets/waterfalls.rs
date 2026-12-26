//! Springs spilling over existing banks into open water. All distances are in
//! blocks relative to the curtain, with positive distances pointing downstream.
use super::{PlanetTerrain, WaterfallSite, HOME_X, HOME_Z};
use crate::block_ids::block;
use crate::noise::hash2;

const MIN_BANK_RISE: i32 = 5;
const MIN_DROP: i32 = 4;
const REACH: i32 = 18;
const SOURCE: i32 = -6;
const OUTLET: i32 = 4;

pub(super) struct WaterfallColumn {
    pub bed: i32,
    pub water: i32,
    pub biome: &'static str,
    pub material: u8,
}

impl WaterfallSite {
    pub(crate) fn point(&self, along: i32, across: i32) -> (i32, i32) {
        let (dx, dz) = (self.dx as i32, self.dz as i32);
        (
            self.x + along * dx - across * dz,
            self.z + along * dz + across * dx,
        )
    }

    pub(super) fn local(&self, x: i32, z: i32) -> (i32, i32) {
        let (x, z) = (x - self.x, z - self.z);
        let (dx, dz) = (self.dx as i32, self.dz as i32);
        (x * dx + z * dz, z * dx - x * dz)
    }

    fn column(&self, along: i32, across: i32, ground: i32) -> Option<WaterfallColumn> {
        let side = across.abs();
        let sea = self.pool_y;
        let (bed, water, biome, material) = match along {
            SOURCE..=-1 => {
                // Widen from a spring to a three-block lip. The deeper step
                // connects the two stream levels through a shared water face.
                let width = if along <= -5 { 0 } else { 1 };
                let level = self.top_y + i32::from(along <= -4);
                if side <= width {
                    let bed = self.top_y - i32::from(along >= -4);
                    (bed, level, "山涧", block::GRAVEL)
                } else if side == width + 1 && ground < level {
                    (level, sea, "瀑布崖", block::STONE)
                } else {
                    return None;
                }
            }
            0 if side <= 1 => (ground.min(sea - 1), self.top_y, "瀑布崖", block::STONE),
            1..=OUTLET if side <= 1 || (side == 2 && (2..=3).contains(&along)) => {
                let depth = if side <= 1 { 2 } else { 1 };
                (ground.min(sea - depth), sea, "瀑布深潭", block::GRAVEL)
            }
            _ => return None,
        };
        Some(WaterfallColumn {
            bed,
            water,
            biome,
            material,
        })
    }
}

impl PlanetTerrain {
    pub(super) fn near_waterfall(&self, x: i32, z: i32) -> bool {
        self.waterfalls.iter().any(|w| {
            let (along, across) = w.local(x, z);
            along.abs() <= w.radius && across.abs() <= 4
        })
    }

    pub(super) fn waterfall_at(&self, x: i32, z: i32, ground: i32) -> Option<WaterfallColumn> {
        self.waterfalls.iter().find_map(|site| {
            if (x - site.x).abs() > site.radius || (z - site.z).abs() > site.radius {
                return None;
            }
            let (along, across) = site.local(x, z);
            site.column(along, across, ground)
        })
    }

    pub(super) fn init_waterfalls(&mut self) {
        let size = self.surface_size.unwrap_or(1600);
        let max_sites = ((size as f64 / 3200.0).round() as usize).clamp(4, 48);
        // Try nearby banks first, then sample the wider world. A flat or
        // landlocked area gets no fallback pit, even close to spawn.
        let span = size / 2 - REACH - 8;
        if span <= 0 {
            return;
        }
        // Limit the outer search to unfrozen latitudes. On small worlds
        // avoid repeating the same probes across overlapping search areas.
        let span = span.min(size / 16 * 5);
        for (range, attempts) in [(250, 400), (2048, 1800), (span, 3600)] {
            if range > span {
                continue;
            }
            let sample =
                |i, salt| ((hash2(i, salt, self.seed ^ 0x7713) - 0.5) * 2.0 * range as f64) as i32;
            for i in 0..attempts {
                let x = sample(i, 11);
                let z = sample(i, 17);
                let rise = self.natural_surface_at(x, z).0 - self.config.sea_level;
                if rise < MIN_BANK_RISE {
                    continue;
                }
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if let Some(site) = self.waterfall_on_bank(x, z, dx, dz) {
                        self.waterfalls.push(site);
                        if self.waterfalls.len() == max_sites {
                            return;
                        }
                        break;
                    }
                }
            }
        }
    }

    fn waterfall_on_bank(&self, x: i32, z: i32, dx: i32, dz: i32) -> Option<WaterfallSite> {
        let sea = self.config.sea_level;
        let wet = |d| self.natural_surface_at(x + dx * d, z + dz * d).0 < sea;
        if !wet(REACH) {
            return None;
        }
        // Bracket a shoreline, then put the curtain two blocks back from it.
        let (mut lo, mut hi) = (0, REACH);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if wet(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let (x, z) = (x + dx * (hi - 2), z + dz * (hi - 2));
        if (x - HOME_X).abs() + (z - HOME_Z).abs() < 70
            || self
                .waterfalls
                .iter()
                .any(|w| (w.x - x).abs() + (w.z - z).abs() < 150)
        {
            return None;
        }
        let upstream = |d| self.natural_surface_at(x - dx * d, z - dz * d).0;
        let top_y = upstream(3).min(upstream(1) + 1);
        if upstream(4) < sea + MIN_BANK_RISE
            || upstream(2) < sea + MIN_DROP
            || top_y < sea + MIN_DROP
            || upstream(1 - SOURCE) <= top_y
        {
            return None;
        }
        let site = WaterfallSite {
            x,
            z,
            top_y,
            pool_y: sea,
            dx: dx as f64,
            dz: dz as f64,
            radius: 8,
        };
        // Require an actual outlet beyond the pool. Check the whole footprint
        // against unmodified terrain, including the edges of the curtain.
        for along in SOURCE..=OUTLET + 2 {
            for across in -2..=2 {
                let (wx, wz) = site.point(along, across);
                let (ground, _, ice) = self.natural_surface_at(wx, wz);
                if ice.is_some() || (along >= 3 && across.abs() <= 1 && ground >= sea) {
                    return None;
                }
                if let Some(c) = site.column(along, across, ground) {
                    if !(-2..=4).contains(&(ground - c.bed)) {
                        return None;
                    }
                }
            }
        }
        Some(site)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planets::{create_planet, Generation, PlanetType, Richness};
    use crate::world::World;

    fn terrain(seed: i32, generation: Generation) -> PlanetTerrain {
        let mut config = create_planet(PlanetType::Life, Richness::Normal, None);
        config.generation = generation;
        PlanetTerrain::new(seed, config, Some(153_600))
    }

    #[test]
    fn high_flat_ground_is_not_a_waterfall_site() {
        let t = terrain(12345, Generation::Continents);
        // The old placement picked (36, 16) and cut the plateau from 125 to 113.
        assert_eq!(t.natural_surface_at(36, 16).0, 125);
        assert_eq!(t.height_at(36, 16), 125);
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            assert!(t.waterfall_on_bank(36, 16, dx, dz).is_none());
        }
    }

    #[test]
    fn every_pool_opens_onto_preexisting_water_below_a_natural_bank() {
        for generation in [Generation::Continents, Generation::Legacy] {
            for seed in [12345, 7, 88888] {
                let t = terrain(seed, generation);
                assert!(!t.waterfalls.is_empty());
                for site in &t.waterfalls {
                    let natural = |along, across| {
                        let (x, z) = site.point(along, across);
                        t.natural_surface_at(x, z).0
                    };
                    assert!(natural(-4, 0) >= site.pool_y + 5);
                    assert!(site.top_y >= site.pool_y + 4);
                    for side in -1..=1 {
                        for along in 3..=6 {
                            assert!(natural(along, side) < site.pool_y);
                        }
                    }
                    for along in SOURCE..=OUTLET {
                        for side in -2..=2 {
                            let (x, z) = site.point(along, side);
                            let h = t.height_at(x, z);
                            assert!(natural(along, side) - h <= 4);
                            assert_eq!(t.column_at(x, z).height, h);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn spring_curtain_and_pool_share_water_faces_across_chunks() {
        let mut world = World::new(terrain(12345, Generation::Continents));
        let (x, z, _) = world.find_nearest_region(8., 8., "瀑布崖").unwrap();
        let site = *world
            .terrain
            .waterfalls
            .iter()
            .find(|w| (w.x, w.z) == (x, z))
            .unwrap();
        let mut prev_bed = 0;
        let mut prev_water = i32::MAX;
        for along in SOURCE..=OUTLET + 1 {
            let (x, z) = site.point(along, 0);
            let (key, _, _) = World::chunk_of(x, z);
            world.ensure_chunk(key.0, key.1);
            let col = world.terrain.column_at(x, z);
            let water = col.fluid_level(site.pool_y);
            assert!(water <= prev_water && water > prev_bed && water > col.height);
            assert_eq!(world.get_block_raw(x, col.height, z), col.surface_block);
            for y in col.height + 1..=water {
                assert_eq!(world.get_block_raw(x, y, z), block::WATER);
            }
            assert_eq!(world.get_block_raw(x, water + 1, z), block::AIR);
            (prev_bed, prev_water) = (col.height, water);
        }
        assert!(world.chunks.len() >= 2);
        for name in ["山涧", "瀑布崖", "瀑布深潭"] {
            let (x, z, _) = world.find_nearest_region(8., 8., name).unwrap();
            let col = world.terrain.column_at(x, z);
            assert_eq!(col.biome_name, name);
            let (_, y, _) = world.find_teleport_landing(x, z);
            assert!(y > col.fluid_level(site.pool_y) as f32);
        }
    }
}
