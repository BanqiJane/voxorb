//! Per-surface visits. Terrain is procedural, so keep only the cells the player
//! actually crossed and reconstruct the surrounding patch when teleporting.

use super::World;
use crate::planets::{Generation, PlanetTerrain, PlanetType};
use crate::surface_topology::surface_block;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

type Cell = (i32, i32);
pub type RegionVisits = BTreeMap<String, BTreeSet<Cell>>;

pub struct RegionLanding {
    pub position: (f32, f32, f32),
    pub distance: i32,
    pub new_round: bool,
}

// Store centers in block coordinates, independent of the player's polar chart.
fn cell(x: i32, z: i32, step: i32) -> Cell {
    let center = |v: i32| v.div_euclid(step) * step + step / 2;
    (center(x), center(z))
}

fn sample_step(terrain: &PlanetTerrain, name: &str) -> i32 {
    match name {
        "山涧" | "瀑布崖" | "瀑布深潭" | "沙岸" | "泥岸" | "乱石岸" | "冰封河道" | "岩浆海岸"
        | "砾石山顶" => 1,
        "热带海洋" | "温带海洋" | "冰封海洋"
            if terrain.config.planet_type == PlanetType::Life
                && terrain.config.generation == Generation::Continents =>
        {
            200
        }
        _ => 8,
    }
}

impl World {
    pub(crate) fn restore_region_visits(&mut self, visits: &RegionVisits) {
        self.region_visits.clone_from(visits);
        if let Some(size) = self.terrain.surface_size {
            let range = -size / 2..size / 2;
            self.region_visits.retain(|_, points| {
                points.retain(|(x, z)| range.contains(x) && range.contains(z));
                !points.is_empty()
            });
        }
        self.region_mask = RegionMask::default();
    }

    /// Also record ordinary exploration and unrestricted teleports, so toggling
    /// the setting never discards a round or forgets how the player arrived.
    pub fn record_region_visit(&mut self, x: f32, z: f32) -> &'static str {
        let (x, z) = self.canonical_xz(x.floor() as i32, z.floor() as i32);
        let name = self.terrain.column_at(x, z).biome_name;
        let point = cell(x, z, sample_step(&self.terrain, name));
        if let Some(visits) = self.region_visits.get_mut(name) {
            visits.insert(point);
        } else if self
            .available_regions()
            .iter()
            .any(|g| g.labels.contains(&name))
        {
            self.region_visits
                .insert(name.to_owned(), BTreeSet::from([point]));
        }
        name
    }

    pub fn teleport_to_region(
        &mut self,
        x: f32,
        z: f32,
        name: &str,
        avoid_visited: bool,
    ) -> Option<RegionLanding> {
        let current = self.record_region_visit(x, z);
        let mut new_round = false;
        let hit = if let Some(visits) = self.region_visits.get(name).filter(|_| avoid_visited) {
            self.region_mask
                .extend(&self.terrain, name, visits.iter().copied());
            let (sx, sz) = self.canonical_xz(x.floor() as i32, z.floor() as i32);
            let search =
                |mask: &RegionMask| self.find_region_excluding(sx as f32, sz as f32, name, mask);
            search(&self.region_mask).or_else(|| {
                // Exhaustion is planet-wide, after all local, global and ocean
                // fallbacks. Prefer another patch on the first hop of a round.
                new_round = true;
                if current == name && visits.len() > 1 {
                    let mut here = RegionMask::default();
                    here.extend(&self.terrain, name, [(sx, sz)]);
                    if let Some(hit) = search(&here) {
                        return Some(hit);
                    }
                }
                search(&RegionMask::default())
            })
        } else {
            self.find_nearest_region(x, z, name)
        };
        let (wx, wz, distance) = hit?;
        let position = self.find_teleport_landing(wx, wz);
        if new_round {
            self.region_visits.remove(name);
            self.region_mask = RegionMask::default();
        }
        self.record_region_visit(position.0, position.2);
        Some(RegionLanding {
            position,
            distance,
            new_round,
        })
    }
}

#[derive(Default)]
pub(super) struct RegionMask {
    name: String,
    size: i32,
    layers: Vec<(i32, HashSet<Cell>)>,
}

impl RegionMask {
    // An uninterrupted strip can be just one block wide and miss every cell
    // center. Look for a pair of matching blocks across the shared edge.
    fn connected(
        terrain: &PlanetTerrain,
        name: &str,
        (x, z): Cell,
        step: i32,
        (dx, dz): Cell,
    ) -> bool {
        let matches = |x, z| terrain.column_at(x, z).biome_name == name;
        if step == 1 {
            return matches(x + dx, z + dz);
        }
        let start = |c, d| c - step / 2 + if d > 0 { step } else { d };
        let (u, v) = (start(x, dx), start(z, dz));
        let samples = step.min(8);
        (0..samples).any(|i| {
            let offset = (2 * i + 1) * step / (2 * samples);
            let a = u + offset * dz.abs();
            let b = v + offset * dx.abs();
            matches(a, b) && matches(a - dx, b - dz)
        })
    }

    // Only cache the last target on the resident world. Repeated teleports need
    // to expand just the newly visited patches, not the whole history.
    fn extend(
        &mut self,
        terrain: &PlanetTerrain,
        name: &str,
        seeds: impl IntoIterator<Item = Cell>,
    ) {
        if self.name != name {
            self.name = name.to_owned();
            self.size = terrain.surface_size.unwrap_or_default();
            self.layers.clear();
        }
        // Give each patch the same resolution after reloading a long trip.
        for seed in seeds {
            if !self.contains(seed.0, seed.1) {
                self.expand_patch(terrain, seed);
            }
        }
    }

    fn expand_patch(&mut self, terrain: &PlanetTerrain, seed: Cell) {
        const CELLS_PER_LEVEL: usize = 16_384;
        let size = self.size;
        let mut step = sample_step(terrain, &self.name);
        let mut pending = VecDeque::from([seed]);
        let mut level = 0;
        // Follow adjacent same-biome samples, including across the map seam and
        // poles. No chunks are loaded. On a planet-sized expanse, continue the
        // frontier at coarser scales instead of scanning billions of columns.
        while !pending.is_empty() {
            if self.layers.len() == level {
                self.layers.push((step, HashSet::new()));
            }
            let covered = &mut self.layers[level].1;
            pending.retain_mut(|p| {
                let b = surface_block(p.0, p.1, size);
                *p = cell(b.x, b.z, step);
                covered.insert(*p)
            });
            for _ in 0..CELLS_PER_LEVEL {
                let Some(p @ (x, z)) = pending.pop_front() else {
                    break;
                };
                for d @ (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                    let b = surface_block(x + dx * step, z + dz * step, size);
                    let next = cell(b.x, b.z, step);
                    if !covered.contains(&next) && Self::connected(terrain, &self.name, p, step, d)
                    {
                        covered.insert(next);
                        pending.push_back(next);
                    }
                }
            }
            if size <= 0 || step >= size {
                break;
            }
            step *= 4;
            level += 1;
        }
    }

    pub(super) fn contains(&self, x: i32, z: i32) -> bool {
        if self.layers.is_empty() {
            return false;
        }
        let b = surface_block(x, z, self.size);
        self.layers
            .iter()
            .any(|(step, covered)| covered.contains(&cell(b.x, b.z, *step)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::Galaxy;

    fn home() -> World {
        let galaxy = Galaxy::new(12345);
        let body = galaxy.home_system().find_body("p2").unwrap();
        World::new(PlanetTerrain::new(
            body.seed,
            body.config,
            Some(body.size_blocks),
        ))
    }

    #[test]
    fn a_round_includes_walked_and_unrestricted_visits_and_resets_only_the_target() {
        let mut w = home();
        w.terrain.waterfalls.truncate(3);
        assert_eq!(w.terrain.waterfalls.len(), 3);
        let name = "瀑布崖";
        let a = w.terrain.waterfalls[0];
        let (x, z) = a.point(0, 1);
        // Walk across the edge of the curtain, away from its landing column.
        assert_eq!(w.record_region_visit(x as f32, z as f32), name);
        let (x, z) = a.point(-2, 0);
        w.record_region_visit(x as f32, z as f32);
        let streams = w.region_visits["山涧"].clone();
        let other = w
            .teleport_to_region(a.x as f32, a.z as f32, name, false)
            .unwrap();
        let (x, _, z) = other.position;
        let third = w.teleport_to_region(x, z, name, true).unwrap();
        assert!(!third.new_round);
        let (tx, _, tz) = third.position;
        assert_ne!((tx.floor() as i32, tz.floor() as i32), (a.x, a.z));
        assert_ne!((tx, tz), (x, z));
        let next = w.teleport_to_region(tx, tz, name, true).unwrap();
        assert!(next.new_round);
        assert_ne!(next.position, third.position);
        assert_eq!(w.region_visits[name].len(), 1);
        assert_eq!(w.region_visits["山涧"], streams);
        let (x, _, z) = next.position;
        assert!(!w.teleport_to_region(x, z, name, true).unwrap().new_round);
    }

    #[test]
    fn missing_target_does_not_clear_history() {
        let mut w = home();
        let site = w.terrain.waterfalls[0];
        w.record_region_visit(site.x as f32, site.z as f32);
        let before = w.region_visits["瀑布崖"].clone();
        w.terrain.waterfalls.clear();
        assert!(w.teleport_to_region(8., 8., "瀑布崖", true).is_none());
        assert_eq!(w.region_visits["瀑布崖"], before);
    }

    #[test]
    fn follows_narrow_connections_and_canonicalizes_polar_and_longitude_images() {
        let w = home();
        let size = w.terrain.surface_size.unwrap();
        // Verified continuous paths on the seeded terrain, including a thin bank.
        for (name, start, (x, z)) in [
            ("热带草原", (2, -6), (190, -64)),
            ("沙岸", (152, -82), (184, -78)),
        ] {
            let mut mask = RegionMask::default();
            mask.extend(&w.terrain, name, [start]);
            assert!(mask.contains(x, z));
            assert!(mask.contains(x + size, z));
            assert!(mask.contains(x - size / 2, size - 1 - z));
        }
    }

    #[test]
    fn visits_skip_entire_patches_but_keep_the_selected_biome() {
        for name in ["热带雨林", "热带海洋"] {
            let mut w = home();
            let (x, z, _) = w.find_nearest_region(8., 8., name).unwrap();
            w.record_region_visit(x as f32, z as f32);
            let first = w.teleport_to_region(8., 8., name, false).unwrap();
            assert_eq!(
                (first.position.0, first.position.2),
                (x as f32 + 0.5, z as f32 + 0.5)
            );
            let second = w
                .teleport_to_region(first.position.0, first.position.2, name, true)
                .unwrap();
            assert!(!second.new_round);
            assert!(second.distance > if name == "热带海洋" { 4096 } else { 100 });
            let (tx, _, tz) = second.position;
            assert_eq!(
                w.terrain
                    .column_at(tx.floor() as i32, tz.floor() as i32)
                    .biome_name,
                name
            );
        }
    }
}
