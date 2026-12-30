//! Real 3D orbital & interstellar space renderer:
//! - Dedicated `SpaceCamera` on `SPACE_RENDER_LAYER` (`order = -1`), active both in `SceneMode::Space`
//!   and during high-altitude atmospheric descent/ascent (`y > 185..340`) for seamless dual-layer compositing
//! - Z-pole UV spheres aligned 1:1 with `body_orientation` and `surface_frame`
//! - Custom WGSL `PlanetSurfaceMaterial` (sampled terrain map + 3D procedural micro-detail +
//!   cloud shadows + Fresnel rim + real-time moon/planet eclipse shadow cones)
//! - Custom WGSL `AtmosphereMaterial` (6-sample ray-sphere exponential Rayleigh optical depth,
//!   volumetric clouds, and seamless outside/inside-atmosphere rendering)
//! - Emissive spectral star + corona glow, Milky Way starfield, sector stars, and inclined orbit rings.

use crate::clouds::{CloudField, CloudImages, OrbitViewSync, OrbitalClouds};
use crate::space_shaders::{
    build_z_pole_sphere, AtmosphereMaterial, AtmosphereUniforms, PlanetSurfaceMaterial,
    PlanetUniforms,
};
use crate::state::{GameSession, GameSettings, SceneMode};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::RenderLayers;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use std::collections::HashMap;
use std::ops::{Add, Sub};
use voxorb_core::eclipse::{eclipse_coverage, Occluder, Vec3d};
use voxorb_core::galaxy::{CelestialBody, StarSystem};
use voxorb_core::noise::hash2;
use voxorb_core::orbits::{body_orientation, moon_orbit_basis, planet_orbit_basis};
use voxorb_core::planet_frame::{
    orbit_radius_at_height, smooth_band, space_planet_radius, surface_coordinates, surface_scale,
    HANDOFF_ALTITUDE, SURFACE_EYE,
};
use voxorb_core::planets::{PlanetTerrain, PlanetType};
use voxorb_core::space_navigation::{
    space_planet_orbit, space_planet_position, space_system_position, space_system_radius,
    SPACE_UNITS_PER_LY,
};
use voxorb_core::space_terrain::{
    build_orbital_maps, column_rgb, polar_block, ORBITAL_MAP_HEIGHT, ORBITAL_MAP_WIDTH,
};

pub const SPACE_RENDER_LAYER: usize = 1;
/// Surface altitude above which the orbital space scene renders behind the surface camera
/// (safely above the tallest mountain peaks so ground/mountain lighting is never disturbed).
pub const ORBITAL_BLEND_START_Y: f64 = 205.0;

#[derive(Component)]
pub struct SpaceCamera;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct SpaceGizmoGroup {}

pub struct SpaceRenderPlugin;

impl Plugin for SpaceRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<SpaceGizmoGroup>()
            .add_systems(Startup, setup_space_assets)
            .add_systems(
                Update,
                (
                    sync_space_scene_meshes.in_set(OrbitViewSync),
                    draw_space_orbit_rings,
                )
                    .in_set(crate::SceneSync),
            );
    }
}

#[derive(Resource)]
struct SpaceRenderAssets {
    cloud_noise: Handle<Image>,
    cloud_view: Handle<Image>,
    planet_sphere: Handle<Mesh>,
    atmo_sphere: Handle<Mesh>,
    star_sphere: Handle<Mesh>,
    dot_sphere: Handle<Mesh>,
    corona_quad: Handle<Mesh>,
    glow_texture: Handle<Image>,
}

struct PlanetMeshEntry {
    body_id: String,
    mesh_entity: Entity,
    planet_mat: Handle<PlanetSurfaceMaterial>,
    map_job: Option<Task<(Image, Image, crate::weather::cyclones::Basins)>>,
    cyclone_basins: crate::weather::cyclones::Basins,
    detail: DetailPatch,
    atmo_entity: Option<Entity>,
    atmo_mat: Option<Handle<AtmosphereMaterial>>,
    atmo_shell_ratio: f64,
    atmo_scale_height: f64,
}

struct LocalSystemRig {
    system_id: String,
    star_entity: Entity,
    corona_entity: Entity,
    bodies: Vec<PlanetMeshEntry>,
}

#[derive(Resource, Default)]
struct SpaceSceneStore {
    backdrop_root: Option<Entity>,
    backdrop_seed: i32,
    local: Option<LocalSystemRig>,
    sector_stars: HashMap<String, Entity>,
}

fn build_glow_image() -> Image {
    let size = 64usize;
    let mut px = vec![255u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let nx = 2.0 * x as f32 / (size - 1) as f32 - 1.0;
            let ny = 2.0 * y as f32 / (size - 1) as f32 - 1.0;
            let r = nx.hypot(ny);
            let a = (1.0 - r).max(0.0).powi(4);
            px[(y * size + x) * 4 + 3] = (a * 255.0).round() as u8;
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::linear();
    img
}

fn setup_space_assets(
    mut commands: Commands,
    cloud_images: Res<CloudImages>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut gizmo_cfg: ResMut<GizmoConfigStore>,
) {
    let (cfg, _) = gizmo_cfg.config_mut::<SpaceGizmoGroup>();
    cfg.render_layers = RenderLayers::layer(SPACE_RENDER_LAYER);

    // Z-pole UV spheres match body_orientation (+Z spin axis) and equirectangular terrain maps 1:1
    let planet_sphere = meshes.add(build_z_pole_sphere(160, 96));
    let atmo_sphere = meshes.add(build_z_pole_sphere(96, 64));
    let star_sphere = meshes.add(Sphere::new(1.0).mesh().uv(36, 24));
    let dot_sphere = meshes.add(Sphere::new(1.0).mesh().ico(1).unwrap());
    let corona_quad = meshes.add(Rectangle::new(1.0, 1.0));
    let glow_texture = images.add(build_glow_image());

    // Dedicated SpaceCamera rendered before MainCamera (order = -1) on SPACE_RENDER_LAYER
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: -1,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.008, 0.016, 0.036)),
            is_active: false,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 75.0_f32.to_radians(),
            near: 0.35,
            far: 180_000.0,
            ..default()
        }),
        Transform::IDENTITY,
        RenderLayers::layer(SPACE_RENDER_LAYER),
        SpaceCamera,
    ));

    commands.insert_resource(SpaceRenderAssets {
        cloud_noise: cloud_images.noise.clone(),
        cloud_view: cloud_images.view.clone(),
        planet_sphere,
        atmo_sphere,
        star_sphere,
        dot_sphere,
        corona_quad,
        glow_texture,
    });
    commands.insert_resource(SpaceSceneStore::default());
}

/// Maps double-precision space coordinates to camera-relative float `Vec3` with smooth far compression
/// so nearby planets render at true 1:1 scale while distant stars never clip the far plane.
pub fn map_space_rel(cam: Vec3d, world_pos: Vec3d, radius: f64) -> (Vec3, f32, f64) {
    let rel = world_pos.sub(cam);
    let dist = rel.length().max(1.0);
    let max_vis = 48_000.0;
    let (vis_dist, scale) = if dist > max_vis {
        let compressed = max_vis + (dist - max_vis).ln_1p() * 1_800.0;
        (compressed, compressed / dist)
    } else {
        (dist, 1.0)
    };
    let inv = 1.0 / dist;
    let pos = Vec3::new(
        (rel.x * inv * vis_dist) as f32,
        (rel.y * inv * vis_dist) as f32,
        (rel.z * inv * vis_dist) as f32,
    );
    let r = (radius * scale) as f32;
    (pos, r, scale)
}

fn srgb_u8_to_linear_vec3(c: [u8; 3]) -> Vec3 {
    let lin = LinearRgba::from(Color::srgb_u8(c[0], c[1], c[2]));
    Vec3::new(lin.red, lin.green, lin.blue)
}

fn despawn_local_system(commands: &mut Commands, store: &mut SpaceSceneStore) {
    if let Some(rig) = store.local.take() {
        commands.entity(rig.star_entity).despawn_recursive();
        commands.entity(rig.corona_entity).despawn_recursive();
        for b in rig.bodies {
            commands.entity(b.mesh_entity).despawn_recursive();
            if let Some(a) = b.atmo_entity {
                commands.entity(a).despawn_recursive();
            }
        }
    }
}

fn spawn_backdrop_starfield(
    commands: &mut Commands,
    assets: &SpaceRenderAssets,
    materials: &mut Assets<StandardMaterial>,
    seed: i32,
) -> Entity {
    let layer = RenderLayers::layer(SPACE_RENDER_LAYER);
    let root = commands
        .spawn((Transform::IDENTITY, Visibility::default(), layer.clone()))
        .id();

    let count = 520;
    let radius = 85_000.0_f32;
    let palette = [
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.74, 0.84, 1.0),
            unlit: true,
            ..default()
        }),
        materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.96, 0.88),
            unlit: true,
            ..default()
        }),
        materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.84, 0.68),
            unlit: true,
            ..default()
        }),
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.68, 0.88),
            unlit: true,
            ..default()
        }),
    ];

    for i in 0..count {
        let a = (hash2(i, 0, seed) * std::f64::consts::TAU) as f32;
        let uniform_y = (2.0 * hash2(i, 1, seed) - 1.0) as f32;
        let y = if i > count / 2 {
            (uniform_y.powi(3) * 0.28 + a.sin() * 0.24).clamp(-0.99, 0.99)
        } else {
            uniform_y
        };
        let horiz = (1.0 - y * y).max(0.0).sqrt();
        let pos = Vec3::new(
            radius * horiz * a.cos(),
            radius * y,
            radius * horiz * a.sin(),
        );
        let size = 90.0 + (hash2(i, 2, seed) as f32).powi(2) * 195.0;
        let mat = palette[(i as usize) % palette.len()].clone();
        let e = commands
            .spawn((
                Mesh3d(assets.dot_sphere.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(pos).with_scale(Vec3::splat(size)),
                layer.clone(),
            ))
            .id();
        commands.entity(root).add_child(e);
    }

    root
}

// At a few hundred blocks altitude a single global map pixel can fill
// the whole viewport. Sample a finer, world-aligned footprint asynchronously.
const PATCH_PIXELS: i32 = 192;
const PATCH_STEP: i32 = 12;
const PATCH_SIZE: i32 = PATCH_PIXELS * PATCH_STEP;
const FULL_DETAIL_Y: f64 = 650.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PatchChart {
    Longitude,
    Polar { positive: bool },
}

impl PatchChart {
    fn project(eye: Vec3d, size: f64) -> (Self, IVec2) {
        let (chart, x, z) = if eye.z.abs() > 0.89 {
            let radius = size / std::f64::consts::PI;
            (
                Self::Polar {
                    positive: eye.z > 0.,
                },
                eye.x * radius,
                eye.y * radius,
            )
        } else {
            let (x, z) = surface_coordinates(eye, size, None);
            (Self::Longitude, x, z)
        };
        (chart, IVec2::new(x.floor() as i32, z.floor() as i32))
    }

    fn block(self, p: IVec2, size: i32) -> (i32, i32) {
        match self {
            Self::Longitude => (p.x, p.y),
            Self::Polar { positive } => {
                let scale = std::f64::consts::PI / size as f64;
                polar_block(p.x as f64 * scale, p.y as f64 * scale, positive, size)
            }
        }
    }

    fn uniform(self, anchor: IVec2, size: f64, strength: f32) -> Vec4 {
        // Match the chart and scale in planet_surface.wgsl.
        let (scale, offset, sign) = match self {
            Self::Longitude => (size, 0.5, 1.),
            Self::Polar { .. } => (size / std::f64::consts::PI, 0., -1.),
        };
        Vec4::new(
            (anchor.x as f64 / scale + offset) as f32,
            (anchor.y as f64 / scale + offset) as f32,
            (sign * scale / PATCH_SIZE as f64) as f32,
            strength,
        )
    }

    // Match the unit-width voxel grid in terrain.wgsl. The signed eastward
    // scale belongs to the continuous flight chart, including past a pole.
    fn grid_alignment(self, eye: Vec3d, size: f64, reference: (f64, f64), altitude: f64) -> Vec4 {
        use std::f64::consts::{PI, TAU};
        let (x, z) = surface_coordinates(eye, size, Some(reference));
        let scale = 2. * (z * PI / size).cos();
        if scale >= 1. {
            return Vec4::ZERO;
        }
        let (a, b) = match self {
            Self::Polar { .. } => {
                let (sin, cos) = (x * TAU / size).sin_cos();
                (cos, -sin)
            }
            Self::Longitude => (eye.x.atan2(eye.y) / TAU + 0.5, 0.),
        };
        Vec4::new(
            a as f32,
            b as f32,
            (scale - 1.) as f32,
            (1. - smooth_band(altitude, HANDOFF_ALTITUDE + SURFACE_EYE, FULL_DETAIL_Y)) as f32,
        )
    }
}

#[derive(Default)]
struct DetailPatch {
    anchor: Option<(PatchChart, IVec2)>,
    pending: Option<Task<(PatchChart, IVec2, Image)>>,
}

impl DetailPatch {
    fn update(
        &mut self,
        body: &CelestialBody,
        eye: Vec3d,
        altitude: f64,
        reference: Option<(f64, f64)>,
        material: &mut PlanetSurfaceMaterial,
        images: &mut Assets<Image>,
    ) {
        let uniform = &mut material.uniforms.detail;
        uniform.w = 0.;
        material.uniforms.detail_grid = Vec4::ZERO;
        if altitude > 2500. {
            return;
        }
        let size = body.size_blocks as f64;
        let (chart, point) = PatchChart::project(eye, size);
        if let Some((ready_chart, anchor, map)) = self
            .pending
            .as_mut()
            .and_then(|task| block_on(poll_once(task)))
        {
            material.detail_map = images.add(map);
            self.anchor = Some((ready_chart, anchor));
            self.pending = None;
        }
        if let Some((_, anchor)) = self.anchor.filter(|(current, _)| *current == chart) {
            *uniform = chart.uniform(
                anchor,
                size,
                (1. - smooth_band(altitude, FULL_DETAIL_Y, 2500.)) as f32,
            );
            if let Some(reference) = reference.filter(|_| altitude < FULL_DETAIL_Y) {
                material.uniforms.detail_grid =
                    chart.grid_alignment(eye, size, reference, altitude);
            }
            if (anchor - point).abs().max_element() < PATCH_SIZE / 8 {
                return;
            }
        }
        if self.pending.is_some() {
            return;
        }
        let anchor = point.div_euclid(IVec2::splat(PATCH_STEP)) * PATCH_STEP;
        let (seed, config, size_blocks) = (body.seed, body.config, body.size_blocks);
        self.pending = Some(AsyncComputeTaskPool::get().spawn(async move {
            let terrain = PlanetTerrain::new(seed, config, Some(size_blocks));
            let mut pixels = Vec::with_capacity((PATCH_PIXELS * PATCH_PIXELS * 4) as usize);
            for row in 0..PATCH_PIXELS {
                for col in 0..PATCH_PIXELS {
                    let p =
                        anchor + IVec2::new(col, row) * PATCH_STEP + (PATCH_STEP - PATCH_SIZE) / 2;
                    let (x, z) = chart.block(p, size_blocks);
                    let column = terrain.column_at(x, z);
                    let rgb = column_rgb(&terrain, &column);
                    pixels.extend(rgb.map(|c| c.round() as u8));
                    // Alpha is linear even on an sRGB texture. Carry the
                    // visible height for close-up relief without a second map.
                    pixels.push(column.height.max(column.fluid_level(config.sea_level)) as u8);
                }
            }
            let size = PATCH_PIXELS as u32;
            (
                chart,
                anchor,
                Image::new(
                    Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    pixels,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::RENDER_WORLD,
                ),
            )
        }));
    }
}

fn surface_images(body: &CelestialBody, width: usize, height: usize) -> (Image, Image) {
    let maps = build_orbital_maps(body, width, height);
    (
        surface_image(maps.surface, width, height),
        surface_image(maps.poles, maps.side * 2, maps.side),
    )
}

fn surface_image(pixels: Vec<u8>, width: usize, height: usize) -> Image {
    let mut tex = Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    let mut sampler = ImageSamplerDescriptor::linear();
    sampler.address_mode_u = ImageAddressMode::Repeat;
    tex.sampler = ImageSampler::Descriptor(sampler);
    tex
}

fn spawn_local_system_rig(
    commands: &mut Commands,
    assets: &SpaceRenderAssets,
    images: &mut Assets<Image>,
    std_mats: &mut Assets<StandardMaterial>,
    planet_mats: &mut Assets<PlanetSurfaceMaterial>,
    atmo_mats: &mut Assets<AtmosphereMaterial>,
    sys: &StarSystem,
) -> LocalSystemRig {
    let layer = RenderLayers::layer(SPACE_RENDER_LAYER);
    let sc = sys.star.color;
    let star_col = Color::srgb_u8(sc[0], sc[1], sc[2]);
    let star_lin = srgb_u8_to_linear_vec3(sc);

    let star_mat = std_mats.add(StandardMaterial {
        base_color: star_col,
        emissive: LinearRgba::from(star_col) * 4.5,
        unlit: true,
        ..default()
    });
    let star_entity = commands
        .spawn((
            Mesh3d(assets.star_sphere.clone()),
            MeshMaterial3d(star_mat),
            Transform::IDENTITY,
            layer.clone(),
        ))
        .id();

    let corona_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgba(
            sc[0] as f32 / 255.0,
            sc[1] as f32 / 255.0,
            sc[2] as f32 / 255.0,
            0.85,
        ),
        base_color_texture: Some(assets.glow_texture.clone()),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let corona_entity = commands
        .spawn((
            Mesh3d(assets.corona_quad.clone()),
            MeshMaterial3d(corona_mat),
            Transform::IDENTITY,
            layer.clone(),
        ))
        .id();

    let mut bodies = Vec::new();
    for body in sys.bodies() {
        // A tiny map is immediately available. Never block the ascent frame
        // sampling hundreds of thousands of columns for the whole system.
        let (base, poles) = surface_images(body, 16, 8);
        let tex_handle = images.add(base);
        let target = body.clone();
        // Sample the new coastlines more densely from orbit. Bound the texture
        // and worker cost independently of the maximum surface circumference.
        let scale = if target.config.planet_type == PlanetType::Life
            && target.config.generation.has_continents()
        {
            if target.size_blocks > 512_000 {
                3
            } else {
                2
            }
        } else {
            1
        };
        let map_job = AsyncComputeTaskPool::get().spawn(async move {
            let (map, poles) = surface_images(
                &target,
                scale * ORBITAL_MAP_WIDTH,
                scale * ORBITAL_MAP_HEIGHT,
            );
            let basins = if matches!(
                target.config.planet_type,
                PlanetType::Ocean | PlanetType::Life
            ) {
                let terrain =
                    PlanetTerrain::new(target.seed, target.config, Some(target.size_blocks));
                crate::weather::cyclones::Basins::survey(&terrain)
            } else {
                default()
            };
            (map, poles, basins)
        });

        let atmo = &body.config.atmosphere;
        let has_atmo = atmo.has_atmosphere;
        let air_lin = srgb_u8_to_linear_vec3(atmo.air_color);
        let cloud_cover = if has_atmo {
            atmo.cloud_cover as f32
        } else {
            0.0
        };
        let strength = atmo.strength() as f32;
        let air_strength = if has_atmo {
            (0.28 + 0.72 * cloud_cover) * (0.35 + 0.65 * strength)
        } else {
            0.0
        };
        let is_scorched = if body.config.planet_type == PlanetType::Scorched {
            1.0
        } else {
            0.0
        };
        // Give rocky/cratered moons & mineral worlds extra crisp surface contrast so rotation is unmistakable
        let is_mineral = body.config.planet_type == PlanetType::Mineral;
        let contrast_boost = if body.is_moon || is_mineral {
            0.85
        } else {
            0.15
        };
        let eclipse_tint = if body.is_moon {
            srgb_u8_to_linear_vec3([196, 75, 44])
        } else {
            srgb_u8_to_linear_vec3([22, 11, 18])
        };
        let map_seed = ((body.seed as u32) as f64 / 4_294_967_296.0) as f32;
        let solid_r = space_planet_radius(body);

        let pmat_handle = planet_mats.add(PlanetSurfaceMaterial {
            uniforms: PlanetUniforms {
                air_color_strength: air_lin.extend(air_strength),
                sunlight_radius: Vec3::X.extend(body.size_blocks as f32 / std::f32::consts::PI),
                eye_dir_seed: Vec3::Z.extend(map_seed),
                sun_color_radius: star_lin.extend(solid_r as f32),
                eclipse_tint_sun_ang: eclipse_tint.extend(0.01),
                flags: Vec4::new(0.0, is_scorched, f32::from(is_mineral), contrast_boost),
                detail: Vec4::ZERO,
                detail_grid: Vec4::ZERO,
                occluders: [Vec4::ZERO; 5],
                clouds: default(),
            },
            noise: assets.cloud_noise.clone(),
            detail_map: tex_handle.clone(),
            polar_map: images.add(poles),
            surface_map: tex_handle,
        });

        let mesh_entity = commands
            .spawn((
                Mesh3d(assets.planet_sphere.clone()),
                MeshMaterial3d(pmat_handle.clone()),
                Transform::IDENTITY,
                layer.clone(),
            ))
            .id();

        let (atmo_entity, atmo_mat, atmo_shell_ratio, atmo_scale_height) =
            if has_atmo && atmo.density > 0.01 {
                let atmo_top = atmo.outer_altitude(HANDOFF_ALTITUDE + SURFACE_EYE);
                let outer_r = orbit_radius_at_height(body, atmo_top);
                let min_visual_shell = solid_r * 0.032 * atmo.thickness.max(0.65);
                let shell_outer = outer_r.max(solid_r + min_visual_shell);
                let shell_scale = (shell_outer - solid_r) / (outer_r - solid_r).max(1e-5);
                let scale_h = (surface_scale(body) * atmo.scale_height.max(1.0) * shell_scale)
                    .max(solid_r * 0.008);

                let amat_handle = atmo_mats.add(AtmosphereMaterial {
                    uniforms: AtmosphereUniforms {
                        air_color_density: air_lin.extend(atmo.density as f32),
                        sunlight_visibility: Vec3::X.extend(1.0),
                        radii_scale_inside: Vec4::new(
                            solid_r as f32,
                            shell_outer as f32,
                            scale_h as f32,
                            0.0,
                        ),
                        planet_center_scale: Vec4::new(0.0, 0.0, 0.0, 1.0),
                        clouds: default(),
                    },
                    noise: assets.cloud_noise.clone(),
                    cloud_view: assets.cloud_view.clone(),
                    inside: false,
                });

                let ae = commands
                    .spawn((
                        Mesh3d(assets.atmo_sphere.clone()),
                        MeshMaterial3d(amat_handle.clone()),
                        Transform::IDENTITY,
                        layer.clone(),
                    ))
                    .id();
                (Some(ae), Some(amat_handle), shell_outer / solid_r, scale_h)
            } else {
                (None, None, 1.0, 1.0)
            };

        bodies.push(PlanetMeshEntry {
            body_id: body.id.clone(),
            mesh_entity,
            planet_mat: pmat_handle,
            map_job: Some(map_job),
            cyclone_basins: default(),
            detail: default(),
            atmo_entity,
            atmo_mat,
            atmo_shell_ratio,
            atmo_scale_height,
        });
    }

    LocalSystemRig {
        system_id: sys.id.clone(),
        star_entity,
        corona_entity,
        bodies,
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct SpaceMaterials<'w> {
    orbital: ResMut<'w, OrbitalClouds>,
    images: ResMut<'w, Assets<Image>>,
    std_mats: ResMut<'w, Assets<StandardMaterial>>,
    planet_mats: ResMut<'w, Assets<PlanetSurfaceMaterial>>,
    atmo_mats: ResMut<'w, Assets<AtmosphereMaterial>>,
    assets: Res<'w, SpaceRenderAssets>,
}

fn sync_space_scene_meshes(
    mut commands: Commands,
    mut session: ResMut<GameSession>,
    settings: Res<GameSettings>,
    scene_assets: SpaceMaterials,
    mut store: ResMut<SpaceSceneStore>,
    mut space_cam_q: Query<(&mut Camera, &mut Transform, &mut Projection), With<SpaceCamera>>,
    mut tf_q: Query<&mut Transform, Without<SpaceCamera>>,
) {
    let SpaceMaterials {
        mut orbital,
        assets,
        mut images,
        mut std_mats,
        mut planet_mats,
        mut atmo_mats,
    } = scene_assets;
    orbital.view = None;
    let surface_eye_y = session.player.eye_y();
    let active_in_surface =
        session.scene == SceneMode::Surface && surface_eye_y >= ORBITAL_BLEND_START_Y - 20.;
    let space_active = session.scene == SceneMode::Space || active_in_surface;
    if active_in_surface {
        session.sync_surface_orbit_view();
    }

    if let Ok((mut cam, mut cam_tf, mut proj)) = space_cam_q.get_single_mut() {
        cam.is_active = space_active;
        if space_active {
            cam_tf.translation = Vec3::ZERO;
            cam_tf.rotation = Quat::from_euler(
                EulerRot::YXZ,
                session.space.yaw as f32,
                session.space.pitch as f32,
                session.space.roll as f32,
            );
            if let Projection::Perspective(p) = &mut *proj {
                p.fov = settings.fov_deg.to_radians();
                p.near = if active_in_surface {
                    0.008
                } else {
                    (session.space.nearest_clearance as f32 * 0.025).clamp(0.008, 90.0)
                };
                p.far = 180_000.0;
            }
        }
    }

    if !space_active {
        return;
    }

    // Ensure Milky Way backdrop exists
    if store.backdrop_root.is_none() || store.backdrop_seed != session.galaxy.seed {
        if let Some(bg) = store.backdrop_root.take() {
            commands.entity(bg).despawn_recursive();
        }
        let bg =
            spawn_backdrop_starfield(&mut commands, &assets, &mut std_mats, session.galaxy.seed);
        store.backdrop_root = Some(bg);
        store.backdrop_seed = session.galaxy.seed;
    }

    let cam = session.space.pos;
    let sim_t = session.simulation_seconds;
    let sys = session.current_system.clone();

    // Ensure local system textured 3D meshes exist when inside system detail range
    let show_local = session.space.in_local_system || active_in_surface;
    if !show_local {
        despawn_local_system(&mut commands, &mut store);
    } else {
        let need_rebuild = store
            .local
            .as_ref()
            .map(|r| r.system_id != sys.id)
            .unwrap_or(true);
        if need_rebuild {
            despawn_local_system(&mut commands, &mut store);
            store.local = Some(spawn_local_system_rig(
                &mut commands,
                &assets,
                &mut images,
                &mut std_mats,
                &mut planet_mats,
                &mut atmo_mats,
                &sys,
            ));
        }
    }

    let star_pos = space_system_position(&sys);
    let star_r = space_system_radius(&sys);

    // Pre-calculate all body world positions & radii for accurate eclipse shadow cones
    let all_bodies = sys.bodies();
    let body_states: Vec<(&str, bool, Option<&str>, Vec3d, f64)> = all_bodies
        .iter()
        .map(|b| {
            (
                b.id.as_str(),
                b.is_moon,
                b.parent_id.as_deref(),
                space_planet_position(&sys, b, sim_t),
                space_planet_radius(b),
            )
        })
        .collect();

    if let Some(rig) = &mut store.local {
        let (sp, sr, _) = map_space_rel(cam, star_pos, star_r);
        let sr = sr.max(2.0);
        if let Ok(mut tf) = tf_q.get_mut(rig.star_entity) {
            tf.translation = sp;
            tf.scale = Vec3::splat(sr);
        }
        if let Ok(mut tf) = tf_q.get_mut(rig.corona_entity) {
            let to_cam = (-sp).normalize_or_zero();
            tf.translation = sp + to_cam * (sr * 0.48);
            tf.look_at(Vec3::ZERO, Vec3::Y);
            tf.scale = Vec3::splat(sr * 5.8);
        }

        for entry in &mut rig.bodies {
            if let Some((map, poles, basins)) = entry
                .map_job
                .as_mut()
                .and_then(|task| block_on(poll_once(task)))
            {
                if let Some(mat) = planet_mats.get_mut(&entry.planet_mat) {
                    mat.surface_map = images.add(map);
                    mat.polar_map = images.add(poles);
                }
                entry.cyclone_basins = basins;
                entry.map_job = None;
            }
            let Some(body) = sys.find_body(&entry.body_id) else {
                continue;
            };
            let bp = space_planet_position(&sys, body, sim_t);
            let br = space_planet_radius(body);
            let (p, r, vis_scale) = map_space_rel(cam, bp, br);
            let r_clamped = r.max(1.2);
            let q = body_orientation(&sys, body, sim_t);
            let rot = Quat::from_xyzw(q.x as f32, q.y as f32, q.z as f32, q.w as f32).normalize();

            if let Ok(mut tf) = tf_q.get_mut(entry.mesh_entity) {
                tf.translation = p;
                tf.rotation = rot;
                tf.scale = Vec3::splat(r_clamped);
            }

            // World-space sunlight & eye vectors, transformed into local body space for PLANET_FRAGMENT
            let to_star = star_pos.sub(bp);
            let sun_dist = to_star.length().max(1.0);
            let sun_world = to_star.scale(1.0 / sun_dist);
            let eye_world = cam.sub(bp).normalize();
            let sun_local = q.unrotate(sun_world);
            let eye_local = q.unrotate(eye_world);
            let sun_ang_r = (star_r / sun_dist).clamp(0.0, 1.0).asin() as f32;

            // Gather celestial occluders (moons for a planet; host + sibling moons for a moon)
            let mut occ_slots = [Vec4::ZERO; 5];
            let mut world_occs = Vec::new();
            let mut occ_count = 0usize;
            for &(oid, o_is_moon, o_parent, opos, orad) in &body_states {
                if oid == body.id {
                    continue;
                }
                let relevant = if body.is_moon {
                    Some(oid) == body.parent_id.as_deref()
                        || (o_is_moon && o_parent == body.parent_id.as_deref())
                } else {
                    o_is_moon && o_parent == Some(body.id.as_str())
                };
                if !relevant || occ_count >= 5 {
                    continue;
                }
                let rel_local = q.unrotate(opos.sub(bp));
                occ_slots[occ_count] = Vec4::new(
                    rel_local.x as f32,
                    rel_local.y as f32,
                    rel_local.z as f32,
                    orad as f32,
                );
                world_occs.push(Occluder {
                    body_id: oid.to_string(),
                    position: opos,
                    radius: orad,
                });
                occ_count += 1;
            }

            let altitude =
                voxorb_core::planet_frame::surface_height_at_radius(body, (cam - bp).length());
            let mode = if body.id == session.current_body.id {
                session.weather_mode
            } else {
                default()
            };
            let normal = Vec3::new(eye_local.x as f32, eye_local.y as f32, eye_local.z as f32);
            let basins = if session.owns_surface(&sys, body) {
                &session.cyclone_basins
            } else {
                &entry.cyclone_basins
            };
            let storms = basins.at(body, sim_t, mode);
            let regime = crate::weather::Regime::at(body, sim_t, normal, mode)
                .with_cyclones(&storms, normal);
            let mut clouds = CloudField::new(body, &settings, sim_t, altitude, regime);
            clouds.set_cyclones(&storms);
            if let Some(pmat) = planet_mats.get_mut(&entry.planet_mat) {
                let reference = session.space.chart_reference(&sys.id, &body.id);
                entry
                    .detail
                    .update(body, eye_local, altitude, reference, pmat, &mut images);
                pmat.uniforms.clouds = clouds;
                pmat.uniforms.sunlight_radius.x = sun_local.x as f32;
                pmat.uniforms.sunlight_radius.y = sun_local.y as f32;
                pmat.uniforms.sunlight_radius.z = sun_local.z as f32;
                pmat.uniforms.eye_dir_seed.x = eye_local.x as f32;
                pmat.uniforms.eye_dir_seed.y = eye_local.y as f32;
                pmat.uniforms.eye_dir_seed.z = eye_local.z as f32;
                pmat.uniforms.eclipse_tint_sun_ang.w = sun_ang_r;
                pmat.uniforms.flags.x = occ_count as f32;
                pmat.uniforms.occluders = occ_slots;
            }

            // Update volumetric Rayleigh AtmosphereMaterial (outside & inside-atmosphere modes)
            if let (Some(atmo_e), Some(amat_h)) = (entry.atmo_entity, &entry.atmo_mat) {
                let outer_r_vis = r_clamped * entry.atmo_shell_ratio as f32;
                if let Ok(mut tf) = tf_q.get_mut(atmo_e) {
                    tf.translation = p;
                    tf.rotation = Quat::IDENTITY;
                    tf.scale = Vec3::splat(outer_r_vis);
                }

                // Subsolar eclipse visibility for atmosphere shell
                let subsolar = bp.add(sun_world.scale(br));
                let ec = eclipse_coverage(subsolar, star_pos, star_r, &world_occs);
                let sun_vis = (1.0 - 0.94 * ec.coverage) as f32;

                let cam_dist_vis = p.length();
                // Magnify a distant limb for readability, but use the true
                // scale height near the planet. Otherwise the entire sky stays
                // opaque well above the playable atmosphere on large worlds.
                let near = 1. - smooth_band((cam_dist_vis / r_clamped) as f64, 1.035, 1.32);
                let local_scale = surface_scale(body) * body.config.atmosphere.scale_height;
                let scale_height = entry.atmo_scale_height * (1. - near) + local_scale * near;
                // Keep using the back shell until the near plane clears all
                // its triangles. The ray integral determines the actual exit.
                let inside = cam_dist_vis < outer_r_vis * 1.035;
                if let Some(amat) = atmo_mats.get_mut(amat_h) {
                    amat.inside = inside;
                    amat.uniforms.air_color_density.w =
                        (body.config.atmosphere.density * (0.45 - 0.30 * near)) as f32;
                    amat.uniforms.sunlight_visibility = Vec4::new(
                        sun_world.x as f32,
                        sun_world.y as f32,
                        sun_world.z as f32,
                        sun_vis,
                    );
                    amat.uniforms.radii_scale_inside = Vec4::new(
                        r_clamped,
                        outer_r_vis,
                        (scale_height * vis_scale) as f32,
                        if inside { 1.0 } else { 0.0 },
                    );
                    let blocks_per_unit =
                        body.size_blocks as f32 / (std::f32::consts::PI * r_clamped);
                    amat.uniforms.planet_center_scale = p.extend(blocks_per_unit);
                    amat.uniforms.clouds = clouds;
                    amat.uniforms.clouds.basis *= Mat3::from_quat(rot.inverse());
                    if !active_in_surface && clouds.seed_cover.w > 0. && clouds.shell.w < 1. {
                        orbital.view = Some((
                            amat.uniforms.clouds,
                            (-p * blocks_per_unit).extend(1.),
                            amat.uniforms.sunlight_visibility,
                        ));
                    }
                }
            }
        }
    }

    // Nearby sector stars in 3D interstellar space
    let mx = cam.x / SPACE_UNITS_PER_LY;
    let my = cam.y / SPACE_UNITS_PER_LY;
    let mz = cam.z / SPACE_UNITS_PER_LY;
    let nearby = session.galaxy.systems_near(mx, my, mz, 36.0, 64);
    let mut keep_ids = std::collections::HashSet::new();
    let layer = RenderLayers::layer(SPACE_RENDER_LAYER);

    for other in nearby.into_iter().take(60) {
        if show_local && other.id == sys.id {
            continue;
        }
        keep_ids.insert(other.id.clone());
        let opos = space_system_position(&other);
        let rel = opos.sub(cam);
        let dist = rel.length().max(1.0);
        let vis_dist = 72_000.0_f64;
        let pos = Vec3::new(
            (rel.x / dist * vis_dist) as f32,
            (rel.y / dist * vis_dist) as f32,
            (rel.z / dist * vis_dist) as f32,
        );
        let ly = (dist / SPACE_UNITS_PER_LY) as f32;
        let size = (640.0 / (1.0 + ly * 0.22)).clamp(130.0, 480.0);

        let e = *store
            .sector_stars
            .entry(other.id.clone())
            .or_insert_with(|| {
                let sc = other.star.color;
                let col = Color::srgb_u8(sc[0], sc[1], sc[2]);
                let mat = std_mats.add(StandardMaterial {
                    base_color: col,
                    emissive: LinearRgba::from(col) * 3.0,
                    unlit: true,
                    ..default()
                });
                commands
                    .spawn((
                        Mesh3d(assets.dot_sphere.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_translation(pos).with_scale(Vec3::splat(size)),
                        layer.clone(),
                    ))
                    .id()
            });
        if let Ok(mut tf) = tf_q.get_mut(e) {
            tf.translation = pos;
            tf.scale = Vec3::splat(size);
        }
    }

    let stale: Vec<String> = store
        .sector_stars
        .keys()
        .filter(|id| !keep_ids.contains(*id))
        .cloned()
        .collect();
    for id in stale {
        if let Some(e) = store.sector_stars.remove(&id) {
            commands.entity(e).despawn_recursive();
        }
    }
}

/// Renders true 3D inclined orbital paths for planets & moons inside the local system.
fn draw_space_orbit_rings(session: Res<GameSession>, mut gizmos: Gizmos<SpaceGizmoGroup>) {
    if session.scene != SceneMode::Space || !session.space.in_local_system {
        return;
    }

    let fade = smooth_band(session.space.nearest_clearance, 1., 26.) as f32;
    if fade == 0. {
        return;
    }
    let cam = session.space.pos;
    let sys = &session.current_system;
    let star_pos = space_system_position(sys);

    for body in sys.bodies() {
        let orbit_r = space_planet_orbit(sys, body);
        if orbit_r <= 1.0 {
            continue;
        }
        let (center_pos, basis, segs, base_col) = if body.is_moon {
            let Some(pid) = body.parent_id.as_deref() else {
                continue;
            };
            let Some(parent) = sys.find_body(pid) else {
                continue;
            };
            let ppos = space_planet_position(sys, parent, session.simulation_seconds);
            if ppos.sub(cam).length() > orbit_r * 25.0 {
                continue;
            }
            (
                ppos,
                moon_orbit_basis(sys, body),
                48usize,
                Color::srgba(0.60, 0.72, 0.86, 0.20),
            )
        } else {
            (
                star_pos,
                planet_orbit_basis(body),
                96usize,
                Color::srgba(0.42, 0.58, 0.76, 0.20),
            )
        };

        let is_wp = session
            .waypoint
            .as_ref()
            .map(|w| w.system_id == sys.id && w.planet_id == body.id)
            .unwrap_or(false);
        let col = if is_wp {
            Color::srgba(0.96, 0.78, 0.45, 0.55)
        } else {
            base_col
        };

        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let ang = (i as f64 / segs as f64) * std::f64::consts::TAU;
            let (s, c) = ang.sin_cos();
            let wp = center_pos
                .add(basis.u.scale(c * orbit_r))
                .add(basis.v.scale(s * orbit_r));
            let (p, _, _) = map_space_rel(cam, wp, 1.0);
            pts.push(p);
        }
        gizmos.linestrip(pts, col.with_alpha(col.alpha() * fade));
    }
}
