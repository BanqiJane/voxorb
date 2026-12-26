//! First-person view model. A separate depth buffer keeps the hand out of the terrain.
use crate::{
    atlas::icon_pixels,
    state::{ActiveModal, GameSession, SceneMode, UiState},
    voxel_render::{to_bevy_mesh, VoxelMaterials},
};
use bevy::{prelude::*, render::view::RenderLayers};
use std::collections::HashMap;
use voxorb_core::{
    block_ids::is_block_id,
    blocks::{block_def, item_def},
    perspective::Perspective,
    player::GameMode,
    textures::{block_tile_index, tile_uv, FaceRole, ATLAS_WIDTH, TILE_PX},
    world::MeshBuffer,
};

const LAYER: usize = 2;
pub struct HandPlugin;

impl Plugin for HandPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, update_hand.in_set(crate::SceneSync));
    }
}

#[derive(Component, Default)]
struct Hand {
    model: Option<Entity>,
    selected: Option<u16>,
    equip: f32,
    phase: f32,
    cache: HashMap<u16, Handle<Mesh>>,
}

#[derive(Component)]
struct HandCamera;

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
    let mut buf = MeshBuffer::default();
    let skin = Vec3::new(0.67, 0.40, 0.23);
    let sleeve = Vec3::new(0.025, 0.29, 0.28);
    for (center, dims, rgb) in [
        ([0.0, 0.0, -0.06], [0.16, 0.16, 0.24], sleeve),
        ([0.0, 0.0, -0.2], [0.175, 0.175, 0.05], sleeve * 0.78),
        ([0.0, 0.0, -0.32], [0.14, 0.14, 0.24], skin),
        ([0.0, 0.005, -0.5], [0.17, 0.17, 0.17], skin),
        ([0.088, 0.045, -0.49], [0.06, 0.08, 0.12], skin * 0.95),
    ] {
        add_box(
            &mut buf,
            Vec3::from_array(center) * 0.48,
            Vec3::from_array(dims) * 0.48,
            rgb,
            None,
            0,
        );
    }
    let mat = materials.add(StandardMaterial {
        unlit: true,
        ..default()
    });
    commands.spawn((
        Hand::default(),
        Mesh3d(meshes.add(to_bevy_mesh(buf).unwrap())),
        MeshMaterial3d(mat),
        Visibility::Hidden,
        RenderLayers::layer(LAYER),
    ));
}

fn full_block(id: u16) -> bool {
    if !is_block_id(id) {
        return false;
    }
    let def = block_def(id as u8);
    def.shape.is_none() && !def.cross
}

fn item_mesh(id: u16) -> Option<Mesh> {
    let mut buf = MeshBuffer::default();
    if full_block(id) {
        add_box(
            &mut buf,
            Vec3::ZERO,
            Vec3::splat(0.154),
            Vec3::ONE,
            Some(id as u8),
            0,
        );
    } else {
        // Extrude the same 16×16 silhouette as the inventory. Neighboring
        // pixels share an edge, so only the outer side walls are emitted.
        let pixels = icon_pixels();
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
        let tool = item_def(id).is_some_and(|d| d.tool.is_some());
        let scale = if tool { 0.020 } else { 0.014 };
        for y in 0..16 {
            for x in 0..16 {
                let Some(rgb) = pixel(x, y) else { continue };
                let tint = (rgb / 255.0).powf(2.2);
                let mid = if tool {
                    Vec3::new(x as f32 - 2.5, 13.0 - y as f32, 0.0)
                } else {
                    Vec3::new(x as f32 - 7.5, 10.0 - y as f32, 0.0)
                };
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

fn update_hand(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<GameSession>,
    (ui, mats): (Res<UiState>, Res<VoxelMaterials>),
    mut cameras: Query<&mut Camera, With<HandCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut query: Query<(
        Entity,
        &mut Hand,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Ok((root, mut hand, mut transform, mut visible, skin)) = query.get_single_mut() else {
        return;
    };
    let p = &session.player;
    let active = session.scene == SceneMode::Surface
        && p.y < 264.0
        && session.perspective == Perspective::First
        && p.mode != GameMode::Spectator
        && !p.in_shuttle()
        && ui.modal == ActiveModal::None;
    if let Ok(mut camera) = cameras.get_single_mut() {
        camera.is_active = active;
    }
    if !active {
        *visible = Visibility::Hidden;
        return;
    }
    *visible = Visibility::Inherited;
    let id = p.inventory.slots[p.selected_slot].as_ref().map(|s| s.id);
    if id != hand.selected {
        if let Some(entity) = hand.model.take() {
            commands.entity(entity).despawn_recursive();
        }
        hand.selected = id;
        hand.equip = 1.0;
        if let Some(id) = id {
            if let std::collections::hash_map::Entry::Vacant(e) = hand.cache.entry(id) {
                if let Some(m) = item_mesh(id) {
                    e.insert(meshes.add(m));
                }
            }
            if let Some(m) = hand.cache.get(&id) {
                let cube = full_block(id);
                let material = if cube {
                    mats.held.clone()
                } else {
                    skin.0.clone()
                };
                let pose = if cube {
                    Transform::from_xyz(0.0, 0.082, -0.335).with_rotation(Quat::from_euler(
                        EulerRot::XYZ,
                        0.0,
                        0.35,
                        -0.22,
                    ))
                } else {
                    Transform::from_xyz(0.0, 0.036, -0.30).with_rotation(Quat::from_euler(
                        EulerRot::XYZ,
                        -0.45,
                        -0.72,
                        0.25,
                    ))
                };
                let entity = commands
                    .spawn((
                        Mesh3d(m.clone()),
                        MeshMaterial3d(material),
                        pose,
                        RenderLayers::layer(LAYER),
                    ))
                    .id();
                commands.entity(root).add_child(entity);
                hand.model = Some(entity);
            }
        }
    }
    let dt = time.delta_secs().min(0.1);
    let speed = if p.on_ground && p.mounted_boat.is_none() {
        p.vx.hypot(p.vz).min(7.0)
    } else {
        0.0
    };
    hand.phase += speed * 2.3 * dt;
    hand.equip = (hand.equip - dt / 0.22).max(0.0);
    let walk = (speed / 3.0).min(1.0);
    let bob = hand.phase.sin() * 0.014 * walk + (session.elapsed_secs * 1.8).sin() * 0.0035;
    let sway = (hand.phase * 0.5).cos() * 0.009 * walk;
    let swing = (p.swing_timer * std::f32::consts::PI).sin();
    transform.translation = Vec3::new(
        0.43 + sway - swing * 0.05,
        -0.38 - 0.48 * voxorb_core::planet_frame::smooth_band(p.y as f64, 208., 264.) as f32 + bob
            - 0.07 * swing
            - 0.20 * hand.equip,
        -0.34 - swing * 0.06,
    );
    transform.rotation = Quat::from_euler(
        EulerRot::XYZ,
        0.30 + 0.26 * swing,
        0.42 + 0.22 * swing,
        0.1 - 0.24 * swing,
    );
}
