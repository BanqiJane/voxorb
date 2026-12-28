#![allow(dead_code)] // Bevy 0.15 ShaderType generates unused layout check functions.
//! Keep voxel light independent of solar irradiance. The same projection runs
//! in the depth and forward passes so curved high-altitude tiles still occlude.
use crate::{
    clouds::{CloudImages, CloudProjection},
    state::{GameSession, GameSettings, SceneMode},
    voxel_render::{sync_camera_and_lighting, MainCamera, VoxelMaterials},
};
use bevy::{
    asset::load_internal_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderRef, ShaderType},
};
use voxorb_core::{
    block_ids::item,
    blocks::light_emit,
    planet_frame::{smooth_band, SURFACE_DATUM, SURFACE_EYE},
    player::GameMode,
};

const TERRAIN: Handle<Shader> = Handle::weak_from_u128(0x7e69_1234_a23d_4aa5_ae81_be34_1ea5_439a);
pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;
pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, TERRAIN, "shaders/terrain.wgsl", Shader::from_wgsl);
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default())
            .add_systems(
                Update,
                sync_terrain_material
                    .after(sync_camera_and_lighting)
                    .in_set(crate::SceneSync),
            );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Default)]
pub struct TerrainExtension {
    #[uniform(100)]
    params: TerrainParams,
    #[texture(101)]
    #[sampler(102)]
    cloud_shadow: Handle<Image>,
}

impl TerrainExtension {
    pub fn new(clouds: &CloudImages) -> Self {
        Self {
            cloud_shadow: clouds.shadow.clone(),
            ..default()
        }
    }
}

#[derive(ShaderType, Clone, Copy, Default, PartialEq)]
struct TerrainParams {
    projection: Vec4,
    lighting: Vec4,
    sources: [Vec4; 5],
    cloud_anchor: Vec4,
    cloud_slope: Vec4,
    wetness: Vec4,
}

impl MaterialExtension for TerrainExtension {
    fn vertex_shader() -> ShaderRef {
        TERRAIN.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        TERRAIN.into()
    }
    fn fragment_shader() -> ShaderRef {
        TERRAIN.into()
    }
}

fn emission(id: u16) -> u8 {
    if id == item::IRON_BUCKET_LAVA {
        15
    } else {
        u8::try_from(id).map_or(0, light_emit)
    }
}

fn parameters(session: &GameSession, settings: &GameSettings) -> TerrainParams {
    let p = &session.player;
    let eye = Vec3::new(p.x, p.y + SURFACE_EYE as f32, p.z);
    let curve = smooth_band(eye.y as f64, 215., 299.) as f32;
    let radius = session.current_body.size_blocks as f32 / std::f32::consts::PI;
    let shadow = CloudProjection::new(session, settings);
    let mut params = TerrainParams {
        projection: if curve > 0. {
            Vec4::new(p.x, p.z, radius, curve)
        } else {
            Vec4::ZERO
        },
        lighting: Vec4::new(settings.brightness, SURFACE_DATUM as f32, 0., 0.),
        wetness: Vec4::new(
            session.weather.precipitation,
            session.weather.snow as u8 as f32,
            session.weather.regime.deck().x,
            0.,
        ),
        cloud_anchor: shadow.anchor,
        cloud_slope: shadow.slope,
        ..default()
    };
    if !settings.dynamic_lights {
        return params;
    }
    let mut count = 0;
    if p.mode != GameMode::Spectator {
        let power = p.inventory.slots[p.selected_slot]
            .as_ref()
            .map_or(0, |s| emission(s.id));
        if power > 0 {
            params.sources[0] = (eye - Vec3::Y * 0.32).extend(power as f32);
            count = 1;
        }
    }
    // Bound fragment cost even when a stack of items scatters on the ground.
    let mut nearby = Vec::new();
    for d in &session.drops.drops {
        let power = emission(d.id);
        if power == 0 {
            continue;
        }
        let pos = Vec3::new(d.x, d.y + 0.35, d.z);
        let distance = pos.distance_squared(eye);
        if distance < 32. * 32. {
            nearby.push((distance, pos.extend(power as f32)));
        }
    }
    nearby.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (_, light) in nearby.into_iter().take(4) {
        params.sources[count] = light;
        count += 1;
    }
    params.lighting.z = count as f32;
    params
}

fn sync_terrain_material(
    session: Res<GameSession>,
    settings: Res<GameSettings>,
    main: Single<&MainCamera>,
    handles: Res<VoxelMaterials>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
) {
    if session.scene != SceneMode::Surface {
        return;
    }
    let mut params = parameters(&session, &settings);
    params.lighting.w = main.underground;
    if main.underground >= 1. {
        params.cloud_anchor.w = 0.;
    }
    for h in [
        &handles.opaque,
        &handles.cutout,
        &handles.leaves,
        &handles.transparent,
    ] {
        if materials
            .get(h)
            .is_some_and(|m| m.extension.params != params)
        {
            materials.get_mut(h).unwrap().extension.params = params;
        }
    }
}
