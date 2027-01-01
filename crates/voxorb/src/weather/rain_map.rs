//! Share the first surface hit by precipitation with the puddle shader.
//! Slice zero holds absolute roof heights. The remaining slices are a small
//! camera-local voxel volume for reflections, in (x, z, height) order.
use crate::{
    state::{GameSession, SceneMode},
    voxel_render::MainCamera,
};
use bevy::{
    prelude::*,
    render::{
        render_asset::RenderAssetUsages,
        render_resource::{Extent3d, TextureDimension, TextureFormat},
    },
};
use voxorb_core::{
    blocks::block_def,
    terrain_common::{CHUNK, CHUNK_USIZE, HEIGHT},
    world::{Chunk, World as VoxelWorld},
};

const CHUNKS: usize = 4;
const SIDE: usize = CHUNKS * CHUNK_USIZE;
const AREA: usize = SIDE * SIDE;
const LAYERS: usize = 32;
const MISSING: u8 = 255;

#[derive(PartialEq)]
struct Region {
    origin: IVec3,
    seed: i32,
    revisions: [Option<u32>; CHUNKS * CHUNKS],
}

#[derive(Resource)]
pub(crate) struct RainMap {
    pub image: Handle<Image>,
    region: Option<Region>,
}

impl FromWorld for RainMap {
    fn from_world(world: &mut World) -> Self {
        let image = world.resource_mut::<Assets<Image>>().add(Image::new_fill(
            Extent3d {
                width: SIDE as u32,
                height: SIDE as u32,
                depth_or_array_layers: LAYERS as u32 + 1,
            },
            TextureDimension::D3,
            &[0],
            TextureFormat::R8Uint,
            RenderAssetUsages::default(),
        ));
        Self {
            image,
            region: None,
        }
    }
}

impl RainMap {
    pub fn origin(&self) -> Option<IVec3> {
        self.region.as_ref().map(|r| r.origin)
    }

    pub(super) fn roofs<'a>(
        &self,
        images: &'a Assets<Image>,
    ) -> Option<impl Fn(i32, i32) -> Option<f32> + 'a> {
        let origin = self.origin()?;
        let data = &images.get(&self.image)?.data[..AREA];
        Some(move |x, z| {
            let local = (IVec2::new(x, z) - origin.xz()).as_uvec2();
            if local.max_element() >= SIDE as u32 {
                return None;
            }
            let i = local.y as usize * SIDE + local.x as usize;
            (data[i] != MISSING).then_some(data[i] as f32)
        })
    }
}

pub(crate) fn sync_rain_map(
    s: Res<GameSession>,
    camera: Single<(&MainCamera, &Transform)>,
    mut map: ResMut<RainMap>,
    mut images: ResMut<Assets<Image>>,
) {
    let (view, tf) = *camera;
    let eye = tf.translation;
    if s.scene != SceneMode::Surface
        || s.weather.precipitation < super::VISIBLE_PRECIPITATION
        || view.underground >= 1.
        || s.player.eye_in_water
        || s.player.eye_in_lava
        || eye.y > s.weather.regime.deck().x + 16.
    {
        if map.region.is_some() {
            map.region = None;
        }
        return;
    }
    // Snap to chunks. Even just before recentering the nearest map edge
    // is 24 blocks away, beyond the particles and visible puddles.
    let center = (eye.xz() / CHUNK as f32).round().as_ivec2();
    let x = center.x - CHUNKS as i32 / 2;
    let z = center.y - CHUNKS as i32 / 2;
    let y = (eye.y / 8.).round() as i32 * 8 - LAYERS as i32 / 2;
    let world = &s.world;
    let region = Region {
        origin: IVec3::new(x * CHUNK, y, z * CHUNK),
        seed: world.terrain.seed,
        revisions: std::array::from_fn(|i| {
            let key = world.chunk_key(x + (i % CHUNKS) as i32, z + (i / CHUNKS) as i32);
            world.chunks.get(&key).map(|c| c.mesh_revision)
        }),
    };
    if map.region.as_ref() == Some(&region) {
        return;
    }
    fill(
        world,
        region.origin,
        &mut images.get_mut(&map.image).unwrap().data,
    );
    map.region = Some(region);
}

fn fill(world: &VoxelWorld, origin: IVec3, data: &mut [u8]) {
    let defs: [_; 256] = std::array::from_fn(|i| block_def(i as u8));
    data.fill(0);
    for i in 0..AREA {
        let (x, z) = world.canonical_xz(origin.x + (i % SIDE) as i32, origin.z + (i / SIDE) as i32);
        let (key, lx, lz) = VoxelWorld::chunk_of(x, z);
        let Some(chunk) = world.chunks.get(&key) else {
            data[i] = MISSING;
            continue;
        };
        let at = |y: i32| chunk.data[Chunk::idx(lx, y as usize, lz)];
        // Skylight alone would allow rain through a glass roof.
        for y in (0..=chunk.max_y).rev() {
            let def = &defs[at(y) as usize];
            if def.blocks_precipitation() {
                data[i] = (y + 1) as u8;
                break;
            }
        }
        for y in origin.y.max(0)..(origin.y + LAYERS as i32).min(HEIGHT).min(chunk.max_y + 1) {
            let id = at(y);
            let def = &defs[id as usize];
            if !def.transparent || def.foliage {
                data[i + (y - origin.y + 1) as usize * AREA] = id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::{
        block_ids::block,
        planets::{create_planet, PlanetTerrain, PlanetType, Richness},
        terrain_common::CHUNK_VOLUME,
    };

    #[test]
    fn precipitation_stops_at_glass_and_follows_roof_edits() {
        let config = create_planet(PlanetType::Life, Richness::Normal, None);
        let mut world = VoxelWorld::new(PlanetTerrain::new(12345, config, Some(153600)));
        let mut data = vec![0; AREA * (LAYERS + 1)];
        let origin = IVec3::new(153600, 96, 0);
        let i = 3 * SIDE + 2;
        fill(&world, origin, &mut data);
        assert_eq!(data[i], MISSING);
        world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
        world.set_block(2, 102, 3, block::STONE, 0);
        world.set_block(2, 103, 3, block::WATER, 0);
        world.set_block(2, 126, 3, block::GLASS, 0);
        fill(&world, origin, &mut data);
        assert_eq!(data[i], 127);
        assert_eq!(data[i + 7 * AREA], block::STONE);
        assert_eq!(data[i + 8 * AREA], block::AIR);
        world.set_block(2, 126, 3, block::AIR, 0);
        fill(&world, origin, &mut data);
        assert_eq!(data[i], 104);
    }
}
