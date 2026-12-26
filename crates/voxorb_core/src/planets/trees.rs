//! Deterministic tree spacing across chunk boundaries, longitudes and polar charts.
//! Each four-block cell proposes one root. A larger (priority, x, z) wins when
//! crowns overlap, so the result never depends on the order of chunk generation.
use super::{smooth01, PlanetTerrain, PlanetType};
use crate::block_ids::TreeSpeciesId;
use crate::noise::hash2;
use crate::surface_topology::surface_block;
use crate::terrain_common::{
    build_tree_cells, pick_poplar_leaves, tree_species_spec, write_tree_to_chunk, CHUNK, HEIGHT,
};

const CELL: i32 = 4;
const MAX_RADIUS: f64 = 4.8;

#[derive(Clone, Copy, Debug)]
struct Root {
    // Canonical coordinates seed the generator. Local ones place the voxels.
    x: i32,
    z: i32,
    local_x: i32,
    local_z: i32,
    flipped: bool,
    priority: f64,
}

#[derive(Clone, Copy, Debug)]
struct Tree {
    root: Root,
    ground: i32,
    species: TreeSpeciesId,
    radius: f64,
    giant: bool,
}

impl Tree {
    fn trunk_and_leaves(self, seed: i32) -> (i32, u8) {
        let spec = tree_species_spec(self.species);
        let (lo, hi) = if self.giant {
            (spec.giant_min, spec.giant_max)
        } else {
            (spec.min_trunk, spec.max_trunk)
        };
        let r = self.root;
        let height = lo + (hash2(r.x, r.z, seed ^ 0x6529) * (hi - lo + 1) as f64) as i32;
        let leaves = if self.species == TreeSpeciesId::Poplar {
            pick_poplar_leaves(hash2(r.x, r.z, seed ^ 0x4b93))
        } else {
            spec.leaves
        };
        (height, leaves)
    }

    fn center(self) -> (f64, f64) {
        let offset = if self.giant { 0.5 } else { 0.0 };
        (
            self.root.local_x as f64 + offset,
            self.root.local_z as f64 + if self.root.flipped { -offset } else { offset },
        )
    }
}

/// Tree silhouette for rendering outside the simulated voxel world.
pub struct DistantTree {
    pub x: i32,
    pub z: i32,
    pub height: i32,
    pub radius: f32,
    pub log: u8,
    pub leaves: u8,
}

fn forest(biome: &str) -> Option<(f64, TreeSpeciesId, TreeSpeciesId)> {
    use TreeSpeciesId::*;
    Some(match biome {
        "热带雨林" => (1.35, Jungle, Jungle),
        "热带季雨林" => (0.90, Jungle, Acacia),
        "热带沼泽" => (0.95, Mangrove, Mangrove),
        "热带草原" => (0.34, Acacia, Acacia),
        "温带沼泽" => (0.72, Oak, Poplar),
        "温带阔叶林" => (1.0, Oak, Birch),
        "黑森林" => (1.25, DarkOak, Oak),
        "白桦林" => (0.95, Birch, Birch),
        "杨树林" => (0.90, Poplar, Oak),
        "温带草原" => (0.25, Oak, Poplar),
        "温带荒原" => (0.12, Poplar, Oak),
        "针叶林" => (1.05, Spruce, Pine),
        "寒带草原" => (0.26, Pine, Spruce),
        "寒带苔原" => (0.08, Spruce, Spruce),
        "林地" => (1.0, Oak, Oak),
        "草地" => (0.27, Oak, Oak),
        _ => return None,
    })
}

impl PlanetTerrain {
    fn root_for_cell(&self, cx: i32, cz: i32) -> Root {
        let p = surface_block(cx, cz, self.surface_size.unwrap_or_default() / CELL);
        let offset = |salt| (hash2(p.x, p.z, self.seed ^ salt) * CELL as f64) as i32;
        let (ox, oz) = (offset(0x2f6e), offset(0x7a1b));
        let (x, z) = (p.x * CELL + ox, p.z * CELL + oz);
        Root {
            x,
            z,
            local_x: cx * CELL + ox,
            local_z: cz * CELL + if p.flip_z { CELL - 1 - oz } else { oz },
            flipped: p.flip_z,
            priority: hash2(x, z, self.seed ^ 0x91d3),
        }
    }

    fn tree_candidate(&self, root: Root) -> Option<Tree> {
        let (x, z) = (root.x, root.z);
        let roll = hash2(x, z, self.seed ^ 0xf4ad);
        let chance = self.config.richness.tree_density() * 12.0;
        if roll >= chance * 1.4 {
            return None;
        }
        let col = self.column_at(x, z);
        let (factor, primary, secondary) = forest(col.biome_name)?;
        let polar = if self.polar_climate_width > 0 {
            1.0 - smooth01((self.polar_climate_at(x, z) - 0.12) / 0.30)
        } else {
            1.0
        };
        if roll >= chance * factor * polar {
            return None;
        }
        if self.waterfalls.iter().any(|w| {
            let (along, across) = w.local(x, z);
            along.abs() <= w.radius && across.abs() <= 4
        }) {
            return None;
        }
        let species = if hash2(x, z, self.seed ^ 0x39e5) < 0.68 {
            primary
        } else {
            secondary
        };
        let def = tree_species_spec(species);
        let giant_chance = if matches!(col.biome_name, "热带雨林" | "针叶林" | "黑森林") {
            0.11
        } else {
            0.07
        };
        let giant = def.can_giant
            && hash2(x, z, self.seed ^ 0x8e3d) < giant_chance
            && col.height + def.giant_max + 8 < HEIGHT
            && {
                let base = [
                    col.height,
                    self.height_at(x + 1, z),
                    self.height_at(x, z + 1),
                    self.height_at(x + 1, z + 1),
                ];
                let min = *base.iter().min().unwrap();
                min >= self.config.sea_level && base.iter().max().unwrap() - min <= 2
            };
        let radius = if giant {
            def.giant_crown_radius * 0.92 + 0.35
        } else {
            def.crown_radius
                * match species {
                    TreeSpeciesId::Acacia => 0.95,
                    TreeSpeciesId::Mangrove => 0.90,
                    _ => 0.85,
                }
        };
        Some(Tree {
            root,
            ground: col.height,
            species,
            radius,
            giant,
        })
    }

    fn tree_in_cell(&self, cx: i32, cz: i32) -> Option<Tree> {
        if self.config.planet_type != PlanetType::Life {
            return None;
        }
        let root = self.root_for_cell(cx, cz);
        let tree = self.tree_candidate(root)?;
        let (x, z) = tree.center();
        let reach = tree.radius + MAX_RADIUS + 1.0;
        let span = (reach / CELL as f64).ceil() as i32;
        for dz in -span..=span {
            for dx in -span..=span {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let other = self.root_for_cell(cx + dx, cz + dz);
                if (other.priority, other.x, other.z) <= (root.priority, root.x, root.z) {
                    continue;
                }
                if (x - other.local_x as f64).powi(2) + (z - other.local_z as f64).powi(2)
                    > reach * reach
                {
                    continue;
                }
                let Some(other) = self.tree_candidate(other) else {
                    continue;
                };
                let (ox, oz) = other.center();
                if (x - ox).powi(2) + (z - oz).powi(2) < (tree.radius + other.radius).powi(2) {
                    return None;
                }
            }
        }
        Some(tree)
    }

    pub fn distant_trees(&self, cx: i32, cz: i32) -> Vec<DistantTree> {
        let mut trees = Vec::new();
        let cells = |c: i32| c * (CHUNK / CELL)..(c + 1) * (CHUNK / CELL);
        for gz in cells(cz) {
            for gx in cells(cx) {
                let Some(t) = self.tree_in_cell(gx, gz) else {
                    continue;
                };
                let (height, leaves) = t.trunk_and_leaves(self.seed);
                trees.push(DistantTree {
                    x: t.root.local_x,
                    z: t.root.local_z,
                    height,
                    radius: t.radius as f32,
                    log: tree_species_spec(t.species).log,
                    leaves,
                });
            }
        }
        trees
    }

    pub(super) fn generate_trees(&self, data: &mut [u8], cx: i32, cz: i32) {
        let (x0, z0) = (cx * CHUNK, cz * CHUNK);
        let cells = |x: i32| (x - 6).div_euclid(CELL)..=(x + CHUNK + 5).div_euclid(CELL);
        for gz in cells(z0) {
            for gx in cells(x0) {
                let Some(t) = self.tree_in_cell(gx, gz) else {
                    continue;
                };
                let r = t.root;
                let (height, leaves) = t.trunk_and_leaves(self.seed);
                let mut blocks = build_tree_cells(
                    t.species,
                    (r.x, t.ground, r.z),
                    height,
                    self.seed,
                    t.giant,
                    Some(leaves),
                );
                if r.flipped {
                    for b in &mut blocks {
                        b.dz = -b.dz;
                    }
                }
                write_tree_to_chunk(data, x0, z0, r.local_x, r.local_z, &blocks);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planets::{create_planet, Richness};
    #[test]
    fn adjacent_chunks_and_mirrored_bands_agree_on_root_spacing() {
        let t = PlanetTerrain::new(
            12345,
            create_planet(PlanetType::Life, Richness::Lush, None),
            Some(1024),
        );
        let mut seen: Vec<Tree> = vec![];
        for cz in -18..=18 {
            for cx in 114..=142 {
                let Some(tree) = t.tree_in_cell(cx, cz) else {
                    continue;
                };
                let duplicate = t.tree_in_cell(cx - 256, cz).unwrap();
                assert_eq!(
                    (duplicate.root.x, duplicate.root.z),
                    (tree.root.x, tree.root.z)
                );
                let reflected = t.tree_in_cell(cx + 128, 255 - cz).unwrap();
                assert_eq!(
                    (reflected.root.x, reflected.root.z),
                    (tree.root.x, tree.root.z)
                );
                let (x, z) = tree.center();
                for other in &seen {
                    let (ox, oz) = other.center();
                    assert!((x - ox).hypot(z - oz) >= tree.radius + other.radius);
                }
                seen.push(tree);
            }
        }
        assert!(seen.len() > 12);
    }
}
