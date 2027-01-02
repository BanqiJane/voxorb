//! World-aligned surface tiles beyond the simulated chunks. Only sample heights,
//! biomes and tree roots. No cave generation, voxel lighting or random ticks.
use crate::{
    state::{GameSession, GameSettings},
    voxel_render::{spawn_terrain, VoxelMaterials},
};
use bevy::{
    prelude::*,
    tasks::{block_on, poll_once, AsyncComputeTaskPool, Task},
};
use std::collections::{HashMap, HashSet};
use voxorb_core::{
    block_ids::block,
    leaf_textures::leaf_cube_uv,
    planets::{PlanetTerrain, PlanetType},
    terrain_common::CHUNK,
    textures::{block_tile_index, tile_uv, FaceRole},
    voyage::GraphicsQuality,
    water::fluid_top_height,
    world::{voxel_light, BlockPos, ChunkMeshData, MeshBuffer},
};

// Each bit represents one of the 4x4 chunks in a tile. Coordinates here are
// always in the player's current chart, including across the poles.
const SIDE: i32 = 4;
const SIZE: i32 = SIDE * CHUNK;
const DIRECTIONS: [IVec2; 4] = [IVec2::NEG_X, IVec2::X, IVec2::NEG_Y, IVec2::Y];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct View {
    center: IVec2,
    near: i32,
    far: i32,
    quality: GraphicsQuality,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Tile {
    origin: IVec2,
    mask: u16,
    step: i32,
    trees: bool,
    // Sampling step across each edge, one entry per adjoining chunk. Include
    // it in the mesh key since a neighbor may change detail independently.
    edges: [[u8; SIDE as usize]; 4],
}

fn bit(local: IVec2) -> u16 {
    1 << (local.y * SIDE + local.x)
}

fn tile_covers(tiles: &HashMap<IVec2, (Tile, Vec<Entity>)>, chunk: IVec2) -> bool {
    let local = chunk.rem_euclid(IVec2::splat(SIDE));
    tiles
        .get(&(chunk - local))
        .is_some_and(|(tile, _)| tile.mask & bit(local) != 0)
}

fn has_chunk_mesh(session: &GameSession, chunk: IVec2) -> bool {
    let key = session.world.chunk_key(chunk.x, chunk.y);
    session.chunk_entities.contains_key(&key)
}

impl View {
    fn distance(self, chunk: IVec2) -> i32 {
        (chunk - self.center).abs().max_element()
    }

    fn detail(self, origin: IVec2) -> (i32, bool) {
        let d = self.distance(origin + SIDE / 2);
        let (fine, forest) = match self.quality {
            GraphicsQuality::Low => (6, 10),
            GraphicsQuality::Medium => (9, 14),
            GraphicsQuality::High => (14, 22),
        };
        let step = if d <= fine {
            2
        } else if d <= 16 {
            4
        } else if d <= 30 {
            8
        } else {
            16
        };
        (step, d <= forest)
    }

    fn edge_steps(self, origin: IVec2) -> [[u8; SIDE as usize]; 4] {
        DIRECTIONS.map(|dir| {
            let (step, _) = self.detail(origin + dir * SIDE);
            let along = IVec2::ONE - dir.abs();
            let first = origin + dir.max(IVec2::ZERO) * SIDE + dir.min(IVec2::ZERO);
            std::array::from_fn(|i| {
                if self.distance(first + along * i as i32) <= self.near {
                    1
                } else {
                    step as u8
                }
            })
        })
    }

    fn tiles(self) -> Vec<Tile> {
        let min = (self.center - self.far).div_euclid(IVec2::splat(SIDE));
        let max = (self.center + self.far).div_euclid(IVec2::splat(SIDE));
        let mut tiles = Vec::new();
        for z in min.y..=max.y {
            for x in min.x..=max.x {
                let origin = IVec2::new(x, z) * SIDE;
                let mut mask = 0;
                for i in 0..SIDE * SIDE {
                    let local = IVec2::new(i % SIDE, i / SIDE);
                    if self.distance(origin + local) > self.near {
                        mask |= bit(local);
                    }
                }
                if mask == 0 {
                    continue;
                }
                let (step, trees) = self.detail(origin);
                tiles.push(Tile {
                    origin,
                    mask,
                    step,
                    trees,
                    edges: self.edge_steps(origin),
                });
            }
        }
        // Pop nearest first. Sorting is only needed on chunk or settings changes.
        tiles.sort_unstable_by_key(|t| -(t.origin + SIDE / 2 - self.center).length_squared());
        tiles
    }
}

#[derive(Resource, Default)]
pub struct DistantTerrain {
    view: Option<View>,
    queue: Vec<Tile>,
    building: HashMap<IVec2, (Tile, Task<ChunkMeshData>)>,
    visible: HashMap<IVec2, (Tile, Vec<Entity>)>,
    hiding: Vec<IVec2>,
    retiring: Vec<(IVec2, Vec<Entity>)>,
}

fn remove(commands: &mut Commands, entities: &[Entity]) {
    for &entity in entities {
        commands.entity(entity).despawn();
    }
}

impl DistantTerrain {
    pub fn clear(&mut self, commands: &mut Commands) {
        for (_, (_, entities)) in self.visible.drain() {
            remove(commands, &entities);
        }
        for (_, entities) in self.retiring.drain(..) {
            remove(commands, &entities);
        }
        self.building.clear();
        self.hiding.clear();
        self.queue.clear();
        self.view = None;
    }

    pub fn retire(&mut self, (x, z): (i32, i32), entities: Vec<Entity>) {
        self.retiring.push((IVec2::new(x, z), entities));
    }

    #[cfg(test)]
    pub fn ready(&self) -> bool {
        self.view.is_some()
            && self.queue.is_empty()
            && self.building.is_empty()
            && self.hiding.is_empty()
            && self.retiring.is_empty()
    }

    #[cfg(test)]
    pub fn covers(&self, chunk: IVec2) -> bool {
        tile_covers(&self.visible, chunk) || self.retiring.iter().any(|(c, _)| *c == chunk)
    }

    fn replan(&mut self, view: View, commands: &mut Commands) {
        let tiles = view.tiles();
        let wanted: HashMap<_, _> = tiles.iter().map(|&tile| (tile.origin, tile)).collect();
        self.hiding.clear();
        self.visible.retain(|origin, (_, entities)| {
            if wanted.contains_key(origin) {
                return true;
            }
            if view.distance(*origin) <= view.near {
                self.hiding.push(*origin);
                return true;
            }
            remove(commands, entities);
            false
        });
        self.building
            .retain(|origin, (tile, _)| wanted.get(origin) == Some(tile));
        self.queue = tiles
            .into_iter()
            .filter(|tile| {
                !self.building.contains_key(&tile.origin)
                    && self
                        .visible
                        .get(&tile.origin)
                        .is_none_or(|(old, _)| old != tile)
            })
            .collect();
        self.view = Some(view);
    }

    pub fn sync(
        &mut self,
        session: &GameSession,
        settings: &GameSettings,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        mats: &VoxelMaterials,
    ) {
        let view = View {
            center: IVec2::new(
                session.player.x.floor() as i32,
                session.player.z.floor() as i32,
            )
            .div_euclid(IVec2::splat(CHUNK)),
            near: settings.render_distance,
            far: settings.distant_distance,
            quality: settings.quality,
        };
        if self.view != Some(view) {
            self.replan(view, commands);
        }

        // When the detailed radius grows, wait for its meshes before cutting a
        // hole in a distant tile or removing a tile that is now entirely near.
        self.hiding.retain(|origin| {
            if !self.visible[origin].0.replaced_by_chunks(0, session) {
                return true;
            }
            if let Some((_, old)) = self.visible.remove(origin) {
                remove(commands, &old);
            }
            false
        });
        // An 8- or 16-block sampling step needs at most 64 terrain columns,
        // compared to 1024 at step 2. Batch the small, treeless meshes more
        // aggressively without increasing the per-frame budget for forests.
        let mut uploaded = 0;
        self.building.retain(|origin, (tile, task)| {
            if uploaded + tile.cost() > 24
                || self
                    .visible
                    .get(origin)
                    .is_some_and(|(old, _)| !old.replaced_by_chunks(tile.mask, session))
            {
                return true;
            }
            let Some(data) = block_on(poll_once(task)) else {
                return true;
            };
            let entities = spawn_terrain(commands, meshes, mats, data, true);
            if let Some((_, old)) = self.visible.insert(*origin, (*tile, entities)) {
                remove(commands, &old);
            }
            uploaded += tile.cost();
            false
        });
        let mut pending: usize = self.building.values().map(|(tile, _)| tile.cost()).sum();
        while let Some(tile) = self.queue.pop_if(|tile| pending + tile.cost() <= 32) {
            pending += tile.cost();
            let terrain = session.world.terrain.clone();
            // A removed base also suppresses the tree in the distant forest.
            let mut edited = HashSet::new();
            if tile.trees && !session.world.edits.is_empty() {
                for i in 0..SIDE * SIDE {
                    if tile.mask & (1 << i) == 0 {
                        continue;
                    }
                    let c = tile.origin + IVec2::new(i % SIDE, i / SIDE);
                    let key = session.world.chunk_key(c.x, c.y);
                    if let Some(cells) = session.world.edits.get(&key) {
                        edited.extend(cells.keys().map(|&(x, y, z)| {
                            (key.0 * CHUNK + x as i32, y as i32, key.1 * CHUNK + z as i32)
                        }));
                    }
                }
            }
            let task =
                AsyncComputeTaskPool::get().spawn(async move { tile.build(&terrain, &edited) });
            self.building.insert(tile.origin, (tile, task));
        }
        // A quick turn or a second radius change can bring an evicted chunk
        // back into the near ring before its distant tile was ever uploaded.
        self.retiring.retain(|(chunk, entities)| {
            let distance = view.distance(*chunk);
            let replaced = if distance <= view.near {
                has_chunk_mesh(session, *chunk)
            } else {
                tile_covers(&self.visible, *chunk)
            };
            if distance <= view.far && !replaced {
                return true;
            }
            remove(commands, entities);
            false
        });
    }
}

fn face(
    buf: &mut MeshBuffer,
    p: Vec3,
    right: Vec3,
    up: Vec3,
    [u0, v0, u1, v1]: [f32; 4],
    tint: [f32; 4],
    id: u8,
) {
    buf.light
        .extend([voxel_light(1.0, 0.0, voxorb_core::blocks::light_emit(id)); 4]);
    let normal = right.cross(up).normalize();
    buf.push_quad(
        [p, p + right, p + up, p + right + up].map(|v| v.to_array()),
        normal.to_array(),
        [[u0, v1], [u1, v1], [u0, v0], [u1, v0]],
        [tint; 4],
        false,
    );
}

/// Emit the top and only the exposed portion of each wall.
fn column(
    buf: &mut MeshBuffer,
    p: Vec3,
    size: f32,
    id: u8,
    walls: [f32; 4],
    leaf_slot: Option<usize>,
) {
    let uv = |role| {
        if let Some(slot) = leaf_slot {
            leaf_cube_uv(slot)
        } else {
            tile_uv(block_tile_index(id, role))
        }
    };
    let x = Vec3::X * size;
    let z = Vec3::Z * size;
    face(buf, p + z, x, -z, uv(FaceRole::Top), [1.0; 4], id);
    let side = uv(FaceRole::Side);
    for (i, (corner, right)) in [(p, z), (p + x + z, -z), (p + x, -x), (p + z, x)]
        .into_iter()
        .enumerate()
    {
        let h = p.y - walls[i];
        if h > 0.0 {
            let up = Vec3::Y * h;
            face(
                buf,
                corner - up,
                right,
                up,
                side,
                if i < 2 {
                    [0.65, 0.65, 0.65, 1.0]
                } else {
                    [0.82, 0.82, 0.82, 1.0]
                },
                id,
            );
        }
    }
}

impl Tile {
    // The adjacent cell can span several finer samples, including individual
    // voxels on the near boundary. Only bridge down to the lowest of those
    // surfaces, never to the bottom of the world.
    fn edge_height(self, terrain: &PlanetTerrain, local: IVec2, side: usize) -> f32 {
        let dir = DIRECTIONS[side];
        let along = IVec2::ONE - dir.abs();
        let across = local + dir.max(IVec2::ZERO) * self.step + dir.min(IVec2::ZERO);
        let step = if across.min_element() >= 0 && across.max_element() < SIZE {
            // An unsampled cell inside this tile belongs to a full chunk.
            1
        } else {
            self.edges[side][(local.dot(along) / CHUNK) as usize] as i32
        };
        let cell = across.div_euclid(IVec2::splat(step)) * step;
        let first = self.origin * CHUNK + cell + step / 2;
        let mut height = terrain.height_at(first.x, first.y);
        for i in 1..self.step / step {
            let p = first + along * (i * step);
            height = height.min(terrain.height_at(p.x, p.y));
        }
        // Leave a small overlap while adjacent meshes are swapped asynchronously.
        (height - self.step.max(step)).max(0) as f32 + 0.96
    }

    fn cost(self) -> usize {
        if self.step >= 8 && !self.trees {
            1
        } else {
            4
        }
    }

    fn replaced_by_chunks(self, new_mask: u16, session: &GameSession) -> bool {
        let mut removed = self.mask & !new_mask;
        while removed != 0 {
            let i = removed.trailing_zeros() as i32;
            let c = self.origin + IVec2::new(i % SIDE, i / SIDE);
            if !has_chunk_mesh(session, c) {
                return false;
            }
            removed &= removed - 1;
        }
        true
    }

    fn build(self, terrain: &PlanetTerrain, edited: &HashSet<BlockPos>) -> ChunkMeshData {
        let mut data = ChunkMeshData::default();
        let start = self.origin * CHUNK;
        let n = SIZE / self.step;
        let sea = terrain.config.sea_level;
        let mut samples = vec![None; (n * n) as usize];
        for z in 0..n {
            for x in 0..n {
                let p = IVec2::new(x, z) * self.step;
                if self.mask & bit(p / CHUNK) == 0 {
                    continue;
                }
                let c = start + p + self.step / 2;
                let col = terrain.column_at(c.x, c.y);
                // Sample one bloom per distant terrain cell up to the tree
                // horizon. Reuse the edit mask so picked flowers stay absent.
                if self.trees && col.biome_name == "花海" {
                    let site = voxorb_core::surface_topology::surface_block(
                        c.x,
                        c.y,
                        terrain.surface_size.unwrap_or_default(),
                    );
                    let id = terrain.meadow_plant(site.x, site.z);
                    if voxorb_core::block_ids::is_flower_block(id)
                        && !edited.contains(&(site.x, col.height + 1, site.z))
                    {
                        let center = Vec3::new(c.x as f32, col.height as f32 + 0.96, c.y as f32);
                        let span = (self.step as f32 * 0.55).min(1.6);
                        for right in [Vec3::X + Vec3::Z, Vec3::X - Vec3::Z] {
                            face(
                                &mut data.cutout,
                                center - right * span * 0.5,
                                right * span,
                                Vec3::Y,
                                tile_uv(id),
                                [1.; 4],
                                id,
                            );
                        }
                    }
                }
                samples[(z * n + x) as usize] = Some((
                    col.height,
                    col.surface_block,
                    col.fluid_level(sea),
                    col.water_color,
                ));
            }
        }
        let lava = terrain.config.planet_type == PlanetType::Scorched;
        let size = self.step as f32;
        for z in 0..n {
            for x in 0..n {
                let Some((height, id, level, water_color)) = samples[(z * n + x) as usize] else {
                    continue;
                };
                let local = IVec2::new(x, z) * self.step;
                let walls = std::array::from_fn(|side| {
                    let IVec2 { x, y: z } = IVec2::new(x, z) + DIRECTIONS[side];
                    if (0..n).contains(&x) && (0..n).contains(&z) {
                        if let Some((y, ..)) = samples[(z * n + x) as usize] {
                            return y as f32 + 0.96;
                        }
                    }
                    self.edge_height(terrain, local, side)
                });
                let c = start + local;
                let p = Vec3::new(c.x as f32, height as f32 + 0.96, c.y as f32);
                column(&mut data.opaque, p, size, id, walls, None);
                if height < level {
                    let fluid = if lava { block::LAVA } else { block::WATER };
                    let surface = Vec3::new(
                        p.x,
                        level as f32 + fluid_top_height(fluid, 0, false),
                        p.z + size,
                    );
                    let buf = if lava {
                        &mut data.opaque
                    } else {
                        &mut data.transparent
                    };
                    face(
                        buf,
                        surface,
                        Vec3::X * size,
                        Vec3::NEG_Z * size,
                        tile_uv(block_tile_index(fluid, FaceRole::Top)),
                        if lava {
                            [1.0; 4]
                        } else {
                            water_color.surface_tint(level - height)
                        },
                        fluid,
                    );
                }
            }
        }
        if self.trees && terrain.config.planet_type == PlanetType::Life {
            for i in 0..SIDE * SIDE {
                if self.mask & (1 << i) == 0 {
                    continue;
                }
                let c = self.origin + IVec2::new(i % SIDE, i / SIDE);
                for tree in terrain.distant_trees(c.x, c.y) {
                    if tree.stage == voxorb_core::growth::TreeStage::Sapling
                        || edited.contains(&tree.base)
                    {
                        continue;
                    }
                    let cell = (IVec2::new(tree.x, tree.z) - start) / self.step;
                    let Some((ground, ..)) = samples[(cell.y * n + cell.x) as usize] else {
                        continue;
                    };
                    let top =
                        Vec3::new(tree.x as f32, (ground + tree.height) as f32, tree.z as f32);
                    let young = tree.stage == voxorb_core::growth::TreeStage::Young;
                    let r = if young {
                        tree.radius
                    } else {
                        tree.radius.max(1.4)
                    };
                    column(
                        &mut data.opaque,
                        top,
                        1.0,
                        tree.log,
                        [ground as f32; 4],
                        None,
                    );
                    let (above, below) = match tree.log {
                        _ if young => (1.0, 0.2),
                        block::ACACIA_LOG => (1.5, 0.7),
                        block::SPRUCE_LOG | block::PINE_LOG | block::POPLAR_LOG => {
                            (2.0, 0.55 * tree.height as f32)
                        }
                        _ => (r * 0.7, r * 0.6),
                    };
                    column(
                        &mut data.leaves,
                        top + Vec3::new(0.5 - r, above, 0.5 - r),
                        2.0 * r,
                        tree.leaves,
                        [top.y - below; 4],
                        Some(tree.leaf_slot),
                    );
                    if self.step <= 2 && !young {
                        // A second, inset tier breaks up the box silhouette and
                        // gives the masked atlas some depth when viewed from above.
                        let inner = r * 0.7;
                        column(
                            &mut data.leaves,
                            top + Vec3::new(0.5 - inner, above + 0.8, 0.5 - inner),
                            inner * 2.0,
                            tree.leaves,
                            [top.y - below - 0.4; 4],
                            Some(tree.leaf_slot),
                        );
                    }
                }
            }
        }
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::planets::{create_planet, Richness};

    #[test]
    fn every_chunk_in_range_has_one_level_of_detail() {
        for near in [2, 3, 4, 6, 12] {
            for center in [IVec2::ZERO, IVec2::new(-17, 3), IVec2::new(1, -32)] {
                let view = View {
                    center,
                    near,
                    far: 64,
                    quality: GraphicsQuality::Medium,
                };
                let mut covered = std::collections::HashSet::new();
                for tile in view.tiles() {
                    assert_eq!(CHUNK % tile.step, 0);
                    for i in 0..SIDE * SIDE {
                        let local = IVec2::new(i % SIDE, i / SIDE);
                        if tile.mask & bit(local) != 0 {
                            let chunk = tile.origin + local;
                            assert!(view.distance(chunk) > near);
                            assert!(covered.insert(chunk));
                        }
                    }
                }
                for z in -view.far..=view.far {
                    for x in -view.far..=view.far {
                        let chunk = center + IVec2::new(x, z);
                        assert_eq!(covered.contains(&chunk), view.distance(chunk) > near);
                    }
                }
            }
        }
    }

    #[test]
    fn seams_follow_finer_neighbors_and_full_chunks() {
        let terrain = PlanetTerrain::new(
            12345,
            create_planet(PlanetType::Life, Richness::Normal, None),
            Some(153600),
        );
        let tiles = View {
            center: IVec2::ZERO,
            near: 4,
            far: 12,
            quality: GraphicsQuality::Medium,
        }
        .tiles();
        // The tile at x=4 straddles the full-chunk boundary. The next
        // tile uses 4-block samples next to its 2-block samples.
        for (origin, local, step) in [(4, CHUNK, 1), (8, 0, 2)] {
            let tile = tiles
                .iter()
                .find(|t| t.origin == IVec2::new(origin, 0))
                .unwrap();
            assert_eq!(tile.step, step * 2);
            let x = origin * CHUNK + local - step + step / 2;
            for z in (0..SIZE).step_by(tile.step as usize) {
                let bottom = tile.edge_height(&terrain, IVec2::new(local, z), 0);
                let neighbor = terrain
                    .height_at(x, z + step / 2)
                    .min(terrain.height_at(x, z + step + step / 2));
                let gap = neighbor as f32 + 0.96 - bottom;
                assert!((0.0..=4.01).contains(&gap), "wrong seam at {x}, {z}: {gap}");
            }
            let mesh = tile.build(&terrain, &HashSet::new()).opaque;
            assert!(
                mesh.positions.iter().all(|p| p[1] > 1.0),
                "wall reaches y=0"
            );
        }
    }

    #[test]
    fn distant_flower_fields_follow_natural_blooms_and_harvests() {
        use voxorb_core::{galaxy::Galaxy, world::World};
        let galaxy = Galaxy::new(12345);
        let body = galaxy.home_system().find_body("p2").unwrap();
        let world = World::new(PlanetTerrain::new(
            body.seed,
            body.config,
            Some(body.size_blocks),
        ));
        let (x, z, _) = world.find_nearest_region(8., 8., "花海").unwrap();
        let origin = IVec2::new(x.div_euclid(CHUNK), z.div_euclid(CHUNK));
        let tile = Tile {
            origin,
            mask: 1,
            step: 2,
            trees: true,
            edges: [[2; SIDE as usize]; 4],
        };
        let terrain = &world.terrain;
        let mut harvested = HashSet::new();
        let data = terrain.generate_chunk(origin.x, origin.y);
        for z in (1..CHUNK).step_by(2) {
            for x in (1..CHUNK).step_by(2) {
                let pos = origin * CHUNK + IVec2::new(x, z);
                let y = terrain.height_at(pos.x, pos.y) + 1;
                let id = data[(x + z * CHUNK + y * CHUNK * CHUNK) as usize];
                if voxorb_core::block_ids::is_flower_block(id) {
                    harvested.insert((pos.x, y, pos.y));
                }
            }
        }
        assert!(!harvested.is_empty());
        let flowers = tile.build(terrain, &HashSet::new()).cutout;
        assert_eq!(flowers.positions.len(), harvested.len() * 8);
        assert!(tile.build(terrain, &harvested).cutout.is_empty());
    }

    #[test]
    fn distant_swamp_water_follows_the_local_surface_above_sea_level() {
        let terrain = PlanetTerrain::new(
            12345,
            create_planet(PlanetType::Life, Richness::Normal, None),
            Some(153600),
        );
        let tile = Tile {
            origin: IVec2::new(38, 42),
            mask: 1,
            step: 2,
            trees: false,
            edges: [[2; SIDE as usize]; 4],
        };
        let water = tile.build(&terrain, &HashSet::new()).transparent;
        assert!(!water.positions.is_empty());
        for (i, &[x, y, z]) in water.positions.iter().enumerate().step_by(4) {
            let col = terrain.column_at(x as i32 + 1, z as i32 - 1);
            let level = col.fluid_level(terrain.config.sea_level);
            assert!(level > terrain.config.sea_level);
            assert_eq!(y, level as f32 + fluid_top_height(block::WATER, 0, false));
            assert_eq!(
                water.colors[i],
                col.water_color.surface_tint(level - col.height)
            );
        }
    }

    #[test]
    fn surface_mesh_samples_the_correct_polar_chart_and_skips_near_chunks() {
        let terrain = PlanetTerrain::new(
            33,
            create_planet(PlanetType::Life, Richness::Normal, None),
            Some(1024),
        );
        let tile = Tile {
            origin: IVec2::new(-4, 32),
            mask: 1,
            step: 2,
            trees: true,
            edges: [[2; SIDE as usize]; 4],
        };
        let data = tile.build(&terrain, &HashSet::new());
        let mesh = data.opaque;
        let col = terrain.column_at(-63, 513);
        assert_eq!(mesh.positions[0], [-64.0, col.height as f32 + 0.96, 514.0]);
        assert_eq!(mesh.normals[0], [0.0, 1.0, 0.0]);
        assert!(mesh
            .positions
            .iter()
            .all(|p| (-64.0..=-48.0).contains(&p[0]) && (512.0..=528.0).contains(&p[2])));
        assert_eq!(mesh.positions.len(), mesh.uvs.len());
        assert!(mesh
            .indices
            .iter()
            .all(|&i| (i as usize) < mesh.positions.len()));
    }
}
