#![allow(dead_code)] // Bevy 0.15 ShaderType generates unused layout check functions.
//! Keep voxel light independent of solar irradiance. The same projection runs
//! in the depth and forward passes so curved high-altitude tiles still occlude.
use crate::{
    clouds::{CloudImages, CloudProjection},
    state::{GameSession, GameSettings, SceneMode},
    voxel_render::{MainCamera, VoxelMaterials},
    weather::{sync_rain_map, RainMap},
};
use bevy::{
    asset::load_internal_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::{
        render_asset::RenderAssetUsages,
        render_resource::{
            AsBindGroup, Extent3d, ShaderRef, ShaderType, TextureDimension, TextureFormat,
        },
    },
};
use voxorb_core::{
    block_ids::item,
    blocks::light_emit,
    planet_frame::{smooth_band, SURFACE_DATUM},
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
                    .after(sync_rain_map)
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
    #[texture(103)]
    cracks: Handle<Image>,
    #[texture(104, dimension = "3d", sample_type = "u_int")]
    rain_map: Handle<Image>,
    #[texture(105, dimension = "3d")]
    #[sampler(106)]
    noise: Handle<Image>,
}

impl TerrainExtension {
    pub fn new(clouds: &CloudImages, cracks: &Handle<Image>, rain: &RainMap) -> Self {
        Self {
            cloud_shadow: clouds.shadow.clone(),
            cracks: cracks.clone(),
            rain_map: rain.image.clone(),
            noise: clouds.noise.clone(),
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
    rain_map: Vec4,
    water: Vec4,
    mining: Vec4,
}

const STAGES: u8 = 10;
const SIDE: usize = 32;

/// Each hex digit marks the first stage at which a fissure reaches that pixel.
/// Bake the dark grooves and their lit lower edges once for all terrain materials.
pub fn crack_atlas() -> Image {
    let pattern: Vec<_> = include_str!("../assets/mining.txt")
        .lines()
        .flat_map(str::chars)
        .map(|c| c.to_digit(16).unwrap_or(255) as u8)
        .collect();
    assert_eq!(pattern.len(), SIDE * SIDE);
    let mut pixels = Vec::with_capacity(SIDE * SIDE * STAGES as usize);
    for stage in 1..=STAGES {
        for (i, &start) in pattern.iter().enumerate() {
            // 192 is neutral. Older cracks deepen as new branches spread.
            let shade = if start <= stage {
                50 - (stage - start).min(6) * 7
            } else if i >= SIDE && pattern[i - SIDE] <= stage {
                238
            } else {
                192
            };
            pixels.push(shade);
        }
    }
    Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32 * STAGES as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn mining_target(session: &GameSession) -> Vec4 {
    let p = &session.player;
    let Some(hit) = session.ray_hit else {
        return Vec4::ZERO;
    };
    if p.mode != GameMode::Survival
        || p.mining_progress <= 0.
        || p.mining_target != Some(session.world.canonical_pos(hit.bx, hit.by, hit.bz))
    {
        return Vec4::ZERO;
    }
    // Mesh vertices use the visible chart, even across a planet seam.
    let center = Vec3::new(hit.bx as f32, hit.by as f32, hit.bz as f32) + Vec3::splat(0.5);
    let stage = (p.mining_progress * STAGES as f32).floor() + 1.;
    center.extend(stage.min(STAGES as f32))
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
    let eye = Vec3::from_array(p.eye_pos());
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
        mining: mining_target(session),
        wetness: Vec4::new(
            session.weather.precipitation,
            session.weather.snow as u8 as f32,
            session.weather.regime.deck().x,
            session.weather.downpour(),
        ),
        water: Vec4::new(
            (session.simulation_seconds % (std::f64::consts::TAU * 10.)) as f32,
            if p.eye_in_water {
                session.sun_factor * settings.brightness
            } else {
                0.
            },
            0.,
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
    rain: Res<RainMap>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
) {
    if session.scene != SceneMode::Surface {
        return;
    }
    let mut params = parameters(&session, &settings);
    params.lighting.w = main.underground;
    params.water.w = params.water.y * main.water_absorption;
    params.water.y -= params.water.w;
    if main.underground >= 1. {
        params.cloud_anchor.w = 0.;
    }
    let puddles = rain
        .origin()
        .filter(|_| !session.weather.snow)
        .map_or(Vec4::ZERO, |origin| {
            origin.as_vec3().extend(1. - main.underground)
        });
    for h in [
        &handles.opaque,
        &handles.cutout,
        &handles.leaves,
        &handles.transparent,
    ] {
        params.water.z = f32::from(h == &handles.cutout);
        params.rain_map = if h == &handles.opaque {
            puddles
        } else {
            Vec4::ZERO
        };
        // A roof edit replaces the GPU image even when the clock is paused.
        let rebind = h == &handles.opaque && rain.is_changed();
        if materials
            .get(h)
            .is_some_and(|m| rebind || m.extension.params != params)
        {
            materials.get_mut(h).unwrap().extension.params = params;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input_sim::step_simulation_and_interactions, session_tests::Scratch, state::UiState,
    };
    use bevy::{
        input::mouse::MouseMotion,
        window::{CursorGrabMode, PrimaryWindow},
    };
    use voxorb_core::block_ids::block;

    #[test]
    #[allow(clippy::chunks_exact_to_as_chunks)]
    fn each_crack_stage_adds_branches_and_keeps_previous_ones() {
        let image = crack_atlas();
        let mut previous = vec![192; SIDE * SIDE];
        for stage in image.data.chunks_exact(SIDE * SIDE) {
            assert!(stage
                .iter()
                .zip(&previous)
                .any(|(&now, &old)| now < 192 && old >= 192));
            assert!(stage
                .iter()
                .zip(&previous)
                .all(|(&now, &old)| old >= 192 || now <= old));
            previous.copy_from_slice(stage);
        }
    }

    #[test]
    fn mining_follows_the_held_button_and_resets_on_target_change() {
        use crate::audio::Cue;
        let file = Scratch::new("mining");
        let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
        settings.dynamic_lights = false;
        game.player.set_mode(GameMode::Survival);
        game.player.x = 8.5;
        game.player.y = 192.;
        game.player.z = 10.5;
        game.player.yaw = 0.;
        game.player.pitch = 0.;
        game.world.ensure_chunk(0, 0);
        for x in 8..=10 {
            game.world.set_block(x, 191, 10, block::STONE, 0);
            game.world.set_block(
                x,
                193,
                8,
                if x == 10 { block::BEDROCK } else { block::DIRT },
                0,
            );
        }

        let mut app = App::new();
        let mut window = Window::default();
        window.cursor_options.grab_mode = CursorGrabMode::Locked;
        app.world_mut().spawn((window, PrimaryWindow));
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(50));
        let mut buttons = ButtonInput::default();
        buttons.press(MouseButton::Left);
        app.insert_resource(game)
            .insert_resource(settings)
            .insert_resource(time)
            .insert_resource(buttons)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<UiState>()
            .add_event::<MouseMotion>()
            .add_systems(Update, step_simulation_and_interactions);
        let tick = |app: &mut App| {
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
            parameters(
                app.world().resource::<GameSession>(),
                app.world().resource::<GameSettings>(),
            )
            .mining
        };
        let first = tick(&mut app);
        assert_eq!(
            app.world().resource::<GameSession>().sounds,
            [Cue::Mine(block::DIRT)]
        );
        assert_eq!(first.truncate(), Vec3::new(8.5, 193.5, 8.5));
        assert!(first.w >= 1.);
        for _ in 0..4 {
            tick(&mut app);
        }
        assert_eq!(app.world().resource::<GameSession>().sounds.len(), 1);
        assert!(tick(&mut app).w > first.w);
        assert_eq!(app.world().resource::<GameSession>().sounds.len(), 2);
        app.world_mut().resource_mut::<GameSession>().player.x = 9.5;
        assert_eq!(tick(&mut app), first + Vec4::X);
        app.world_mut().resource_mut::<GameSession>().player.x = 10.5;
        assert_eq!(tick(&mut app), Vec4::ZERO);
        assert_eq!(
            app.world().resource::<GameSession>().player.mining_progress,
            0.
        );
        app.world_mut().resource_mut::<GameSession>().player.x = 8.5;
        assert_eq!(tick(&mut app), first);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        assert_eq!(tick(&mut app), Vec4::ZERO);
    }
}
