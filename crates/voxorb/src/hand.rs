//! First-person view model. A separate depth buffer keeps the hand out of the terrain.
use crate::{
    atlas::hand_pixels,
    entity_render::view_arm,
    state::{ActiveModal, GameSession, SceneMode, UiState},
    tools::{self, ToolModels},
    voxel_render::{sync_camera_and_lighting, to_bevy_mesh, MainCamera, VoxelMaterials},
};
use bevy::{prelude::*, render::view::RenderLayers};
use std::collections::HashMap;
use voxorb_core::{
    block_ids::is_block_id,
    blocks::{block_def, item_def, ToolKind},
    perspective::Perspective,
    player::{GameMode, Stance, SPRINT_SPEED, WALK_SPEED},
    textures::{block_tile_index, tile_uv, FaceRole, ATLAS_WIDTH, TILE_PX},
    world::MeshBuffer,
};

const LAYER: usize = 2;
pub struct HandPlugin;

impl Plugin for HandPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ItemMeshes>();
        app.add_systems(Startup, (setup, tools::setup)).add_systems(
            Update,
            (update_hand, light_hand.after(sync_camera_and_lighting)).in_set(crate::SceneSync),
        );
    }
}

#[derive(Component, Default)]
struct Hand {
    look: voxorb_core::appearance::Look,
    model: Option<Entity>,
    selected: Option<u16>,
    screen: Option<Handle<StandardMaterial>>,
    weather_screen: Option<([usize; 4], Handle<Image>)>,
    equip: f32,
    phase: f32,
    run: f32,
    swim: f32,
    dive: f32,
    last_look: Option<Vec2>,
    lag: Vec2,
    flat_material: Handle<StandardMaterial>,
}

/// Shared by the first-person hand and world drops. ToolModels handles tools separately.
#[derive(Resource, Default)]
pub(crate) struct ItemMeshes(HashMap<u16, Handle<Mesh>>);

impl ItemMeshes {
    pub(crate) fn get(&mut self, id: u16, meshes: &mut Assets<Mesh>) -> Option<Handle<Mesh>> {
        let mesh = match self.0.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(meshes.add(item_mesh(id)?)),
        };
        Some(mesh.clone())
    }
}

#[derive(Component)]
struct HandCamera;

#[derive(Component)]
struct ViewArm;

#[derive(Component)]
struct SwimArm;

#[derive(Component)]
struct HandLight {
    direction: Vec3,
    lux: f32,
}

fn light_hand(
    session: Res<GameSession>,
    camera: Query<(&MainCamera, &Transform), Without<HandLight>>,
    mut lights: Query<(&HandLight, &mut Transform, &mut DirectionalLight)>,
) {
    let Ok((view, camera)) = camera.get_single() else {
        return;
    };
    let s = session.sun_dir;
    let sun = camera.rotation.inverse() * Vec3::new(s.x as f32, s.y as f32, s.z as f32);
    let daylight = session.sun_factor * (1. - view.underground) * (1. - view.water_absorption);
    for (base, mut transform, mut light) in &mut lights {
        // Keep a soft fill in caves. Turning in sunlight moves highlights
        // across the facets without rotating the view-model camera.
        let from = base.direction + sun * (daylight * 0.58);
        transform.look_to(-from, Vec3::Y);
        light.illuminance = base.lux * (0.28 + 0.72 * daylight);
    }
}

// Right and up form a counterclockwise local basis for each face.
const FACES: [(Vec3, Vec3, f32); 6] = [
    (Vec3::X, Vec3::Y, 0.90),
    (Vec3::NEG_X, Vec3::Y, 0.68),
    (Vec3::NEG_Z, Vec3::Y, 0.82),
    (Vec3::Z, Vec3::Y, 0.67),
    (Vec3::X, Vec3::NEG_Z, 1.0),
    (Vec3::X, Vec3::Z, 0.50),
];

fn add_box(
    buf: &mut MeshBuffer,
    center: Vec3,
    dims: Vec3,
    color: Vec3,
    block: Option<u8>,
    skip: u8,
) {
    let half = dims * 0.5;
    for (i, (right, up, light)) in FACES.iter().copied().enumerate() {
        if skip & (1 << i) != 0 {
            continue;
        }
        let normal = right.cross(up);
        let face = center + normal * half;
        let (u, v) = (right * half, up * half);
        let role = match i {
            4 => FaceRole::Top,
            5 => FaceRole::Bottom,
            _ => FaceRole::Side,
        };
        let [u0, v0, u1, v1] = block.map_or([0.0; 4], |id| tile_uv(block_tile_index(id, role)));
        let tint = (color * light).extend(1.0).to_array();
        buf.push_quad(
            [face - u - v, face + u - v, face - u + v, face + u + v].map(|p| p.to_array()),
            normal.to_array(),
            [[u0, v1], [u1, v1], [u0, v0], [u1, v0]],
            [tint; 4],
            false,
        );
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        HandCamera,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 75.0f32.to_radians(),
            near: 0.01,
            far: 3.0,
            ..default()
        }),
        RenderLayers::layer(LAYER),
    ));
    // Lighting is local to the view model. In particular it never affects
    // the terrain or casts a shadow from the hand into the world.
    for (direction, lux, color) in [
        (
            Vec3::new(-0.65, 0.91, 0.56),
            7300.,
            Color::srgb(1., 0.97, 0.94),
        ),
        (
            Vec3::new(0.64, 0.46, -0.8),
            5400.,
            Color::srgb(0.65, 0.84, 1.),
        ),
    ] {
        commands.spawn((
            HandLight { direction, lux },
            DirectionalLight {
                illuminance: lux,
                color,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_translation(direction).looking_at(Vec3::ZERO, Vec3::Y),
            RenderLayers::layer(LAYER),
        ));
    }
    let flat_material = materials.add(StandardMaterial {
        unlit: true,
        ..default()
    });
    let arm = Mesh3d(meshes.add(view_arm(default())));
    let cloth = MeshMaterial3d(materials.add(StandardMaterial {
        perceptual_roughness: 0.92,
        reflectance: 0.09,
        ..default()
    }));
    commands.spawn((
        SwimArm,
        arm.clone(),
        cloth.clone(),
        Visibility::Hidden,
        RenderLayers::layer(LAYER),
    ));
    commands
        .spawn((
            Hand {
                flat_material,
                ..default()
            },
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .with_child((ViewArm, arm, cloth, RenderLayers::layer(LAYER)));
}

pub(crate) fn full_block(id: u16) -> bool {
    if !is_block_id(id) {
        return false;
    }
    let def = block_def(id as u8);
    def.shape.is_none() && !def.cross
}

pub(crate) const BLOCK_SIZE: f32 = 0.154;
pub(crate) const PIXEL_SIZE: f32 = 0.014;

fn item_mesh(id: u16) -> Option<Mesh> {
    let mut buf = MeshBuffer::default();
    if full_block(id) {
        add_box(
            &mut buf,
            Vec3::ZERO,
            Vec3::splat(BLOCK_SIZE),
            Vec3::ONE,
            Some(id as u8),
            0,
        );
    } else {
        // Extrude the 16×16 hand silhouette. The inventory art already has
        // perspective and lighting baked into its pixels.
        let pixels = hand_pixels();
        let col = id as usize % 16 * TILE_PX;
        let row = id as usize / 16 * TILE_PX;
        let pixel = |x: i32, y: i32| -> Option<Vec3> {
            if !(0..16).contains(&x) || !(0..16).contains(&y) {
                return None;
            }
            let i = ((row + y as usize) * ATLAS_WIDTH + col + x as usize) * 4;
            let rgba = pixels.get(i..i + 4)?;
            (rgba[3] >= 24).then(|| Vec3::new(rgba[0] as f32, rgba[1] as f32, rgba[2] as f32))
        };
        let scale = PIXEL_SIZE;
        for y in 0..16 {
            for x in 0..16 {
                let Some(rgb) = pixel(x, y) else { continue };
                let tint = (rgb / 255.0).powf(2.2);
                let mid = Vec3::new(x as f32 - 7.5, 10.0 - y as f32, 0.0);
                let mut skip = 0;
                for (k, (dx, dy)) in [(1, 0), (-1, 0), (0, -1), (0, 1)].into_iter().enumerate() {
                    if pixel(x + dx, y + dy).is_some() {
                        skip |= 1 << (k + 2);
                    }
                }
                add_box(
                    &mut buf,
                    mid * scale,
                    Vec3::new(scale, scale, 0.022),
                    tint,
                    None,
                    skip,
                );
            }
        }
    }
    to_bevy_mesh(buf)
}

#[test]
#[allow(clippy::chunks_exact_to_as_chunks)]
fn shared_acacia_mesh_uses_bark_on_sides_and_end_grain_on_caps() {
    use bevy::render::mesh::VertexAttributeValues;
    use voxorb_core::block_ids::block;
    let id = block::ACACIA_LOG;
    let mesh = item_mesh(id as u16).unwrap();
    let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {
        panic!("block has no texture coordinates");
    };
    let end = block_tile_index(id, FaceRole::Top);
    assert_ne!(end, id);
    assert_eq!(uvs.len(), 24);
    for (face, uv) in uvs.chunks_exact(4).enumerate() {
        let [u0, v0, u1, v1] = tile_uv(if face < 4 { id } else { end });
        assert_eq!(uv, [[u0, v1], [u1, v1], [u0, v0], [u1, v0]]);
    }
}

// Roll the grip around the bail so the bucket hangs below the hand.
fn bucket_wrist() -> Quat {
    Quat::from_rotation_x(0.53) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
}

fn tool_pose(id: u16, kind: Option<ToolKind>) -> Transform {
    if voxorb_core::block_ids::item::is_tablet(id) {
        return Transform::from_rotation(
            Quat::from_rotation_z(0.30) * Quat::from_rotation_y(-0.52),
        );
    }
    match kind {
        None => {
            let rotation = bucket_wrist().inverse();
            Transform::from_rotation(rotation).with_translation(rotation * -tools::BUCKET_GRIP)
        }
        Some(ToolKind::Hoe) => Transform::from_rotation(Quat::from_rotation_y(0.34)),
        Some(ToolKind::Shovel) => Transform::from_rotation(Quat::from_rotation_y(-0.28)),
        _ => Transform::IDENTITY,
    }
}

type HandAssets<'w> = (
    ResMut<'w, Assets<Mesh>>,
    ResMut<'w, Assets<StandardMaterial>>,
    ResMut<'w, Assets<Image>>,
);

type LeftArm = (With<SwimArm>, Without<ViewArm>, Without<Hand>);

#[allow(clippy::too_many_arguments)]
fn update_hand(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<GameSession>,
    (ui, mats, tools): (Res<UiState>, Res<VoxelMaterials>, Res<ToolModels>),
    mut cameras: Query<&mut Camera, With<HandCamera>>,
    (mut meshes, mut materials, mut images): HandAssets,
    mut items: ResMut<ItemMeshes>,
    mut query: Query<(Entity, &mut Hand, &mut Transform, &mut Visibility), Without<ViewArm>>,
    mut arms: Query<(&mut Mesh3d, &mut Transform), With<ViewArm>>,
    mut left: Query<(&mut Mesh3d, &mut Transform, &mut Visibility), LeftArm>,
) {
    let Ok((root, mut hand, mut transform, mut visible)) = query.get_single_mut() else {
        return;
    };
    let p = &session.player;
    let active = session.scene == SceneMode::Surface
        && p.y < 264.0
        && session.perspective == Perspective::First
        && p.mounted_boat.is_none()
        && p.mode != GameMode::Spectator
        && !p.in_shuttle()
        && ui.modal == ActiveModal::None;
    let Ok(mut camera) = cameras.get_single_mut() else {
        return;
    };
    camera.is_active = active;
    let (mut left_mesh, mut left_arm, mut left_visible) = left.single_mut();
    *left_visible = Visibility::Hidden;
    if !active {
        *visible = Visibility::Hidden;
        hand.last_look = None;
        hand.lag = Vec2::ZERO;
        hand.run = 0.;
        return;
    }
    let (mut arm_mesh, mut arm) = arms.single_mut();
    *visible = Visibility::Inherited;
    if p.wardrobe.worn != hand.look {
        hand.look = p.wardrobe.worn;
        *arm_mesh = Mesh3d(meshes.add(view_arm(hand.look)));
        *left_mesh = arm_mesh.clone();
    }
    let id = p.inventory.slots[p.selected_slot].as_ref().map(|s| s.id);
    let def = id.and_then(item_def);
    let tool = def.and_then(|d| d.tool);
    let bucket = def.is_some_and(|d| d.bucket);
    let screen = match id {
        Some(voxorb_core::block_ids::item::TERRAIN_SCANNER) => ui
            .scanner_display
            .as_ref()
            .filter(|(seed, _)| *seed == session.world.terrain.seed)
            .map(|(_, image)| image.clone()),
        Some(voxorb_core::block_ids::item::WEATHER_FORECASTER) => {
            let hour = session.local_time().0 as usize;
            let sky = crate::weather::forecast::glance(&session);
            let symbols =
                std::array::from_fn(|i| crate::atlas::weather_symbol(sky[i], (hour + i * 6) % 24));
            let (previous, image) = hand.weather_screen.get_or_insert_with(|| {
                (symbols, images.add(crate::atlas::weather_screen(symbols)))
            });
            if symbols != *previous {
                *image = images.add(crate::atlas::weather_screen(symbols));
                *previous = symbols;
            }
            Some(image.clone())
        }
        _ => None,
    };
    if id != hand.selected || screen.is_some() != hand.screen.is_some() {
        if let Some(entity) = hand.model.take() {
            commands.entity(entity).despawn_recursive();
        }
        hand.selected = id;
        hand.screen = None;
        hand.equip = 1.0;
        if let Some(id) = id {
            let model = if let Some(mesh) = tools.meshes.get(&id) {
                Some((mesh.clone(), tools.material.clone(), tool_pose(id, tool)))
            } else {
                items.get(id, &mut meshes).map(|mesh| {
                    let (material, pose) = if full_block(id) {
                        (
                            mats.block_item(id, true).clone(),
                            Transform::from_xyz(0., 0.115, -0.06)
                                .with_rotation(Quat::from_rotation_x(0.58)),
                        )
                    } else {
                        (
                            hand.flat_material.clone(),
                            Transform::from_xyz(0., 0.085, -0.06)
                                .with_rotation(Quat::from_rotation_y(-0.55)),
                        )
                    };
                    (mesh, material, pose)
                })
            };
            if let Some((mesh, material, pose)) = model {
                let entity = commands
                    .spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        pose,
                        RenderLayers::layer(LAYER),
                    ))
                    .id();
                commands.entity(root).add_child(entity);
                if let Some(image) = screen {
                    let display = materials.add(StandardMaterial {
                        base_color_texture: Some(image),
                        unlit: true,
                        ..default()
                    });
                    hand.screen = Some(display.clone());
                    commands.entity(entity).with_child((
                        Mesh3d(meshes.add(Rectangle::new(0.24, 0.14))),
                        MeshMaterial3d(display),
                        Transform::from_xyz(-0.11, 0.08, 0.022),
                        RenderLayers::layer(LAYER),
                    ));
                }
                hand.model = Some(entity);
            }
        }
    } else if let (Some(display), Some(image)) = (&hand.screen, screen) {
        // Rebind the texture without rebuilding the model or replaying the equip animation.
        if materials
            .get(display)
            .is_some_and(|m| m.base_color_texture.as_ref() != Some(&image))
        {
            materials.get_mut(display).unwrap().base_color_texture = Some(image);
        }
    }
    let dt = time.delta_secs().min(0.1);
    let look = Vec2::new(p.yaw, p.pitch);
    let delta = look - hand.last_look.replace(look).unwrap_or(look);
    let turn = Vec2::new(delta.x.sin(), delta.y);
    hand.lag = (hand.lag * (-14. * dt).exp() + turn * 0.32).clamp_length_max(0.09);
    let speed = if p.on_ground && !p.flying && !p.feet_in_water && !p.feet_in_lava {
        p.vx.hypot(p.vz).min(SPRINT_SPEED)
    } else {
        0.0
    };
    let prone = p.prone_amount();
    hand.phase = (hand.phase + speed * (1.72 + 2. * prone) * dt) % std::f32::consts::TAU;
    let running = if p.sprinting {
        (speed / WALK_SPEED).min(1.)
    } else {
        0.
    };
    hand.run += (running - hand.run) * (1. - (-14. * dt).exp());
    hand.equip = (hand.equip - dt / 0.22).max(0.0);
    let walk = (speed / 3.0).min(1.0) * (1. - hand.run);
    let bob = (hand.phase * 2.).sin() * 0.010 * walk + (session.elapsed_secs * 1.8).sin() * 0.0035;
    let sway = hand.phase.cos() * 0.012 * walk;
    let airborne = if p.on_ground || p.flying {
        0.
    } else {
        (p.vy / 9.).clamp(-1., 1.)
    };
    let water = p.swim_mode();
    let blend = 1. - (-12. * dt).exp();
    hand.swim += (f32::from(water.is_some()) - hand.swim) * blend;
    hand.dive +=
        (f32::from(water == Some(voxorb_core::player::SwimMode::Dive)) - hand.dive) * blend;
    let swim_speed = Vec3::new(p.vx, p.vy, p.vz).length();
    hand.phase += dt * hand.swim * crate::entity_render::swim_stroke_rate(swim_speed, hand.dive);
    let swing = (p.swing_timer * std::f32::consts::PI).sin().max(0.);
    let strike = swing * swing;
    // Fold the elbow and pump the fist inward on the forward stride.
    // Keep the grip steady enough to read a tablet and let the strike take over.
    let run = hand.run
        * (1. - strike)
        * if bucket || id.is_some_and(voxorb_core::block_ids::item::is_tablet) {
            0.32
        } else if id.is_some() {
            0.65
        } else {
            1.
        };
    let (drive, recovery) = hand.phase.sin_cos();
    let crawl = prone * (1. - strike) * (speed / Stance::Prone.speed()).min(1.);
    let lift = -swing * (p.swing_timer * std::f32::consts::TAU).sin();
    let (reach, tilt, arc) = match tool {
        Some(ToolKind::Sword) => (0.155, 0.36, 0.94),
        Some(ToolKind::Shovel) => (0.11, 0.68, 0.35),
        Some(_) => (0.12, 0.58, 0.64),
        None => (0.07, 0.28, 0.28),
    };
    let fade = voxorb_core::planet_frame::smooth_band(p.y as f64, 208., 264.) as f32;
    // The projection has a fixed vertical FOV. Keep the idle grip near the
    // right quarter and leave room for the pick's outer tip in narrow windows.
    let aspect = camera
        .logical_viewport_size()
        .filter(|size| size.min_element() > 0.)
        .map_or(1.68, |size| size.x / size.y);
    let fit = (aspect / 1.57).clamp(0.45, 1.);
    let grip_x = (aspect * 0.245).min(0.56) + (1.68 - aspect).clamp(0., 0.36) * 0.1;
    let grip_y = if bucket {
        -0.062
    } else if id.is_none() {
        -0.275
    } else {
        -0.315
    };
    transform.scale = Vec3::splat(fit);
    transform.translation = Vec3::new(
        grip_x + sway - (grip_x - (0.413 - reach) * fit) * strike + 0.14 * hand.lag.x
            - fit * (0.045 * prone + 0.034 * drive * crawl)
            - run * fit * (0.041 + 0.062 * drive),
        grip_y - 0.7 * fade + bob + 0.047 * lift
            - 0.23 * hand.equip
            - 0.14 * hand.lag.y
            - 0.04 * airborne
            + 0.03 * recovery.max(0.) * crawl
            + run * (0.035 + 0.065 * drive + 0.019 * recovery),
        -0.595 - 0.095 * strike + lift * 0.04 - 0.058 * drive * run - 0.085 * drive * crawl,
    );
    if bucket {
        transform.rotation = Quat::from_euler(
            EulerRot::YXZ,
            -0.04 - hand.lag.x,
            0.26 + bob - 0.54 * strike - hand.lag.y,
            -0.06 + 2. * sway + 0.18 * lift - 0.25 * hand.equip,
        ) * bucket_wrist();
    } else {
        transform.rotation = Quat::from_euler(
            EulerRot::ZXY,
            -0.40 + 1.7 * sway + arc * strike - 0.18 * lift - 0.25 * hand.equip - hand.lag.x
                + 0.16 * drive * run,
            -0.29 + bob * 1.4 - tilt * strike + 0.16 * lift - hand.lag.y - 0.16 * recovery * run,
            0.10 + 0.36 * strike + 2. * sway - hand.lag.x,
        );
    }
    // The hand and item share a pivot, but the elbow always points back
    // toward the right shoulder, independently of the tool's wrist rotation.
    let toward_shoulder = Quat::from_euler(
        EulerRot::YXZ,
        0.40 + 0.36 * strike + run * (0.23 + 0.17 * drive) - hand.lag.x,
        std::f32::consts::FRAC_PI_2
            + 0.53
            + 0.17 * lift
            + run * (0.16 + 0.20 * recovery)
            + if bucket { 0.25 } else { 0. }
            - hand.lag.y,
        -0.14 + 0.33 * strike + run * 0.22 * drive,
    );
    if hand.swim > 0.01 {
        let stroke = |side: f32| {
            let sweep = (side * drive).lerp(recovery, hand.dive);
            let wide = (side * recovery).lerp(drive, hand.dive);
            Vec3::new(
                side * (0.12 * wide - 0.065 * sweep),
                0.064 * sweep - 0.025 * wide,
                -0.13 * sweep,
            )
        };
        let amount = hand.swim * fit;
        let grip = if id.is_some() { 0.35 } else { 1. };
        transform.translation += stroke(1.) * amount * (1. - strike) * grip;
        transform.rotation *= Quat::from_rotation_z(0.28 * drive * amount * grip);
        *left_visible = Visibility::Inherited;
        left_arm.translation =
            Vec3::new(-grip_x, -0.27 - 0.48 * (1. - hand.swim), -0.595) + stroke(-1.) * amount;
        left_arm.rotation = Quat::from_euler(
            EulerRot::YXZ,
            -0.45,
            2.1 - 0.23 * recovery,
            0.18 + drive * 0.17,
        );
        left_arm.scale = Vec3::splat(0.78 * fit);
    }
    arm.rotation = transform.rotation.inverse() * toward_shoulder;
    arm.scale = Vec3::splat(0.78);
}
