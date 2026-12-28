//! Real 3D Bevy mesh rendering for mobs (pig, sheep, cow, chicken, duck, goose, zombie),
//! oak boats, item drops, and the player model.

use crate::hand::{full_block, ItemMeshes, BLOCK_SIZE, PIXEL_SIZE};
use crate::rowing::{arm_rotations, Rowing, SEAT, SIDES, UPPER_ARM};
use crate::state::{GameSession, SceneMode};
use crate::tools::ToolModels;
use crate::voxel_render::VoxelMaterials;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::{HashMap, HashSet};
use voxorb_core::boats::{Boat, Passenger, PASSENGER_Z};
use voxorb_core::mobs::{mob_spec, MobKind};
use voxorb_core::perspective::Perspective;
use voxorb_core::player::GameMode;

pub struct EntityRenderPlugin;

mod boat_mesh;

impl Plugin for EntityRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_entity_render_assets)
            .add_systems(
                Update,
                (
                    sync_mob_models.in_set(crate::SceneSync),
                    sync_boat_models.in_set(crate::SceneSync),
                    sync_drop_models,
                    sync_player_model.in_set(crate::SceneSync),
                ),
            );
    }
}

#[derive(Resource)]
struct EntityRenderAssets {
    hull: Handle<Mesh>,
    oars: [Handle<Mesh>; 2],
    boat_material: Handle<StandardMaterial>,
    cube: Handle<Mesh>,
    quad: Handle<Mesh>,
    hurt_mat: Handle<StandardMaterial>,
    face_mats: HashMap<FaceKey, Handle<StandardMaterial>>,
    color_mats: HashMap<[u8; 3], Handle<StandardMaterial>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FaceKey {
    Pig,
    Sheep,
    Cow,
    Chicken,
    Duck,
    Goose,
    Zombie,
    Player,
    Companion,
}

impl From<MobKind> for FaceKey {
    fn from(k: MobKind) -> Self {
        match k {
            MobKind::Pig => FaceKey::Pig,
            MobKind::Sheep => FaceKey::Sheep,
            MobKind::Cow => FaceKey::Cow,
            MobKind::Chicken => FaceKey::Chicken,
            MobKind::Duck => FaceKey::Duck,
            MobKind::Goose => FaceKey::Goose,
            MobKind::Zombie => FaceKey::Zombie,
        }
    }
}

impl EntityRenderAssets {
    fn color_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        rgb: [u8; 3],
    ) -> Handle<StandardMaterial> {
        if let Some(h) = self.color_mats.get(&rgb) {
            return h.clone();
        }
        let h = materials.add(StandardMaterial {
            base_color: Color::srgb_u8(rgb[0], rgb[1], rgb[2]),
            perceptual_roughness: 0.92,
            reflectance: 0.06,
            ..default()
        });
        self.color_mats.insert(rgb, h.clone());
        h
    }
}

fn hex_rgb(hex: u32) -> [u8; 3] {
    [
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    ]
}

fn build_face_image(key: FaceKey) -> Image {
    let mut px = vec![0u8; 16 * 16 * 4];
    let mut fill = |x0: usize, y0: usize, w: usize, h: usize, rgb: [u8; 3]| {
        for y in y0..(y0 + h).min(16) {
            for x in x0..(x0 + w).min(16) {
                let i = (y * 16 + x) * 4;
                px[i] = rgb[0];
                px[i + 1] = rgb[1];
                px[i + 2] = rgb[2];
                px[i + 3] = 255;
            }
        }
    };

    match key {
        FaceKey::Pig => {
            fill(0, 0, 16, 16, hex_rgb(0xf0a5a2));
            fill(3, 5, 1, 1, [255, 255, 255]);
            fill(4, 5, 1, 1, hex_rgb(0x1a1a2a));
            fill(11, 5, 1, 1, hex_rgb(0x1a1a2a));
            fill(12, 5, 1, 1, [255, 255, 255]);
            fill(5, 9, 6, 4, hex_rgb(0xf7c4c2));
            fill(6, 10, 1, 1, hex_rgb(0xa06060));
            fill(9, 10, 1, 1, hex_rgb(0xa06060));
        }
        FaceKey::Sheep => {
            fill(0, 0, 16, 16, hex_rgb(0xd6cfc4));
            fill(3, 6, 1, 1, [255, 255, 255]);
            fill(4, 6, 1, 1, hex_rgb(0x1a1a2a));
            fill(11, 6, 1, 1, hex_rgb(0x1a1a2a));
            fill(12, 6, 1, 1, [255, 255, 255]);
            fill(7, 11, 2, 1, hex_rgb(0xb0a89a));
        }
        FaceKey::Cow => {
            fill(0, 0, 16, 16, hex_rgb(0x5b4436));
            fill(3, 5, 1, 1, [255, 255, 255]);
            fill(4, 5, 1, 1, hex_rgb(0x1a1a2a));
            fill(11, 5, 1, 1, hex_rgb(0x1a1a2a));
            fill(12, 5, 1, 1, [255, 255, 255]);
            fill(4, 9, 8, 5, hex_rgb(0xd8c8c0));
            fill(6, 11, 1, 1, hex_rgb(0xa08078));
            fill(9, 11, 1, 1, hex_rgb(0xa08078));
        }
        FaceKey::Chicken => {
            fill(0, 0, 16, 16, hex_rgb(0xf4f2ec));
            fill(2, 5, 1, 1, [255, 255, 255]);
            fill(3, 5, 1, 2, hex_rgb(0x181820));
            fill(13, 5, 1, 1, [255, 255, 255]);
            fill(12, 5, 1, 2, hex_rgb(0x181820));
        }
        FaceKey::Duck => {
            fill(0, 0, 16, 16, hex_rgb(0x246b47));
            fill(2, 5, 1, 1, hex_rgb(0xe8f4ec));
            fill(3, 5, 1, 2, hex_rgb(0x121814));
            fill(13, 5, 1, 1, hex_rgb(0xe8f4ec));
            fill(12, 5, 1, 2, hex_rgb(0x121814));
        }
        FaceKey::Goose => {
            fill(0, 0, 16, 16, hex_rgb(0xfbfaf6));
            fill(2, 5, 1, 1, [255, 255, 255]);
            fill(3, 5, 1, 2, hex_rgb(0x1a1a24));
            fill(13, 5, 1, 1, [255, 255, 255]);
            fill(12, 5, 1, 2, hex_rgb(0x1a1a24));
        }
        FaceKey::Zombie => {
            fill(0, 0, 16, 16, hex_rgb(0x4a8a4a));
            fill(3, 5, 3, 2, hex_rgb(0x132a13));
            fill(10, 5, 3, 2, hex_rgb(0x132a13));
            fill(5, 10, 6, 2, hex_rgb(0x132a13));
        }
        FaceKey::Companion => {
            fill(0, 0, 16, 16, hex_rgb(0xb77951));
            fill(0, 0, 16, 4, hex_rgb(0x3b2a1a));
            for x in [0, 14] {
                fill(x, 4, 2, 4, hex_rgb(0x3b2a1a));
            }
            for x in [3, 10] {
                fill(x, 5, 3, 1, hex_rgb(0x62351c));
                fill(x, 7, 3, 2, hex_rgb(0xfdf2e0));
                fill(if x == 3 { 4 } else { 10 }, 7, 2, 2, hex_rgb(0x263435));
            }
            fill(5, 11, 6, 1, hex_rgb(0x713727));
            fill(6, 12, 4, 1, hex_rgb(0x713727));
        }
        FaceKey::Player => {
            fill(0, 0, 16, 16, hex_rgb(0xc69c6d));
            fill(0, 0, 16, 4, hex_rgb(0x3b2a1a));
            fill(0, 4, 2, 4, hex_rgb(0x3b2a1a));
            fill(14, 4, 2, 4, hex_rgb(0x3b2a1a));
            fill(3, 6, 3, 3, [255, 255, 255]);
            fill(10, 6, 3, 3, [255, 255, 255]);
            fill(4, 8, 1, 2, hex_rgb(0x3a5a8a));
            fill(11, 8, 1, 2, hex_rgb(0x3a5a8a));
            fill(5, 12, 6, 1, hex_rgb(0x8a5a42));
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

fn setup_entity_render_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Share the colored mesh pipeline with tools so the first equip in
    // third person doesn't have to wait for another shader variant.
    let mut cube = Mesh::from(Cuboid::new(1.0, 1.0, 1.0));
    cube.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        vec![[1.0_f32; 4]; cube.count_vertices()],
    );
    let cube = meshes.add(cube);
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let hurt_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.22, 0.22),
        perceptual_roughness: 0.9,
        ..default()
    });

    let mut face_mats = HashMap::new();
    for key in [
        FaceKey::Pig,
        FaceKey::Sheep,
        FaceKey::Cow,
        FaceKey::Chicken,
        FaceKey::Duck,
        FaceKey::Goose,
        FaceKey::Zombie,
        FaceKey::Player,
        FaceKey::Companion,
    ] {
        let img = images.add(build_face_image(key));
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(img),
            perceptual_roughness: 0.92,
            reflectance: 0.05,
            ..default()
        });
        face_mats.insert(key, mat);
    }

    commands.insert_resource(EntityRenderAssets {
        hull: meshes.add(boat_mesh::hull()),
        oars: SIDES.map(|side| meshes.add(boat_mesh::oar(side))),
        boat_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.77,
            reflectance: 0.15,
            ..default()
        }),
        cube,
        quad,
        hurt_mat,
        face_mats,
        color_mats: HashMap::new(),
    });
    commands.insert_resource(MobModelStore::default());
    commands.insert_resource(BoatModelStore::default());
    commands.insert_resource(DropModelStore::default());
    commands.insert_resource(PlayerModelStore::default());
}

// ============================================================
// Mobs
// ============================================================

struct MobRig {
    root: Entity,
    legs: Vec<Entity>,
    wings: Vec<(Entity, f32)>,
    parts: Vec<(Entity, Handle<StandardMaterial>)>,
    flashing: bool,
    flap_phase: f32,
}

#[derive(Resource, Default)]
struct MobModelStore {
    rigs: HashMap<u64, MobRig>,
}

fn spawn_box_child(
    commands: &mut Commands,
    parent: Entity,
    cube: &Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    (size, pos): ([f32; 3], [f32; 3]),
    rot: Quat,
    parts: &mut Vec<(Entity, Handle<StandardMaterial>)>,
) -> Entity {
    let e = commands
        .spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(Vec3::from_array(pos))
                .with_rotation(rot)
                .with_scale(Vec3::from_array(size)),
        ))
        .id();
    commands.entity(parent).add_child(e);
    parts.push((e, mat));
    e
}

fn spawn_head_with_face(
    commands: &mut Commands,
    parent: Entity,
    assets: &EntityRenderAssets,
    head_mat: Handle<StandardMaterial>,
    face_key: FaceKey,
    (size, pos): ([f32; 3], [f32; 3]),
    parts: &mut Vec<(Entity, Handle<StandardMaterial>)>,
) {
    spawn_box_child(
        commands,
        parent,
        &assets.cube,
        head_mat,
        (size, pos),
        Quat::IDENTITY,
        parts,
    );
    let face_plus_z = !matches!(face_key, FaceKey::Player | FaceKey::Companion);
    if let Some(fmat) = assets.face_mats.get(&face_key) {
        let z_off = if face_plus_z {
            size[2] * 0.5 + 0.004
        } else {
            -(size[2] * 0.5 + 0.004)
        };
        let rot = if face_plus_z {
            Quat::IDENTITY
        } else {
            Quat::from_rotation_y(std::f32::consts::PI)
        };
        let fe = commands
            .spawn((
                Mesh3d(assets.quad.clone()),
                MeshMaterial3d(fmat.clone()),
                Transform::from_translation(Vec3::new(pos[0], pos[1], pos[2] + z_off))
                    .with_rotation(rot)
                    .with_scale(Vec3::new(size[0], size[1], 1.0)),
            ))
            .id();
        commands.entity(parent).add_child(fe);
        parts.push((fe, fmat.clone()));
    }
}

fn spawn_mob_rig(
    commands: &mut Commands,
    assets: &mut EntityRenderAssets,
    materials: &mut Assets<StandardMaterial>,
    kind: MobKind,
    pos: Vec3,
    yaw: f32,
) -> MobRig {
    let root = commands
        .spawn((
            Transform::from_translation(pos)
                .with_rotation(Quat::from_rotation_y(yaw + std::f32::consts::PI)),
            Visibility::default(),
        ))
        .id();

    let mut legs = Vec::new();
    let mut wings = Vec::new();
    let mut parts = Vec::new();
    let cube = assets.cube.clone();

    match kind {
        MobKind::Zombie => {
            let body_m = assets.color_mat(materials, hex_rgb(0x3a7a3a));
            let head_m = assets.color_mat(materials, hex_rgb(0x4a8a4a));
            let limb_m = assets.color_mat(materials, hex_rgb(0x34345e));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.5, 0.68, 0.28], [0.0, 1.05, 0.0]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                FaceKey::Zombie,
                ([0.46, 0.46, 0.46], [0.0, 1.62, 0.0]),
                &mut parts,
            );
            // Outstretched zombie arms
            for sx in [-1.0_f32, 1.0] {
                let arm_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.34, 1.32, 0.05)
                            .with_rotation(Quat::from_rotation_x(-1.4)),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(arm_pivot);
                spawn_box_child(
                    commands,
                    arm_pivot,
                    &cube,
                    limb_m.clone(),
                    ([0.18, 0.62, 0.18], [0.0, -0.26, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
            }
            // Legs
            for sx in [-1.0_f32, 1.0] {
                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.13, 0.72, 0.0),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    limb_m.clone(),
                    ([0.2, 0.72, 0.2], [0.0, -0.36, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Chicken => {
            let body_m = assets.color_mat(materials, hex_rgb(0xf4f2ec));
            let head_m = assets.color_mat(materials, hex_rgb(0xf4f2ec));
            let wing_m = assets.color_mat(materials, hex_rgb(0xe6e3da));
            let leg_m = assets.color_mat(materials, hex_rgb(0xe5ad28));
            let beak_m = assets.color_mat(materials, hex_rgb(0xd99226));
            let comb_m = assets.color_mat(materials, hex_rgb(0xd62b2b));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.34, 0.28, 0.42], [0.0, 0.34, 0.0]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                wing_m.clone(),
                ([0.16, 0.14, 0.10], [0.0, 0.42, -0.24]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                FaceKey::Chicken,
                ([0.24, 0.26, 0.22], [0.0, 0.52, 0.22]),
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                beak_m,
                ([0.14, 0.08, 0.12], [0.0, 0.50, 0.38]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                comb_m.clone(),
                ([0.06, 0.10, 0.16], [0.0, 0.69, 0.22]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                comb_m,
                ([0.08, 0.09, 0.08], [0.0, 0.42, 0.34]),
                Quat::IDENTITY,
                &mut parts,
            );

            for sx in [-1.0_f32, 1.0] {
                let wing_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.17, 0.46, 0.0),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(wing_pivot);
                spawn_box_child(
                    commands,
                    wing_pivot,
                    &cube,
                    wing_m.clone(),
                    ([0.06, 0.20, 0.30], [sx * 0.03, -0.10, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                wings.push((wing_pivot, sx));

                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.09, 0.20, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.06, 0.20, 0.06], [0.0, -0.10, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.10, 0.03, 0.12], [0.0, -0.19, 0.02]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Duck => {
            let body_m = assets.color_mat(materials, hex_rgb(0x8a6445));
            let head_m = assets.color_mat(materials, hex_rgb(0x246b47));
            let wing_m = assets.color_mat(materials, hex_rgb(0x6f4e34));
            let leg_m = assets.color_mat(materials, hex_rgb(0xe37f24));
            let beak_m = assets.color_mat(materials, hex_rgb(0xe8aa25));
            let ring_m = assets.color_mat(materials, hex_rgb(0xf4f2ec));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.38, 0.27, 0.50], [0.0, 0.32, -0.02]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                wing_m.clone(),
                ([0.20, 0.12, 0.14], [0.0, 0.40, -0.30]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                ring_m,
                ([0.24, 0.07, 0.22], [0.0, 0.46, 0.20]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                FaceKey::Duck,
                ([0.25, 0.24, 0.24], [0.0, 0.57, 0.21]),
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                beak_m,
                ([0.19, 0.06, 0.18], [0.0, 0.53, 0.40]),
                Quat::IDENTITY,
                &mut parts,
            );

            for sx in [-1.0_f32, 1.0] {
                let wing_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.19, 0.43, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(wing_pivot);
                spawn_box_child(
                    commands,
                    wing_pivot,
                    &cube,
                    wing_m.clone(),
                    ([0.06, 0.19, 0.36], [sx * 0.03, -0.095, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                wings.push((wing_pivot, sx));

                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.11, 0.20, -0.03),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.07, 0.20, 0.07], [0.0, -0.10, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.12, 0.03, 0.15], [0.0, -0.19, 0.03]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Goose => {
            let body_m = assets.color_mat(materials, hex_rgb(0xfbfaf6));
            let head_m = assets.color_mat(materials, hex_rgb(0xfbfaf6));
            let wing_m = assets.color_mat(materials, hex_rgb(0xebe9e1));
            let leg_m = assets.color_mat(materials, hex_rgb(0xe8751a));
            let beak_m = assets.color_mat(materials, hex_rgb(0xf07f1c));
            let knob_m = assets.color_mat(materials, hex_rgb(0xd95614));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m.clone(),
                ([0.44, 0.34, 0.58], [0.0, 0.43, -0.02]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                wing_m.clone(),
                ([0.24, 0.15, 0.14], [0.0, 0.52, -0.35]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.16, 0.30, 0.16], [0.0, 0.68, 0.20]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                FaceKey::Goose,
                ([0.24, 0.22, 0.24], [0.0, 0.87, 0.23]),
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                beak_m,
                ([0.16, 0.08, 0.18], [0.0, 0.84, 0.42]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                knob_m,
                ([0.10, 0.09, 0.08], [0.0, 0.91, 0.36]),
                Quat::IDENTITY,
                &mut parts,
            );

            for sx in [-1.0_f32, 1.0] {
                let wing_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.22, 0.57, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(wing_pivot);
                spawn_box_child(
                    commands,
                    wing_pivot,
                    &cube,
                    wing_m.clone(),
                    ([0.07, 0.24, 0.42], [sx * 0.035, -0.12, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                wings.push((wing_pivot, sx));

                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.12, 0.28, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.08, 0.28, 0.08], [0.0, -0.14, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.14, 0.03, 0.17], [0.0, -0.27, 0.03]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Pig | MobKind::Sheep | MobKind::Cow => {
            let (body_hex, head_hex, leg_hex) = match kind {
                MobKind::Pig => (0xf0a5a2, 0xf0a5a2, 0xdb8f8c),
                MobKind::Sheep => (0xe8e8e8, 0xd6cfc4, 0xb0a89a),
                _ => (0x5b4436, 0x5b4436, 0x4a352a),
            };
            let body_m = assets.color_mat(materials, hex_rgb(body_hex));
            let head_m = assets.color_mat(materials, hex_rgb(head_hex));
            let leg_m = assets.color_mat(materials, hex_rgb(leg_hex));
            let is_pig = kind == MobKind::Pig;
            let leg_h = if is_pig { 0.34 } else { 0.5 };
            let body_y = leg_h + if is_pig { 0.24 } else { 0.3 };
            let body_h = if is_pig { 0.48 } else { 0.62 };
            let hs = if is_pig { 0.52 } else { 0.46 };

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.62, body_h, 0.98], [0.0, body_y, 0.0]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                FaceKey::from(kind),
                (
                    [hs, hs, hs],
                    [0.0, body_y + if is_pig { 0.06 } else { 0.22 }, 0.62],
                ),
                &mut parts,
            );
            for sx in [-1.0_f32, 1.0] {
                for sz in [-1.0_f32, 1.0] {
                    let leg_pivot = commands
                        .spawn((
                            Transform::from_xyz(sx * 0.2, leg_h, sz * 0.32),
                            Visibility::default(),
                        ))
                        .id();
                    commands.entity(root).add_child(leg_pivot);
                    spawn_box_child(
                        commands,
                        leg_pivot,
                        &cube,
                        leg_m.clone(),
                        ([0.18, leg_h, 0.18], [0.0, -leg_h * 0.5, 0.0]),
                        Quat::IDENTITY,
                        &mut parts,
                    );
                    legs.push(leg_pivot);
                }
            }
        }
    }

    MobRig {
        root,
        legs,
        wings,
        parts,
        flashing: false,
        flap_phase: 0.0,
    }
}

fn sync_mob_models(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<GameSession>,
    (mut assets, mut materials): (ResMut<EntityRenderAssets>, ResMut<Assets<StandardMaterial>>),
    mut store: ResMut<MobModelStore>,
    mut tf_q: Query<&mut Transform>,
    mut mat_q: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    if session.scene != SceneMode::Surface {
        for (_, rig) in store.rigs.drain() {
            commands.entity(rig.root).despawn_recursive();
        }
        return;
    }

    let dt = time.delta_secs().min(0.1);
    let mut alive_ids = HashSet::with_capacity(session.mobs.mobs.len());

    for m in &session.mobs.mobs {
        alive_ids.insert(m.id);
        let rig = store.rigs.entry(m.id).or_insert_with(|| {
            spawn_mob_rig(
                &mut commands,
                &mut assets,
                &mut materials,
                m.kind,
                Vec3::new(m.x, m.y, m.z),
                m.yaw,
            )
        });

        // Root transform (m.yaw faces -Z in simulation; model faces +Z, so add PI)
        if let Ok(mut tf) = tf_q.get_mut(rig.root) {
            tf.translation = Vec3::new(m.x, m.y, m.z);
            tf.rotation = Quat::from_rotation_y(m.yaw + std::f32::consts::PI);
        }

        // Leg walking animation
        let moving = m.vx.hypot(m.vz) > 0.2;
        let leg_count = rig.legs.len();
        for (i, &leg_e) in rig.legs.iter().enumerate() {
            if let Ok(mut tf) = tf_q.get_mut(leg_e) {
                let ph = if leg_count == 2 {
                    (i % 2) as f32 * std::f32::consts::PI
                } else if i == 0 || i == 3 {
                    0.0
                } else {
                    std::f32::consts::PI
                };
                let ang = if moving {
                    (m.walk_phase + ph).sin() * 0.55
                } else {
                    0.0
                };
                tf.rotation = Quat::from_rotation_x(ang);
            }
        }

        // Bird wing flapping animation
        if !rig.wings.is_empty() {
            let flap = if !m.on_ground || m.flee_timer > 0.0 {
                rig.flap_phase += dt * 18.0;
                0.35 + rig.flap_phase.sin().abs() * 0.75
            } else if moving {
                m.walk_phase.sin().abs() * 0.16
            } else {
                0.0
            };
            for &(wing_e, side) in &rig.wings {
                if let Ok(mut tf) = tf_q.get_mut(wing_e) {
                    tf.rotation = Quat::from_rotation_z(side * flap);
                }
            }
        }

        // Hurt red flash swap
        let want_flash = m.flash > 0.15;
        if want_flash != rig.flashing {
            rig.flashing = want_flash;
            for (pe, base_mat) in &rig.parts {
                if let Ok(mut mm) = mat_q.get_mut(*pe) {
                    mm.0 = if want_flash {
                        assets.hurt_mat.clone()
                    } else {
                        base_mat.clone()
                    };
                }
            }
        }
        let _ = mob_spec(m.kind);
    }

    // Despawn removed mobs
    let dead: Vec<u64> = store
        .rigs
        .keys()
        .copied()
        .filter(|id| !alive_ids.contains(id))
        .collect();
    for id in dead {
        if let Some(rig) = store.rigs.remove(&id) {
            commands.entity(rig.root).despawn_recursive();
        }
    }
}

// ============================================================
// Oak Boats
// ============================================================

#[derive(Resource, Default)]
struct BoatModelStore {
    rigs: Vec<BoatRig>,
}

struct BoatRig {
    root: Entity,
    oars: [Entity; 2],
    passenger: Option<PassengerRig>,
}

struct PassengerRig {
    who: Passenger,
    root: Entity,
    head: Option<Entity>,
}

fn boat_pose(boat: &Boat) -> Transform {
    Transform::from_xyz(boat.x, boat.y + 0.22, boat.z)
        .with_rotation(Quat::from_rotation_y(boat.yaw))
}

fn spawn_boat_mesh(
    commands: &mut Commands,
    assets: &EntityRenderAssets,
    pose: Transform,
    oar_poses: [Transform; 2],
) -> BoatRig {
    let material = MeshMaterial3d(assets.boat_material.clone());
    let root = commands
        .spawn((Mesh3d(assets.hull.clone()), material.clone(), pose))
        .id();
    let oars = std::array::from_fn(|i| {
        let oar = commands
            .spawn((
                Mesh3d(assets.oars[i].clone()),
                material.clone(),
                oar_poses[i],
            ))
            .id();
        commands.entity(root).add_child(oar);
        oar
    });
    BoatRig {
        root,
        oars,
        passenger: None,
    }
}

fn spawn_passenger(
    commands: &mut Commands,
    assets: &mut EntityRenderAssets,
    materials: &mut Assets<StandardMaterial>,
    passenger: Passenger,
) -> PassengerRig {
    let (root, head) = match passenger {
        Passenger::Companion => {
            let sailor = spawn_player_rig(commands, assets, materials, true);
            (sailor.root, Some(sailor.head))
        }
        Passenger::Animal { kind, .. } => {
            let pos = Vec3::new(0., 0.097, PASSENGER_Z);
            // Face the stern to leave the rower's shoulders clear.
            let rig = spawn_mob_rig(commands, assets, materials, kind, pos, std::f32::consts::PI);
            if !mob_spec(kind).bird {
                // A removable board widens the rear bench for four feet.
                let wood = assets.color_mat(materials, hex_rgb(0xad703e));
                spawn_box_child(
                    commands,
                    rig.root,
                    &assets.cube,
                    wood,
                    ([0.9, 0.065, 0.94], [0., -0.034, 0.]),
                    Quat::IDENTITY,
                    &mut Vec::new(),
                );
            }
            (rig.root, None)
        }
    };
    PassengerRig {
        who: passenger,
        root,
        head,
    }
}

fn sync_boat_models(
    mut commands: Commands,
    session: Res<GameSession>,
    (mut assets, mut materials): (ResMut<EntityRenderAssets>, ResMut<Assets<StandardMaterial>>),
    mut store: ResMut<BoatModelStore>,
    mut tf_q: Query<&mut Transform>,
) {
    let boats = if session.scene == SceneMode::Surface {
        session.boats.as_slice()
    } else {
        &[]
    };
    if store.rigs.len() > boats.len() {
        for rig in store.rigs.drain(boats.len()..) {
            commands.entity(rig.root).despawn_recursive();
        }
    }

    let idle = Rowing::default().oars();
    for (i, boat) in boats.iter().enumerate() {
        let pose = boat_pose(boat);
        let oars = if session.player.mounted_boat == Some(i) {
            session.rowing.oars()
        } else {
            idle
        };
        if let Some(rig) = store.rigs.get(i) {
            if let Ok(mut tf) = tf_q.get_mut(rig.root) {
                tf.set_if_neq(pose);
            }
            for (e, oar) in rig.oars.into_iter().zip(oars) {
                if let Ok(mut tf) = tf_q.get_mut(e) {
                    tf.set_if_neq(oar);
                }
            }
        } else {
            store
                .rigs
                .push(spawn_boat_mesh(&mut commands, &assets, pose, oars));
        }
        let rig = &mut store.rigs[i];
        if rig.passenger.as_ref().map(|p| p.who) != boat.passenger {
            if let Some(old) = rig.passenger.take() {
                commands.entity(old.root).despawn_recursive();
            }
            if let Some(who) = boat.passenger {
                let passenger = spawn_passenger(&mut commands, &mut assets, &mut materials, who);
                commands.entity(rig.root).add_child(passenger.root);
                rig.passenger = Some(passenger);
            }
        }
        if let Some(head) = rig.passenger.as_ref().and_then(|p| p.head) {
            if let Ok(mut tf) = tf_q.get_mut(head) {
                let t = session.simulation_seconds;
                tf.rotation = Quat::from_rotation_y(0.62 * (t * 0.76).sin() as f32)
                    * Quat::from_rotation_x(-0.08 + 0.06 * (t * 1.52).sin() as f32);
            }
        }
    }
}

// ============================================================
// Item Drops
// ============================================================

#[derive(Resource, Default)]
struct DropModelStore {
    entries: Vec<(Entity, u16)>,
}

#[allow(clippy::too_many_arguments)]
fn sync_drop_models(
    mut commands: Commands,
    session: Res<GameSession>,
    mut items: ResMut<ItemMeshes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mats: Res<VoxelMaterials>,
    mut store: ResMut<DropModelStore>,
    tools: Res<ToolModels>,
    mut models: Query<(
        &mut Transform,
        &mut Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    if session.scene != SceneMode::Surface {
        for (e, _) in store.entries.drain(..) {
            commands.entity(e).despawn_recursive();
        }
        return;
    }

    let mut appearance = |id| {
        if let Some(mesh) = tools.meshes.get(&id) {
            return (mesh.clone(), tools.material.clone());
        }
        let mesh = items.get(id, &mut meshes).unwrap_or_default();
        let material = if full_block(id) {
            &mats.dropped_block
        } else {
            &tools.material
        };
        (mesh, material.clone())
    };
    let want = session.drops.drops.len();
    while store.entries.len() < want {
        let idx = store.entries.len();
        let id = session.drops.drops[idx].id;
        let (mesh, mat) = appearance(id);
        let e = commands
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(mat),
                drop_pose(&session.drops.drops[idx], tools.meshes.contains_key(&id)),
            ))
            .id();
        store.entries.push((e, id));
    }
    while store.entries.len() > want {
        if let Some((e, _)) = store.entries.pop() {
            commands.entity(e).despawn_recursive();
        }
    }

    for (d, (e, cached_id)) in session.drops.drops.iter().zip(store.entries.iter_mut()) {
        if let Ok((mut tf, mut mesh, mut mat)) = models.get_mut(*e) {
            if *cached_id != d.id {
                *cached_id = d.id;
                (mesh.0, mat.0) = appearance(d.id);
                commands
                    .entity(*e)
                    .remove::<bevy::render::primitives::Aabb>();
            }
            *tf = drop_pose(d, tools.meshes.contains_key(&d.id));
        }
    }
}

fn drop_pose(d: &voxorb_core::drops::ItemDrop, tool: bool) -> Transform {
    let bob = (d.spin * 1.5).sin() * 0.06;
    let mut tf = Transform::from_xyz(d.x, d.y + 0.18 + bob, d.z)
        .with_rotation(Quat::from_rotation_y(d.spin));
    if tool {
        tf.rotate_local_z(-0.58);
        tf.translation -= tf.rotation * Vec3::Y * 0.046;
        tf.scale = Vec3::splat(0.86);
    } else if full_block(d.id) {
        tf.scale = Vec3::splat(0.28 / BLOCK_SIZE);
    } else {
        // Hand sprites are offset to meet the grip. Center them on the spin axis.
        tf.scale = Vec3::splat(0.36 / (16.0 * PIXEL_SIZE));
        tf.translation.y -= 2.5 * PIXEL_SIZE * tf.scale.y;
    }
    tf
}

// ============================================================
// Player model (also visible in first person while rowing)
// ============================================================

struct ArmRig {
    shoulder: Entity,
    elbow: Entity,
}

struct PlayerRig {
    root: Entity,
    head: Entity,
    arms: [ArmRig; 2],
    leg_l: Entity,
    leg_r: Entity,
    walk_phase: f32,
    held: Option<(Entity, u16)>,
}

#[derive(Resource, Default)]
struct PlayerModelStore {
    rig: Option<PlayerRig>,
}

fn spawn_player_rig(
    commands: &mut Commands,
    assets: &mut EntityRenderAssets,
    materials: &mut Assets<StandardMaterial>,
    companion: bool,
) -> PlayerRig {
    let skin_m = assets.color_mat(
        materials,
        hex_rgb(if companion { 0xb77951 } else { 0xc69c6d }),
    );
    let hair_m = assets.color_mat(materials, hex_rgb(0x3b2a1a));
    let shirt_m = assets.color_mat(
        materials,
        hex_rgb(if companion { 0x263d59 } else { 0x2e8b8b }),
    );
    let shirt_light_m = assets.color_mat(
        materials,
        hex_rgb(if companion { 0xf6e7bd } else { 0x3fa3a3 }),
    );
    let pants_m = assets.color_mat(materials, hex_rgb(0x3b4a8f));
    let pants_dark_m = assets.color_mat(materials, hex_rgb(0x333f7a));
    let shoe_m = assets.color_mat(materials, hex_rgb(0x2a2a2a));
    let cube = assets.cube.clone();

    let root = if companion {
        commands.spawn((
            Transform::from_xyz(0., SEAT.y, PASSENGER_Z),
            Visibility::Inherited,
        ))
    } else {
        commands.spawn((Transform::IDENTITY, Visibility::Hidden))
    }
    .id();
    let mut dummy = Vec::new();

    // Head (neck hinge at y=1.35, faces -Z)
    let head = commands
        .spawn((
            Transform::from_xyz(0.0, 1.35, 0.0)
                .with_rotation(Quat::from_rotation_y(if companion { -0.35 } else { 0. })),
            Visibility::default(),
        ))
        .id();
    commands.entity(root).add_child(head);
    spawn_head_with_face(
        commands,
        head,
        assets,
        skin_m.clone(),
        if companion {
            FaceKey::Companion
        } else {
            FaceKey::Player
        },
        ([0.45, 0.45, 0.45], [0.0, 0.225, 0.0]),
        &mut dummy,
    );
    // Hair cap on top/back
    spawn_box_child(
        commands,
        head,
        &cube,
        hair_m.clone(),
        ([0.46, 0.12, 0.46], [0.0, 0.40, 0.0]),
        Quat::IDENTITY,
        &mut dummy,
    );
    spawn_box_child(
        commands,
        head,
        &cube,
        hair_m,
        ([0.46, 0.34, 0.08], [0.0, 0.25, 0.20]),
        Quat::IDENTITY,
        &mut dummy,
    );

    if companion {
        // Straw hat with a red hatband and a sailor's neckerchief.
        for (parent, size, pos, color) in [
            (head, [0.64, 0.044, 0.64], [0., 0.39, 0.], 0xe7b862),
            (head, [0.49, 0.146, 0.5], [0., 0.472, 0.], 0xd59a4b),
            (head, [0.5, 0.047, 0.51], [0., 0.438, 0.], 0xa23627),
            (root, [0.475, 0.083, 0.277], [0., 1.316, 0.], 0xbd3d2d),
            (root, [0.10, 0.18, 0.059], [0.092, 1.20, -0.135], 0xc4462c),
            (root, [0.458, 0.075, 0.236], [0., 0.92, 0.], 0xf6e7bd),
            (root, [0.458, 0.075, 0.236], [0., 0.78, 0.], 0xf6e7bd),
        ] {
            let mat = assets.color_mat(materials, hex_rgb(color));
            spawn_box_child(
                commands,
                parent,
                &cube,
                mat,
                (size, pos),
                Quat::IDENTITY,
                &mut dummy,
            );
        }
    }
    // Torso + chest badge
    spawn_box_child(
        commands,
        root,
        &cube,
        shirt_m.clone(),
        ([0.45, 0.675, 0.225], [0.0, 1.0125, 0.0]),
        Quat::IDENTITY,
        &mut dummy,
    );
    spawn_box_child(
        commands,
        root,
        &cube,
        shirt_light_m,
        ([0.12, 0.12, 0.016], [0.0, 1.14, -0.118]),
        Quat::IDENTITY,
        &mut dummy,
    );

    // Arms
    let arms = SIDES.map(|side| {
        let arm = commands
            .spawn((
                Transform::from_xyz(side * 0.3375, 1.35, 0.0).with_rotation(if companion {
                    Quat::from_rotation_z(-side * 0.19) * Quat::from_rotation_x(0.31)
                } else {
                    Quat::IDENTITY
                }),
                Visibility::default(),
            ))
            .id();
        commands.entity(root).add_child(arm);
        spawn_box_child(
            commands,
            arm,
            &cube,
            shirt_m.clone(),
            ([0.225, UPPER_ARM, 0.225], [0.0, -UPPER_ARM * 0.5, 0.0]),
            Quat::IDENTITY,
            &mut dummy,
        );
        let elbow = commands
            .spawn((
                Transform::from_xyz(0., -UPPER_ARM, 0.)
                    .with_rotation(Quat::from_rotation_x(if companion { 0.34 } else { 0. })),
                Visibility::default(),
            ))
            .id();
        commands.entity(arm).add_child(elbow);
        spawn_box_child(
            commands,
            elbow,
            &cube,
            skin_m.clone(),
            ([0.215, 0.375, 0.215], [0.0, -UPPER_ARM * 0.5, 0.0]),
            Quat::IDENTITY,
            &mut dummy,
        );
        ArmRig {
            shoulder: arm,
            elbow,
        }
    });

    // Legs
    let mk_leg = |commands: &mut Commands,
                  side: f32,
                  p_mat: Handle<StandardMaterial>,
                  dummy: &mut Vec<_>|
     -> Entity {
        let leg = commands
            .spawn((
                Transform::from_xyz(side * 0.1125, 0.675, 0.0)
                    .with_rotation(Quat::from_rotation_x(if companion { 1.19 } else { 0. })),
                Visibility::default(),
            ))
            .id();
        commands.entity(root).add_child(leg);
        spawn_box_child(
            commands,
            leg,
            &cube,
            p_mat,
            ([0.22, 0.535, 0.22], [0.0, -0.2675, 0.0]),
            Quat::IDENTITY,
            dummy,
        );
        spawn_box_child(
            commands,
            leg,
            &cube,
            shoe_m.clone(),
            ([0.23, 0.14, 0.25], [0.0, -0.605, -0.012]),
            Quat::IDENTITY,
            dummy,
        );
        leg
    };
    let leg_l = mk_leg(commands, -1.0, pants_m, &mut dummy);
    let leg_r = mk_leg(commands, 1.0, pants_dark_m, &mut dummy);

    PlayerRig {
        root,
        head,
        arms,
        leg_l,
        leg_r,
        walk_phase: 0.0,
        held: None,
    }
}

fn sync_player_model(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<GameSession>,
    (mut assets, mut materials, tools): (
        ResMut<EntityRenderAssets>,
        ResMut<Assets<StandardMaterial>>,
        Res<ToolModels>,
    ),
    mut store: ResMut<PlayerModelStore>,
    mut tf_q: Query<&mut Transform>,
    mut vis_q: Query<&mut Visibility>,
) {
    let rig = store
        .rig
        .get_or_insert_with(|| spawn_player_rig(&mut commands, &mut assets, &mut materials, false));

    let p = &session.player;
    let boat = p.mounted_boat.and_then(|i| session.boats.get(i));
    let first = session.perspective == Perspective::First;
    let visible = session.scene == SceneMode::Surface
        && p.y < 191.0
        && (!first || boat.is_some())
        && p.mode != GameMode::Spectator
        && !p.in_shuttle();

    if let Ok(mut vis) = vis_q.get_mut(rig.root) {
        *vis = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if !visible {
        return;
    }

    if let Ok(mut vis) = vis_q.get_mut(rig.head) {
        *vis = if first {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
    let selected = p.inventory.slots[p.selected_slot]
        .as_ref()
        .map(|s| s.id)
        .filter(|id| boat.is_none() && tools.meshes.contains_key(id));
    if rig.held.map(|(_, id)| id) != selected {
        if let Some((entity, _)) = rig.held.take() {
            commands.entity(entity).despawn_recursive();
        }
        if let Some(id) = selected {
            let mut pose = Transform::from_xyz(0., -0.56, -0.06).with_scale(Vec3::splat(1.55));
            if voxorb_core::blocks::item_def(id).is_some_and(|def| def.bucket) {
                pose.rotation = Quat::from_rotation_x(-0.58);
                pose.translation -= pose.rotation * (pose.scale * crate::tools::BUCKET_GRIP);
            } else {
                pose.rotation = Quat::from_rotation_z(-0.42)
                    * Quat::from_rotation_x(-1.24)
                    * Quat::from_rotation_y(-0.54);
            }
            let entity = commands
                .spawn((
                    Mesh3d(tools.meshes[&id].clone()),
                    MeshMaterial3d(tools.material.clone()),
                    pose,
                ))
                .id();
            commands.entity(rig.arms[1].shoulder).add_child(entity);
            rig.held = Some((entity, id));
        }
    }
    if let Some(boat) = boat {
        // Keep the body on the bench while the camera and head can look around.
        if let Ok(mut tf) = tf_q.get_mut(rig.root) {
            *tf = boat_pose(boat) * Transform::from_translation(SEAT);
        }
        if let Ok(mut tf) = tf_q.get_mut(rig.head) {
            tf.rotation = Quat::from_rotation_y(1.25 * (p.yaw - boat.yaw).sin())
                * Quat::from_rotation_x(p.pitch.clamp(-1.15, 1.15));
        }
        for leg in [rig.leg_l, rig.leg_r] {
            if let Ok(mut tf) = tf_q.get_mut(leg) {
                tf.rotation = Quat::from_rotation_x(1.24);
            }
        }
        for ((arm, side), oar) in rig.arms.iter().zip(SIDES).zip(session.rowing.oars()) {
            if let Ok([mut shoulder, mut elbow]) = tf_q.get_many_mut([arm.shoulder, arm.elbow]) {
                (shoulder.rotation, elbow.rotation) =
                    arm_rotations(side, shoulder.translation, oar);
            }
        }
        return;
    }

    let dt = time.delta_secs().min(0.1);
    let speed = p.vx.hypot(p.vz);
    let moving = p.on_ground && !p.flying && speed > 0.4;
    if moving {
        rig.walk_phase += dt * (3.0 + speed * 1.8).min(10.0);
    }

    if let Ok(mut tf) = tf_q.get_mut(rig.root) {
        tf.translation = Vec3::new(p.x, p.y, p.z);
        tf.rotation = Quat::from_rotation_y(p.yaw);
    }
    if let Ok(mut tf) = tf_q.get_mut(rig.head) {
        tf.rotation = Quat::from_rotation_x(p.pitch.clamp(-1.15, 1.15));
    }

    let (leg_l, leg_r, arm_l, arm_r) = if moving {
        let amp = (0.25 + speed * 0.09).min(0.8);
        let s = rig.walk_phase.sin();
        (s * amp, -s * amp, -s * amp * 0.8, s * amp * 0.8)
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };

    if let Ok(mut tf) = tf_q.get_mut(rig.leg_l) {
        tf.rotation = Quat::from_rotation_x(leg_l);
    }
    if let Ok(mut tf) = tf_q.get_mut(rig.leg_r) {
        tf.rotation = Quat::from_rotation_x(leg_r);
    }
    let arm_r = if selected.is_some() {
        0.58 + arm_r * 0.35 - 0.48 * (p.swing_timer * std::f32::consts::PI).sin()
    } else {
        arm_r
    };
    for (arm, angle) in rig.arms.iter().zip([arm_l, arm_r]) {
        if let Ok([mut shoulder, mut elbow]) = tf_q.get_many_mut([arm.shoulder, arm.elbow]) {
            shoulder.rotation = Quat::from_rotation_x(angle);
            elbow.rotation = Quat::IDENTITY;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rowing::GRIP;
    use crate::{
        input_sim::InputSimPlugin,
        session_tests::Scratch,
        state::UiState,
        voxel_render::{sync_camera_and_lighting, MainCamera},
    };
    use bevy::{
        input::mouse::{MouseMotion, MouseWheel},
        render::view::RenderLayers,
        window::{WindowCloseRequested, WindowFocused},
    };
    use voxorb_core::{block_ids::item, blocks::ItemStack, boats::ROWER_EYE_Z};

    fn ocean_app(file: &Scratch) -> (App, Entity) {
        let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
        // Open ocean on the default seed. Cross a chunk boundary at uneven frame times.
        let (x, z) = (6536.5, -2679.5);
        for cz in [-168, -169] {
            game.world.ensure_chunk(408, cz);
        }
        let sea = game.world.terrain.config.sea_level as f32;
        let y = Boat::water_surface_at(&game.world, x, sea, z).unwrap();
        game.boats.push(Boat {
            x,
            y,
            z,
            yaw: 0.,
            speed: 0.,
            passenger: None,
        });
        game.player.yaw = 0.;
        game.player.mounted_boat = Some(0);
        game.player.inventory.slots[0] = Some(ItemStack::new(item::IRON_PICKAXE, 1, None));
        game.perspective = Perspective::ThirdBack;
        let mut app = App::new();
        app.add_plugins((EntityRenderPlugin, InputSimPlugin))
            .add_systems(Startup, crate::tools::setup)
            .add_systems(Update, sync_camera_and_lighting.in_set(crate::SceneSync))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<VoxelMaterials>()
            .init_resource::<ItemMeshes>()
            .init_resource::<AmbientLight>()
            .init_resource::<ClearColor>()
            .init_resource::<Time>()
            .init_resource::<UiState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_event::<MouseMotion>()
            .add_event::<MouseWheel>()
            .add_event::<WindowCloseRequested>()
            .add_event::<WindowFocused>()
            .insert_resource(game)
            .insert_resource(settings);
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                MainCamera::default(),
                DistanceFog::default(),
                RenderLayers::default(),
            ))
            .id();
        app.update();
        (app, camera)
    }

    #[test]
    fn ocean_boat_rider_and_camera_follow_the_same_frame() {
        let file = Scratch::new("rowing");
        let (mut app, camera) = ocean_app(&file);
        let z = app.world().resource::<GameSession>().boats[0].z;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        let mut previous = z;
        for ms in [13, 47].into_iter().cycle().take(120) {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(ms));
            app.update();
            let world = app.world();
            let boat = &world.resource::<BoatModelStore>().rigs[0];
            let player = world.resource::<PlayerModelStore>().rig.as_ref().unwrap();
            let pose = |entity| *world.get::<Transform>(entity).unwrap();
            let current = world.resource::<GameSession>().boats[0].z;
            assert!(current < previous);
            assert_eq!(
                pose(camera).translation.z - crate::rowing::CAMERA_DISTANCE as f32,
                current + ROWER_EYE_Z
            );
            assert_eq!(pose(boat.root).translation.z, current);
            assert_eq!(pose(player.root).translation.z, current + SEAT.z);
            for ((arm, oar), side) in player.arms.iter().zip(boat.oars).zip(SIDES) {
                let hand =
                    (pose(arm.shoulder) * pose(arm.elbow)).transform_point(Vec3::NEG_Y * UPPER_ARM);
                let grip = pose(oar).transform_point(Vec3::X * (-side * GRIP));
                assert!((SEAT + hand).distance(grip) < 1e-5);
            }
            previous = current;
        }
        assert!(previous < z - 15.);
    }

    #[test]
    fn passenger_rides_with_the_boat_and_persists_after_the_rower_leaves() {
        let file = Scratch::new("rear-seat");
        let (mut app, _) = ocean_app(&file);
        let toggle = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyP);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        };
        toggle(&mut app);
        assert_eq!(
            app.world().resource::<UiState>().modal,
            crate::state::ActiveModal::BoatPassenger
        );
        assert!(app.world_mut().resource_mut::<GameSession>().boats[0].invite());
        toggle(&mut app);
        let world = app.world();
        let rig = &world.resource::<BoatModelStore>().rigs[0];
        let passenger = rig.passenger.as_ref().unwrap().root;
        assert_eq!(world.get::<Parent>(passenger).unwrap().get(), rig.root);
        assert_eq!(
            world.get::<Transform>(passenger).unwrap().translation.z,
            PASSENGER_Z
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.world_mut().resource_mut::<GameSession>().manual_save = true;
        app.update();
        assert!(app
            .world()
            .resource::<GameSession>()
            .player
            .mounted_boat
            .is_none());
        let (restored, _) = GameSession::bootstrap(&file.options()).unwrap();
        assert_eq!(restored.boats[0].passenger, Some(Passenger::Companion));
        {
            let mut session = app.world_mut().resource_mut::<GameSession>();
            let s = &mut *session;
            assert!(s.boats[0].disembark(&s.world, &mut s.mobs));
            let b = &s.boats[0];
            let id = s.mobs.spawn_mob(MobKind::Goose, b.x + 2., b.y, b.z);
            assert!(s.boats[0].board_animal(&s.world, &mut s.mobs, id));
        }
        app.update();
        let world = app.world();
        assert!(world.get_entity(passenger).is_err());
        let rig = &world.resource::<BoatModelStore>().rigs[0];
        assert!(matches!(
            rig.passenger.as_ref().unwrap().who,
            Passenger::Animal {
                kind: MobKind::Goose,
                ..
            }
        ));
    }

    #[test]
    fn rowing_pauses_and_dismount_restores_the_held_tool() {
        let file = Scratch::new("rowing-pause");
        let (mut app, _) = ocean_app(&file);
        let oars = |world: &World| {
            world.resource::<BoatModelStore>().rigs[0]
                .oars
                .map(|e| *world.get::<Transform>(e).unwrap())
        };
        let idle = oars(app.world());
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(80));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyD);
        app.update();
        let turning = oars(app.world());
        assert_ne!(turning, idle);
        assert!(app
            .world()
            .resource::<PlayerModelStore>()
            .rig
            .as_ref()
            .unwrap()
            .held
            .is_none());
        app.world_mut().resource_mut::<UiState>().modal = crate::state::ActiveModal::Pause;
        app.update();
        assert_eq!(oars(app.world()), turning);
        app.world_mut().resource_mut::<UiState>().modal = crate::state::ActiveModal::None;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.update();
        assert_eq!(oars(app.world()), idle);
        let world = app.world();
        let player = world.resource::<PlayerModelStore>().rig.as_ref().unwrap();
        assert_eq!(player.held.unwrap().1, item::IRON_PICKAXE);
        for arm in &player.arms {
            assert_eq!(
                world.get::<Transform>(arm.elbow).unwrap().rotation,
                Quat::IDENTITY
            );
        }
    }
}
