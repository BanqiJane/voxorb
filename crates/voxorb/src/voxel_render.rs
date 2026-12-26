//! Bevy 3D voxel rendering: procedural pixel-art atlas, chunk mesh streaming,
//! sun directional light + shadows, sky/eclipse color, clouds, block outline, mobs, boats, drops, and player model.

use crate::distant::DistantTerrain;
use crate::space_render::ORBITAL_BLEND_START_Y;
use crate::state::{GameSession, GameSettings, SceneMode};
use crate::terrain_material::TerrainMaterial;
use bevy::core_pipeline::fxaa::Fxaa;
use bevy::image::ImageSampler;
use bevy::pbr::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster,
    NotShadowReceiver, ShadowFilteringMethod,
};
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::{NoFrustumCulling, RenderLayers};
use bevy::render::{
    camera::{sort_cameras, CameraOutputMode, ExtractedCamera, NormalizedRenderTarget},
    view::{prepare_view_targets, ExtractedView},
    Extract, ExtractSchedule, Render, RenderApp, RenderSet,
};
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use voxorb_core::leaf_textures::{build_leaf_atlas, LEAF_ATLAS_SIZE};
use voxorb_core::noise::{fbm_2d, fbm_3d};
use voxorb_core::perspective::{
    perspective_offset, perspective_rotation, unobstructed_distance, Perspective,
    THIRD_PERSON_DISTANCE,
};
use voxorb_core::planet_frame::{smooth_band, HANDOFF_ALTITUDE, SURFACE_EYE};
use voxorb_core::planets::AtmosphereTier;
use voxorb_core::player::GameMode;
use voxorb_core::shapes::aabb_blocked;
use voxorb_core::surface_topology::surface_block;
use voxorb_core::terrain_common::CHUNK;
use voxorb_core::textures::{ATLAS_HEIGHT, ATLAS_WIDTH};
use voxorb_core::voyage::GraphicsQuality;
use voxorb_core::world::{ChunkKey, ChunkMeshData, MeshBuffer};

#[cfg_attr(test, derive(Default))]
#[derive(Resource)]
pub struct VoxelMaterials {
    pub held: Handle<StandardMaterial>,
    pub opaque: Handle<TerrainMaterial>,
    pub transparent: Handle<TerrainMaterial>,
    pub cutout: Handle<TerrainMaterial>,
    pub leaves: Handle<TerrainMaterial>,
    pub cloud_mat: Handle<StandardMaterial>,
}

// Keep the surface meshes resident when diving so resurfacing needs no rebuild.
const DISTANT_LAYER: usize = 3;

#[derive(Component, Default)]
pub struct MainCamera {
    pub underground: f32,
}

#[derive(Component)]
pub struct SunLight;

#[derive(Component)]
pub struct ChunkMeshTag;

#[derive(Component)]
pub struct CloudLayerMesh;

#[derive(Resource, Default)]
struct CloudCache {
    body_id: String,
    seed: i32,
    surface_size: Option<i32>,
    bx: i32,
    bz: i32,
    drift: f64,
    valid: bool,
}

pub struct VoxelRenderPlugin;

impl Plugin for VoxelRenderPlugin {
    fn build(&self, app: &mut App) {
        app.sub_app_mut(RenderApp)
            .add_systems(ExtractSchedule, extract_scale)
            .add_systems(
                Render,
                scale_views
                    .in_set(RenderSet::ManageViews)
                    .after(sort_cameras)
                    .before(prepare_view_targets),
            );
        app.init_resource::<CloudCache>()
            .init_resource::<DistantTerrain>()
            .add_systems(First, pace_frames.before(bevy::time::TimeSystem))
            .add_systems(Startup, setup_scene_and_materials)
            .add_systems(
                PostUpdate,
                sync_quality
                    .before(bevy::pbr::SimulationLightSystems::UpdateDirectionalLightCascades),
            )
            .add_systems(
                Update,
                (
                    sync_camera_and_lighting,
                    sync_clouds,
                    stream_and_mesh_chunks,
                    draw_dynamic_world_gizmos,
                )
                    .in_set(crate::SceneSync),
            );
    }
}

// Wait only for the unused portion of a frame, before input processing.
fn pace_frames(
    settings: Res<GameSettings>,
    ui: Res<crate::state::UiState>,
    mut previous: Local<Option<Instant>>,
) {
    let fps = if ui.modal == crate::state::ActiveModal::Pause {
        30
    } else {
        settings.max_fps
    };
    if let (Some(start), 1..) = (*previous, fps) {
        let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
        if let Some(wait) = interval.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    *previous = Some(Instant::now());
}

#[derive(Resource)]
struct RenderScale(u32);

fn extract_scale(mut commands: Commands, settings: Extract<Res<GameSettings>>) {
    commands.insert_resource(RenderScale(settings.render_scale));
}

// The world and hand cameras share one intermediate color texture.
// Scale only those buffers. Bevy's final blit and egui use the native window.
fn scale_views(
    scale: Res<RenderScale>,
    mut views: Query<(&mut ExtractedCamera, &mut ExtractedView), With<Camera3d>>,
) {
    let last = views.iter().map(|(camera, _)| camera.order).max();
    for (mut camera, mut view) in &mut views {
        if camera.viewport.is_some()
            || !matches!(camera.target, Some(NormalizedRenderTarget::Window(_)))
        {
            continue;
        }
        if Some(camera.order) != last {
            camera.output_mode = CameraOutputMode::Skip;
        }
        if scale.0 < 100 {
            if let Some(size) = camera.physical_target_size {
                let scaled = ((size * scale.0 + 50) / 100).max(UVec2::ONE);
                camera.physical_target_size = Some(scaled);
                camera.physical_viewport_size = Some(scaled);
                view.viewport.z = scaled.x;
                view.viewport.w = scaled.y;
            }
        }
    }
}

fn setup_scene_and_materials(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut terrain: ResMut<Assets<TerrainMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let pixels = crate::atlas::block_pixels();
    let mut image = Image::new(
        Extent3d {
            width: ATLAS_WIDTH as u32,
            height: ATLAS_HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    let atlas_handle = images.add(image);

    let leaf_pixels = build_leaf_atlas();
    let mut leaf_image = Image::new(
        Extent3d {
            width: LEAF_ATLAS_SIZE as u32,
            height: LEAF_ATLAS_SIZE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        leaf_pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    leaf_image.sampler = ImageSampler::nearest();
    let leaf_atlas_handle = images.add(leaf_image);

    let held = materials.add(StandardMaterial {
        base_color_texture: Some(atlas_handle.clone()),
        alpha_mode: AlphaMode::Mask(0.1),
        unlit: true,
        ..default()
    });
    let mut add_terrain = |base| {
        terrain.add(TerrainMaterial {
            base,
            extension: default(),
        })
    };
    let opaque = add_terrain(StandardMaterial {
        base_color_texture: Some(atlas_handle.clone()),
        perceptual_roughness: 0.95,
        reflectance: 0.05,
        ..default()
    });
    let transparent = add_terrain(StandardMaterial {
        base_color_texture: Some(atlas_handle.clone()),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.3,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let cutout = add_terrain(StandardMaterial {
        base_color_texture: Some(atlas_handle),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.95,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let leaves = add_terrain(StandardMaterial {
        base_color_texture: Some(leaf_atlas_handle),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.95,
        reflectance: 0.04,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let cloud_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.5),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    // MC-style drifting procedural cloud layer (y = 176, NotShadowCaster so clouds never block sun)
    let mut cloud_placeholder = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    cloud_placeholder.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0.0, 176.0, 0.0], [0.0, 176.0, 1.0], [1.0, 176.0, 0.0]],
    );
    cloud_placeholder.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, -1.0, 0.0]; 3]);
    cloud_placeholder.insert_indices(Indices::U32(vec![0, 1, 2]));
    commands.spawn((
        Mesh3d(meshes.add(cloud_placeholder)),
        MeshMaterial3d(cloud_mat.clone()),
        Transform::IDENTITY,
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
        NoFrustumCulling,
        RenderLayers::layer(DISTANT_LAYER),
        CloudLayerMesh,
    ));

    commands.insert_resource(VoxelMaterials {
        held,
        opaque,
        transparent,
        cutout,
        leaves,
        cloud_mat,
    });

    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 0,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 75.0_f32.to_radians(),
            near: 0.1,
            far: 2000.0,
            ..default()
        }),
        Transform::from_xyz(8.5, 115.0, 8.5),
        ShadowFilteringMethod::Hardware2x2,
        Fxaa {
            enabled: false,
            ..default()
        },
        DistanceFog::default(),
        bevy::core_pipeline::prepass::DepthPrepass,
        MainCamera::default(),
        RenderLayers::default().with(DISTANT_LAYER),
    ));

    commands.spawn((
        DirectionalLight {
            illuminance: 18_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(50.0, 100.0, 50.0).looking_at(Vec3::ZERO, Vec3::Y),
        SunLight,
    ));

    commands.insert_resource(AmbientLight {
        color: Color::WHITE,
        brightness: 450.0,
    });
}

fn sync_quality(
    settings: Res<GameSettings>,
    mut applied: Local<Option<GraphicsQuality>>,
    mut cameras: Query<&mut Msaa, With<Camera3d>>,
    mut main_camera: Query<&mut Fxaa, With<MainCamera>>,
    mut suns: Query<&mut CascadeShadowConfig, With<SunLight>>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
) {
    if *applied == Some(settings.quality) {
        return;
    }
    *applied = Some(settings.quality);
    let high = settings.quality == GraphicsQuality::High;
    for mut msaa in &mut cameras {
        *msaa = Msaa::Off;
    }
    // Keep the material pipeline stable while switching presets. Changing
    // shadow filter variants can hide terrain until shader compilation ends.
    for mut fxaa in &mut main_camera {
        fxaa.enabled = high;
    }
    let (size, num_cascades, maximum_distance) = match settings.quality {
        GraphicsQuality::Low => (512, 1, 32.0),
        GraphicsQuality::Medium => (1024, 1, 48.0),
        GraphicsQuality::High => (1536, 2, 96.0),
    };
    shadow_map.size = size;
    for mut config in &mut suns {
        *config = CascadeShadowConfigBuilder {
            num_cascades,
            first_cascade_far_bound: 16.0,
            maximum_distance,
            ..default()
        }
        .build();
    }
}

pub(crate) fn to_bevy_mesh(buf: MeshBuffer) -> Option<Mesh> {
    if buf.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    if !buf.light.is_empty() {
        debug_assert_eq!(buf.light.len(), buf.positions.len());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, buf.light);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, buf.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, buf.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, buf.uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, buf.colors);
    mesh.insert_indices(Indices::U32(buf.indices));
    Some(mesh)
}

type CameraState<'a> = (
    &'a mut Camera,
    &'a mut Transform,
    &'a mut Projection,
    &'a mut DistanceFog,
    &'a mut MainCamera,
    &'a mut RenderLayers,
);

pub(super) fn underground_blend(session: &GameSession, camera: Vec3) -> f32 {
    if session.player.mode != GameMode::Spectator {
        return 0.;
    }
    let p = camera.floor().as_ivec3();
    // A shaft dug open to the sky can lie below the generated terrain.
    // Missing chunks report full skylight too, e.g. just after a teleport.
    let world = &session.world;
    if world.get_light(p.x, p.y, p.z).0 == 15
        && world
            .chunks
            .contains_key(&world.chunk_key(p.x.div_euclid(CHUNK), p.z.div_euclid(CHUNK)))
    {
        return 0.;
    }
    let surface = world.terrain.height_at(p.x, p.z) as f32 + 1.;
    smooth_band((surface - camera.y) as f64, 0., 4.) as f32
}

pub(super) fn sync_camera_and_lighting(
    session: Res<GameSession>,
    settings: Res<GameSettings>,
    mut clear_color: ResMut<ClearColor>,
    mut ambient: ResMut<AmbientLight>,
    mut cam_q: Query<CameraState, Without<SunLight>>,
    mut sun_q: Query<(&mut Transform, &mut DirectionalLight), With<SunLight>>,
) {
    let Ok((mut main_cam, mut cam_tf, mut proj, mut fog, mut view, mut layers)) =
        cam_q.get_single_mut()
    else {
        return;
    };

    if session.scene == SceneMode::Space {
        if let Ok((_, mut light)) = sun_q.get_single_mut() {
            light.shadows_enabled = false;
        }
        main_cam.clear_color = ClearColorConfig::Default;
        if let Projection::Perspective(p) = &mut *proj {
            p.fov = settings.fov_deg.to_radians();
            p.far = 1200.0;
        }
        clear_color.0 = Color::srgb(0.008, 0.016, 0.036);
        ambient.brightness = 140.0;
        cam_tf.translation = Vec3::ZERO;
        cam_tf.rotation = Quat::from_euler(
            EulerRot::YXZ,
            session.space.yaw as f32,
            session.space.pitch as f32,
            session.space.roll as f32,
        );
        return;
    }

    let eye_y = session.player.y as f64 + SURFACE_EYE;
    let in_high_sky = eye_y >= ORBITAL_BLEND_START_Y;
    if let Projection::Perspective(p) = &mut *proj {
        p.fov = settings.fov_deg.to_radians();
        p.far = if in_high_sky { 2400.0 } else { 1200.0 };
    }

    // Surface camera with first/third person + occlusion check
    let eye = Vec3::new(session.player.x, eye_y as f32, session.player.z);
    let persp = session.perspective;
    let offset_v = if persp == Perspective::First {
        Vec3::ZERO
    } else {
        let raw_off = perspective_offset(
            session.player.yaw as f64,
            session.player.pitch as f64,
            persp,
            THIRD_PERSON_DISTANCE,
        );
        let dir =
            Vec3::new(raw_off.x as f32, raw_off.y as f32, raw_off.z as f32).normalize_or_zero();
        let dist = if session.player.mode == GameMode::Spectator {
            THIRD_PERSON_DISTANCE as f32
        } else {
            unobstructed_distance(
                THIRD_PERSON_DISTANCE,
                |d| {
                    let p = eye + dir * d as f32;
                    aabb_blocked(
                        &session.world,
                        p.x - 0.16,
                        p.y - 0.16,
                        p.z - 0.16,
                        p.x + 0.16,
                        p.y + 0.16,
                        p.z + 0.16,
                    )
                },
                0.1,
            ) as f32
        };
        dir * dist
    };
    let (cyaw, cpitch, croll) = perspective_rotation(
        session.player.yaw as f64,
        session.player.pitch as f64,
        session.player.roll as f64,
        persp,
    );
    let orbital = smooth_band(eye_y, 185., ORBITAL_BLEND_START_Y) as f32;
    cam_tf.translation = eye + offset_v * (1.0 - orbital);
    let ground = Quat::from_euler(EulerRot::YXZ, cyaw as f32, cpitch as f32, croll as f32);
    let pilot = Quat::from_euler(
        EulerRot::YXZ,
        session.player.yaw,
        session.player.pitch,
        session.player.roll,
    );
    cam_tf.rotation = ground.slerp(pilot, orbital);

    let underground = underground_blend(&session, cam_tf.translation);
    view.underground = underground;
    layers.set_if_neq(if underground >= 1. {
        RenderLayers::default()
    } else {
        RenderLayers::default().with(DISTANT_LAYER)
    });
    let sf = session.sun_factor * settings.brightness;
    let bg = if session.player.eye_in_water {
        Color::srgb(0.08 * sf, 0.24 * sf, 0.48 * sf)
    } else if session.player.eye_in_lava {
        Color::srgb(0.65, 0.18, 0.04)
    } else {
        crate::sky::sky_color(&session, &settings).mix(&Color::srgb(0.11, 0.14, 0.19), underground)
    };
    clear_color.0 = bg;
    main_cam.clear_color = ClearColorConfig::Custom(bg);
    let far = (settings.distant_distance * CHUNK) as f32;
    let near = (settings.render_distance * CHUNK) as f32;
    // Even at a chunk boundary, fog must cover the edge of the voxel data.
    // Blend density instead of distance so large surface radii fade smoothly.
    let cave_end = near - offset_v.xz().abs().max_element();
    let end = far.recip().lerp(cave_end.recip(), underground).recip();
    fog.color = bg;
    fog.directional_light_color = Color::NONE;
    fog.falloff = FogFalloff::Linear {
        start: near.min(far * 0.65).lerp(cave_end * 0.55, underground),
        end,
    };

    ambient.brightness = (95.0 + 540.0 * sf).clamp(75.0, 900.0);

    if let Ok((mut sun_tf, mut light)) = sun_q.get_single_mut() {
        let sd = Vec3::new(
            session.sun_dir.x as f32,
            session.sun_dir.y as f32,
            session.sun_dir.z as f32,
        )
        .normalize_or_zero();
        let target = Vec3::new(session.player.x, session.player.y, session.player.z);
        sun_tf.translation = target + sd * 120.0;
        sun_tf.look_at(target, Vec3::Y);
        light.shadows_enabled =
            settings.sun_shadows && sd.y > 0.05 && eye_y < HANDOFF_ALTITUDE - 40.0;
        light.illuminance = if sd.y > 0.0 {
            22_000.0 * session.sun_factor * settings.brightness
        } else {
            0.0
        };
    }
}

pub(super) fn spawn_terrain(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &VoxelMaterials,
    data: ChunkMeshData,
    distant: bool,
) -> Vec<Entity> {
    let mut spawned = Vec::new();
    for (buffer, material) in [
        (data.opaque, &mats.opaque),
        (data.transparent, &mats.transparent),
        (data.cutout, &mats.cutout),
        (data.leaves, &mats.leaves),
    ] {
        if let Some(mesh) = to_bevy_mesh(buffer) {
            let mut e = commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                Transform::IDENTITY,
                ChunkMeshTag,
            ));
            if distant {
                e.insert((
                    NotShadowCaster,
                    NotShadowReceiver,
                    RenderLayers::layer(DISTANT_LAYER),
                ));
            }
            spawned.push(e.id());
        }
    }
    spawned
}

pub(super) fn stream_and_mesh_chunks(
    mut commands: Commands,
    mut session: ResMut<GameSession>,
    settings: Res<GameSettings>,
    mats: Res<VoxelMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut tasks: Local<HashMap<ChunkKey, Task<Vec<u8>>>>,
    mut distant: ResMut<DistantTerrain>,
) {
    if session.scene == SceneMode::Space
        && !session.needs_full_chunk_clear
        && session.chunk_entities.is_empty()
        && tasks.is_empty()
    {
        return;
    }
    if session.needs_full_chunk_clear || session.scene == SceneMode::Space {
        tasks.clear();
        distant.clear(&mut commands);
        for c in session.world.chunks.values_mut() {
            c.mesh_image = None;
        }
        for (_, ents) in session.chunk_entities.drain() {
            for e in ents {
                commands.entity(e).despawn_recursive();
            }
        }
        session.needs_full_chunk_clear = false;
        if session.scene == SceneMode::Space {
            return;
        }
    }

    if session.world.smooth_lighting != settings.smooth_lighting {
        session.world.smooth_lighting = settings.smooth_lighting;
        for c in session.world.chunks.values_mut() {
            c.mesh_dirty = true;
        }
    }

    let pcx = (session.player.x.floor() as i32).div_euclid(CHUNK);
    let pcz = (session.player.z.floor() as i32).div_euclid(CHUNK);
    let r = settings.render_distance.clamp(2, 12);

    let center = (pcx, pcz);
    let within_radius = |(x, z): ChunkKey| (x - pcx).abs().max((z - pcz).abs()) <= r;
    tasks.retain(|&key, _| within_radius(session.world.chunk_image(key, center)));
    for key in session.world.evict_far_chunks(pcx, pcz, r) {
        if let Some(ents) = session.chunk_entities.remove(&key) {
            let image = session.world.chunk_image(key, center);
            distant.retire(image, ents);
        }
    }

    // Keep collision data under the player even immediately after a teleport.
    session.world.ensure_chunk(pcx, pcz);
    let start = Instant::now();
    let mut missing = Vec::new();
    for dz in -r..=r {
        for dx in -r..=r {
            let key = session.world.chunk_key(pcx + dx, pcz + dz);
            if !session.world.chunks.contains_key(&key) {
                missing.push((dx * dx + dz * dz, key));
            }
        }
    }
    missing.sort_unstable();
    let mut loaded = 0;
    for (_, key) in missing {
        if let Some(task) = tasks.get_mut(&key) {
            if let Some(data) = block_on(poll_once(task)) {
                tasks.remove(&key);
                session.world.insert_generated_chunk(key, data);
                loaded += 1;
                if loaded >= 3 || start.elapsed() >= Duration::from_millis(2) {
                    break;
                }
            }
        } else if tasks.len() < 8 {
            let terrain = session.world.terrain.clone();
            tasks.insert(
                key,
                AsyncComputeTaskPool::get()
                    .spawn(async move { terrain.generate_chunk(key.0, key.1) }),
            );
        }
    }
    tasks.retain(|key, _| !session.world.chunks.contains_key(key));
    session.world.relight_dirty();

    // Always advance the nearest mesh, but limit main-thread work on heavy frames.
    let mut dirty: Vec<_> = session
        .world
        .chunks
        .iter()
        .filter_map(|(&k, c)| {
            let image = session.world.chunk_image(k, (pcx, pcz));
            let distance = (image.0 - pcx).pow(2) + (image.1 - pcz).pow(2);
            (c.mesh_dirty || c.mesh_image != Some(image)).then_some((distance, k, image))
        })
        .collect();
    dirty.sort_by_key(|&(d, k, _)| (d, k));
    let sun_factor = session.sun_factor;
    for (i, (_, key, image)) in dirty.into_iter().take(4).enumerate() {
        if i > 0 && start.elapsed() >= Duration::from_millis(5) {
            break;
        }
        if let Some(old_ents) = session.chunk_entities.remove(&key) {
            for e in old_ents {
                commands.entity(e).despawn_recursive();
            }
        }
        if let Some(data) = session.world.build_chunk_mesh(image.0, image.1, sun_factor) {
            let spawned = spawn_terrain(&mut commands, &mut meshes, &mats, data, false);
            session.chunk_entities.insert(key, spawned);
        }
        if let Some(c) = session.world.chunks.get_mut(&key) {
            c.mesh_dirty = false;
            c.mesh_image = Some(image);
            c.mesh_revision = c.mesh_revision.wrapping_add(1);
        }
    }
    distant.sync(&session, &settings, &mut commands, &mut meshes, &mats);
}

/// Procedural voxel-style cloud pattern anchored to world / spherical surface coordinates.
fn cloud_at(cx: i32, cz: i32, seed: i32, surface_size: Option<i32>) -> bool {
    const CS: i32 = 8;
    let cseed = seed ^ 0xc10d;
    if let Some(size) = surface_size {
        let grid = (size / CS).max(16);
        let p = surface_block(cx, cz, grid);
        let grid_f = grid as f64;
        let lon = (p.x as f64 + 0.5) * (std::f64::consts::TAU / grid_f);
        let lat = (p.z as f64 + 0.5) * (std::f64::consts::PI / grid_f);
        let radius = 0.14 * grid_f / std::f64::consts::PI;
        let ring = radius * lat.cos();
        fbm_3d(
            ring * lon.sin(),
            ring * lon.cos(),
            radius * lat.sin(),
            cseed,
            2,
        ) > 0.56
    } else {
        fbm_2d(cx as f64 * 0.16, cz as f64 * 0.16, cseed, 2) > 0.56
    }
}

/// Updates the drifting voxel-style cloud layer at `y = 176`.
fn sync_clouds(
    time: Res<Time>,
    session: Res<GameSession>,
    settings: Res<GameSettings>,
    mats: Res<VoxelMaterials>,
    (mut std_mats, mut meshes): (ResMut<Assets<StandardMaterial>>, ResMut<Assets<Mesh>>),
    mut cache: ResMut<CloudCache>,
    mut cloud_q: Query<(&mut Mesh3d, &mut Transform, &mut Visibility), With<CloudLayerMesh>>,
) {
    let Ok((mut cloud_mesh, mut cloud_tf, mut cloud_vis)) = cloud_q.get_single_mut() else {
        return;
    };

    const CS: f64 = 8.0;
    const R: i32 = 36;
    const CLOUD_Y: f32 = 176.0;
    const DRIFT_SPEED: f64 = 0.6;

    let atmo = &session.current_body.config.atmosphere;
    let eye_y = session.player.y as f64 + SURFACE_EYE;
    let enabled = session.scene == SceneMode::Surface
        && atmo.has_clouds
        && atmo.cloud_cover >= 0.03
        && eye_y < ORBITAL_BLEND_START_Y + 60.0;

    if !enabled {
        *cloud_vis = Visibility::Hidden;
        return;
    }

    let seed = session.current_body.seed;
    let surface_size = session.world.terrain.surface_size;
    let planet_changed = !cache.valid
        || cache.body_id != session.current_body.id
        || cache.seed != seed
        || cache.surface_size != surface_size;
    if planet_changed {
        cache.body_id = session.current_body.id.clone();
        cache.seed = seed;
        cache.surface_size = surface_size;
        cache.drift = 0.0;
    } else {
        cache.drift += time.delta_secs() as f64 * DRIFT_SPEED;
    }

    let bx = ((session.player.x as f64 + cache.drift) / CS).floor() as i32;
    let bz = (session.player.z as f64 / CS).floor() as i32;

    if planet_changed || bx != cache.bx || bz != cache.bz {
        cache.bx = bx;
        cache.bz = bz;
        cache.valid = true;

        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut normals: Vec<[f32; 3]> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let cs_f = CS as f32;

        for cz in (bz - R)..=(bz + R) {
            for cx in (bx - R)..=(bx + R) {
                if !cloud_at(cx, cz, seed, surface_size) {
                    continue;
                }
                let x0 = cx as f32 * cs_f;
                let z0 = cz as f32 * cs_f;
                let base = positions.len() as u32;
                positions.extend_from_slice(&[
                    [x0, CLOUD_Y, z0],
                    [x0 + cs_f, CLOUD_Y, z0],
                    [x0, CLOUD_Y, z0 + cs_f],
                    [x0 + cs_f, CLOUD_Y, z0 + cs_f],
                ]);
                normals.extend_from_slice(&[[0.0, -1.0, 0.0]; 4]);
                indices.extend_from_slice(&[
                    base,
                    base + 2,
                    base + 1,
                    base + 1,
                    base + 2,
                    base + 3,
                ]);
            }
        }

        if positions.is_empty() {
            *cloud_vis = Visibility::Hidden;
            return;
        }

        let mut m = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        m.insert_indices(Indices::U32(indices));
        cloud_mesh.0 = meshes.add(m);
    }

    // Smoothly drift the cloud mesh along -X every frame without rebuilding geometry
    cloud_tf.translation = Vec3::new(-cache.drift as f32, 0.0, 0.0);

    // Day/night tint + atmosphere density + high-altitude orbital fade
    let cloud_strength = if atmo.tier == AtmosphereTier::Thick {
        1.0
    } else {
        (0.25 + 0.75 * atmo.strength()).min(1.0)
    };
    let cloud_density = if atmo.tier == AtmosphereTier::Thick {
        1.0
    } else {
        (0.35 + (atmo.cloud_cover / 0.5) * 0.65).min(1.0)
    };
    let high_fade = 1.0
        - smooth_band(
            eye_y,
            ORBITAL_BLEND_START_Y - 10.0,
            ORBITAL_BLEND_START_Y + 55.0,
        );
    let alpha = (0.5 * cloud_strength * cloud_density * high_fade).clamp(0.0, 0.8) as f32;
    if alpha < 0.01 {
        *cloud_vis = Visibility::Hidden;
        return;
    }

    *cloud_vis = Visibility::Visible;
    let light = (session.sun_factor * settings.brightness).clamp(0.0, 1.25);
    let v = (0.15 + 0.85 * light).min(1.0);
    if let Some(m) = std_mats.get_mut(&mats.cloud_mat) {
        m.base_color = Color::srgba(v, v, (v * 1.04).min(1.0), alpha);
    }
}

/// Draws target block selection wireframe outline cleanly via Gizmos.
fn draw_dynamic_world_gizmos(session: Res<GameSession>, mut gizmos: Gizmos) {
    if session.scene != SceneMode::Surface {
        return;
    }

    // Target block highlight wireframe
    if let Some(hit) = session.ray_hit {
        let center = Vec3::new(
            hit.bx as f32 + 0.5,
            hit.by as f32 + 0.5,
            hit.bz as f32 + 0.5,
        );
        gizmos.cuboid(
            Transform::from_translation(center).with_scale(Vec3::splat(1.008)),
            Color::srgba(0.05, 0.05, 0.05, 0.9),
        );
    }
}
