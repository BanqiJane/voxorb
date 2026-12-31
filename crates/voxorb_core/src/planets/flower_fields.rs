//! Rare temperate clearings. Sample the underlying grassland once per planet,
//! so terrain generation and teleportation use exactly the same sites.
use super::{ClimateZone, PlanetTerrain, Richness};
use crate::block_ids::block;
use crate::dyes::FLOWERS;
use crate::noise::{fbm_2d, hash2, hash2_u32, value_noise_2d};

#[derive(Debug, Clone, Copy)]
pub(crate) struct FlowerField {
    pub x: i32,
    pub z: i32,
    radius: f64,
}

impl PlanetTerrain {
    pub(super) fn init_flower_fields(&mut self) {
        let Some(size) = self.surface_size else {
            return;
        };
        // One attempt per 24,000² blocks, limited on the largest worlds.
        // Failed sites stay empty. Small planets can have no fields at all.
        let attempts = (f64::from(size) / 24_000.).powi(2).round().min(384.) as i32;
        let half = size / 2;
        let mut sites: Vec<FlowerField> = Vec::new();
        for i in 0..attempts {
            let roll = |salt| hash2(i, salt, self.seed ^ 0x58ec);
            let x = ((roll(1) * 2. - 1.) * f64::from(half - 128)) as i32;
            let sign = if roll(2) < 0.5 { -1 } else { 1 };
            let z = sign * ((0.32 + 0.34 * roll(3)) * f64::from(half)) as i32;
            if sites
                .iter()
                .any(|s| (s.x - x).abs().max((s.z - z).abs()) < 1024)
            {
                continue;
            }
            // Require an open, gently sloping core. The terrain still clips
            // the irregular fringe at rivers, rocky outcrops and dry scrub.
            let center = self.column_at(x, z);
            let suitable = |col: super::ColumnSample| {
                col.climate == ClimateZone::Temperate
                    && col.surface_block == block::GRASS
                    && col.height > self.config.sea_level
                    && col.moisture >= 0.21
                    && (col.height - center.height).abs() <= 6
            };
            if !suitable(center)
                || ![(24, 0), (-24, 0), (0, 24), (0, -24)]
                    .into_iter()
                    .all(|(dx, dz)| suitable(self.column_at(x + dx, z + dz)))
            {
                continue;
            }
            sites.push(FlowerField {
                x,
                z,
                radius: 60. + 26. * roll(4),
            });
            if sites.len() == 48 {
                break;
            }
        }
        self.flower_fields = sites;
    }

    pub(crate) fn in_flower_field(&self, x: i32, z: i32) -> bool {
        self.flower_fields.iter().any(|site| {
            let (dx, dz) = (x - site.x, z - site.z);
            if dx.abs() > 110 || dz.abs() > 110 {
                return false;
            }
            let fringe = fbm_2d(x as f64 / 36., z as f64 / 36., self.seed ^ 0x50ac, 3);
            let radius = site.radius + (fringe - 0.5) * 46.;
            f64::from(dx * dx + dz * dz) < radius * radius
        })
    }

    /// Sample a known flower field column in surface coordinates.
    /// Distant views and full chunks share the same species and gaps.
    pub fn meadow_plant(&self, x: i32, z: i32) -> u8 {
        let (x, z) = self.canonical_xz(x, z);
        let density = match self.config.richness {
            Richness::Sparse => 0.54,
            Richness::Normal => 0.68,
            Richness::Lush => 0.80,
        };
        let (u, v) = (x as f64 / 10., z as f64 / 10.);
        let cover = density + 0.30 * (value_noise_2d(u, v, self.seed ^ 0x331f) - 0.5);
        let roll = hash2(x, z, self.seed ^ 0xc057);
        if roll >= cover {
            return if roll > 0.94 {
                block::TALL_GRASS
            } else {
                block::AIR
            };
        }

        // Scattered blooms mix into broader drifts of a single species.
        // Warp the patch boundaries in world space across chunk borders.
        let (px, pz) = if hash2(x, z, self.seed ^ 0x86db) < 0.22 {
            (x, z)
        } else {
            let warp = |salt| (value_noise_2d(u * 1.6, v * 1.6, self.seed ^ salt) - 0.5) * 0.94;
            (
                (u + warp(0x3663)).floor() as i32,
                (v + warp(0x612e)).floor() as i32,
            )
        };
        FLOWERS[hash2_u32(px, pz, self.seed ^ 0x9f64) as usize % FLOWERS.len()].0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::Galaxy;
    use crate::planets::{create_planet, PlanetType};
    use crate::world::World;

    fn home(seed: i32) -> PlanetTerrain {
        let galaxy = Galaxy::new(seed);
        let body = galaxy.home_system().find_body("p2").unwrap();
        PlanetTerrain::new(body.seed, body.config, Some(body.size_blocks))
    }

    #[test]
    fn flower_fields_are_extremely_rare_but_large_enough_to_explore() {
        let mut total = 0;
        for seed in [12345, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14] {
            let t = home(seed);
            let size = t.surface_size.unwrap();
            let mut area = 0;
            for site in &t.flower_fields {
                let (x, z) = (site.x, site.z);
                assert_eq!(t.column_at(x, z).biome_name, "花海");
                assert_eq!(t.column_at(x + size, z).biome_name, "花海");
                // Estimate occupied columns by sampling the full possible footprint.
                let mut samples = 0;
                for dx in (-108..=108).step_by(8) {
                    for dz in (-108..=108).step_by(8) {
                        let col = t.column_at(x + dx, z + dz);
                        if col.biome_name == "花海" {
                            assert_eq!(col.climate, ClimateZone::Temperate);
                            assert_eq!(col.surface_block, block::GRASS);
                            assert!(col.height > t.config.sea_level && col.snow_layers == 0);
                            samples += 1;
                        }
                    }
                }
                assert!(samples > 40, "fragmented field at {x},{z}");
                area += samples * 64;
            }
            let fraction = f64::from(area) / f64::from(size).powi(2);
            println!(
                "seed {seed}: {} fields, {:.6}% of map",
                t.flower_fields.len(),
                fraction * 100.
            );
            assert!(fraction < 0.00002);
            total += t.flower_fields.len();
        }
        assert!(total > 0);
        for ty in [
            PlanetType::Mineral,
            PlanetType::Desert,
            PlanetType::Ocean,
            PlanetType::Ice,
            PlanetType::Scorched,
        ] {
            let t = PlanetTerrain::new(
                12345,
                create_planet(ty, Richness::Lush, None),
                Some(153_600),
            );
            assert!(t.flower_fields.is_empty());
        }
    }

    #[test]
    fn flower_fields_are_dense_reproducible_and_searchable() {
        let t = home(12345);
        let mut w = World::new(t);
        let landing = w.teleport_to_region(8., 8., "花海", true).unwrap();
        let (x, y, z) = landing.position;
        let (wx, wz) = (x.floor() as i32, z.floor() as i32);
        let t = &w.terrain;
        assert_eq!(t.column_at(wx, wz).height + 1, y as i32);
        let (cx, cz) = (wx.div_euclid(16), wz.div_euclid(16));
        let mut colors = std::collections::HashSet::new();
        let mut ground = 0;
        let mut flowers = 0;
        for cx in cx - 1..=cx + 1 {
            for cz in cz - 1..=cz + 1 {
                let data = t.generate_chunk(cx, cz);
                for i in 0..256 {
                    let col = t.column_at(cx * 16 + i % 16, cz * 16 + i / 16);
                    if col.biome_name != "花海" {
                        continue;
                    }
                    ground += 1;
                    let id = data[(col.height + 1) as usize * 256 + i as usize];
                    if FLOWERS.iter().any(|&(flower, _, _)| id == flower) {
                        flowers += 1;
                        colors.insert(id);
                    }
                }
            }
        }
        println!(
            "home {wx},{wz}: {flowers} flowers on {ground} columns, {:?}",
            t.config.richness
        );
        assert!(ground > 1500 && flowers * 2 > ground);
        assert_eq!(colors.len(), FLOWERS.len());
        assert_eq!(
            t.generate_chunk(cx, cz)[..],
            home(12345).generate_chunk(cx, cz)[..]
        );
        let next = w.teleport_to_region(x, z, "花海", true).unwrap();
        assert_ne!(landing.position, next.position);
        assert!(!next.new_round);
    }
}
