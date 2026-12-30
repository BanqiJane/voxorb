//! Fixed-seed reef, real controls and a small group staged for the camera.
use super::*;
use bevy::time::TimeUpdateStrategy;
use voxorb_core::{
    block_ids::block,
    mobs::{FishSpecies, Mob, MobKind},
    perspective::Perspective,
    player::SwimMode,
};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_swamp() {
    let dir = output_directory();
    println!("Swamp captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.spawn_passive = false;
    settings.fov_deg = 45.;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.set_local_hour(13);
    game.player.set_mode(GameMode::Spectator);
    (game.player.x, game.player.y, game.player.z) = (601.5, 111., 674.);
    for cx in 36..=38 {
        for cz in 41..=43 {
            game.world.ensure_chunk(cx, cz);
        }
    }
    assert_eq!(game.world.get_block_raw(602, 111, 671), block::LOTUS_LEAF);
    assert_eq!(game.world.get_block_raw(602, 111, 672), block::LOTUS_FLOWER);
    app.add_systems(
        Update,
        (|mut game: ResMut<GameSession>, mut ui: ResMut<UiState>| {
            ui.modal = ActiveModal::None;
            // The pond and lotus are generated. Keep the animals in frame.
            game.mobs.mobs = [
                (MobKind::Frog, 602.45, 110.91, 671.48, 2.55),
                (MobKind::Frog, 600.53, 110.73, 672.45, -2.55),
                (MobKind::Tadpole, 601.37, 110.68, 672.34, 2.13),
                (MobKind::Tadpole, 601.07, 110.59, 672.03, -2.16),
                (MobKind::Tadpole, 601.75, 110.65, 671.96, 1.21),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (kind, x, y, z, yaw))| {
                let mut m = Mob::new(i as u64 + 500, kind, x, y, z, yaw);
                m.walk_phase = game.simulation_seconds as f32 * 5.;
                m
            })
            .collect();
        })
        .after(crate::input_sim::step_simulation_and_interactions)
        .before(crate::SceneSync),
    );
    app.add_systems(
        Update,
        (|mut frame: Local<u32>,
          mut views: Query<&mut Transform, With<crate::voxel_render::MainCamera>>| {
            *frame += 1;
            let (eye, target) = if *frame < 90 {
                (
                    Vec3::new(601.05, 112.76, 674.74),
                    Vec3::new(601.48, 110.94, 672.1),
                )
            } else {
                (
                    Vec3::new(600.62, 112.25, 673.14),
                    Vec3::new(602.09, 110.97, 671.89),
                )
            };
            *views.single_mut() = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        })
        .after(crate::SceneSync),
    );
    app.add_systems(
        Last,
        |mut frame: Local<u32>,
         mut commands: Commands,
         out: Res<Output>,
         mut exit: EventWriter<AppExit>| {
            *frame += 1;
            let name = match *frame {
                80 => "pond",
                115 => "frog",
                129 => {
                    exit.send(AppExit::Success);
                    return;
                }
                _ => return,
            };
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(out.0.join(format!("{name}.png"))));
        },
    );
    assert!(!app.run().is_error());
    for name in ["pond", "frog"] {
        let shot = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        let petals = shot
            .pixels()
            .filter(|p| p[0] > 180 && p[1] < 160 && p[2] > 95)
            .count();
        assert!(petals > 150, "no lotus petals in {name}");
    }
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_aquatic() {
    let dir = output_directory();
    println!("Aquatic captures: {}", dir.display());
    let mut app = desktop_app(&dir);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1. / 60.),
    ));
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.show_minimap = false;
    settings.spawn_passive = false;
    settings.fov_deg = 54.;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.mobs.mobs.clear();
    game.player.set_mode(GameMode::Survival);
    game.player.flying = false;
    game.player.x = -300.5;
    game.player.y = 103.45;
    game.player.z = -720.5;
    game.player.yaw = 0.;
    game.player.pitch = -0.10;
    game.player.selected_slot = 8;
    game.player.inventory.slots[8] = None;
    game.set_local_hour(13);
    game.perspective = Perspective::ThirdFront;
    for cx in -20..=-18 {
        for cz in -47..=-45 {
            game.world.ensure_chunk(cx, cz);
        }
    }
    app.add_systems(
        Update,
        (|mut frame: Local<u32>,
          mut ui: ResMut<UiState>,
          mut keys: ResMut<ButtonInput<KeyCode>>,
          mut game: ResMut<GameSession>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            match *frame {
                25 => keys.press(KeyCode::KeyW),
                61 => keys.press(KeyCode::ShiftLeft),
                120 => {
                    keys.release(KeyCode::ShiftLeft);
                    keys.release(KeyCode::KeyW);
                }
                124 => {
                    game.perspective = Perspective::First;
                    game.player.x = -298.5;
                    game.player.z = -725.5;
                    game.player.y = 96.5;
                    game.player.pitch = -0.18;
                    game.player.vz = 0.;
                    game.player.vy = 0.;
                    game.player.air = 9.6;
                }
                156 => game.player.air = 2.1,
                182 => {
                    game.player.x = 192.5;
                    game.player.y = 103.45;
                    game.player.z = 0.5;
                    game.player.pitch = -0.37;
                    game.player.air = game.player.air_max;
                    game.mobs.mobs.clear();
                    for cx in 11..=13 {
                        for cz in -1..=1 {
                            game.world.ensure_chunk(cx, cz);
                        }
                    }
                    // Point at a naturally generated rosette from above the river.
                    let (x, z) = (-12_i32..=12)
                        .flat_map(|dx| (-12_i32..=12).map(move |dz| (dx, dz)))
                        .filter(|&(dx, dz)| {
                            game.world.get_block_raw(192 + dx, 105, dz) == block::WATER_HYACINTH
                        })
                        .min_by_key(|&(dx, dz)| (dx * dx + dz * dz - 16).abs())
                        .expect("floating plants missing from the river");
                    game.player.yaw = (-(x as f32)).atan2(-(z as f32));
                    game.player.set_mode(GameMode::Creative);
                    game.player.flying = true;
                    game.player.y = 105.;
                    let s = &mut *game;
                    s.mobs.spawn_passive = true;
                    s.mobs.initial_spawn(&s.world, s.player.x, s.player.z);
                }
                228 => {
                    game.player.flying = false;
                    game.player.set_mode(GameMode::Survival);
                    let fish = game
                        .mobs
                        .mobs
                        .iter()
                        .find(|m| matches!(m.kind, MobKind::Fish(_)))
                        .unwrap();
                    let dx = fish.x - game.player.x;
                    let dz = fish.z - game.player.z;
                    let y = fish.y;
                    game.player.y = y - 1.45;
                    game.player.pitch = -0.04;
                    game.player.yaw = (-dx).atan2(-dz);
                }
                248 => {
                    // The same midday sun over an unmodified deep trench.
                    let (x, z) = (15_200, 12_800);
                    let col = game.world.terrain.column_at(x, z);
                    assert!(col.under_water_depth >= 85);
                    game.mobs.mobs.clear();
                    game.mobs.spawn_passive = false;
                    game.player.set_mode(GameMode::Creative);
                    game.player.flying = true;
                    game.player.x = x as f32 + 0.5;
                    game.player.y = col.height as f32 + 2.2;
                    game.player.z = z as f32 + 0.5;
                    game.player.yaw = 0.;
                    game.player.pitch = -0.35;
                    game.player.vy = 0.;
                    game.set_local_hour(13);
                    for cx in x / 16 - 1..=x / 16 + 1 {
                        for cz in z / 16 - 1..=z / 16 + 1 {
                            game.world.ensure_chunk(cx, cz);
                        }
                    }
                }
                309 => {
                    game.player.inventory.slots[8] = Some(voxorb_core::blocks::ItemStack::new(
                        block::TORCH as u16,
                        1,
                        None,
                    ));
                }
                _ => {}
            }
        })
        .before(crate::input_sim::step_simulation_and_interactions),
    );
    app.add_systems(
        Update,
        (|mut game: ResMut<GameSession>| {
            if game.perspective == Perspective::First && game.player.x < 0. {
                let p = game.player.eye_pos();
                game.mobs.mobs = [
                    (
                        MobKind::Fish(FishSpecies::Clownfish),
                        -0.7,
                        -0.48,
                        -2.1,
                        -1.9,
                    ),
                    (MobKind::Fish(FishSpecies::Tang), 0.5, -0.68, -2.7, 1.6),
                    (MobKind::SeaTurtle, 1.38, -0.21, -3.25, 1.9),
                    (MobKind::Squid, -1.58, -0.18, -3.04, -1.55),
                    (MobKind::Dolphin, -0.35, 0.04, -6., -1.6),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (k, x, y, z, yaw))| {
                    let mut m = Mob::new(400 + i as u64, k, p[0] + x, p[1] + y, p[2] + z, yaw);
                    m.walk_phase = game.simulation_seconds as f32 * 3.;
                    m
                })
                .collect();
            }
        })
        .after(crate::input_sim::step_simulation_and_interactions)
        .before(crate::SceneSync),
    );
    app.add_systems(
        Update,
        (|game: Res<GameSession>,
          mut view: Query<&mut Transform, With<crate::voxel_render::MainCamera>>| {
            if game.perspective == Perspective::ThirdFront {
                let p = &game.player;
                let focus = Vec3::new(p.x, p.y + 1.33, p.z);
                *view.single_mut() =
                    Transform::from_translation(focus + Vec3::new(2.2, 0.68, -1.2))
                        .looking_at(focus, Vec3::Y);
            }
        })
        .after(crate::SceneSync),
    );
    app.add_systems(
        Last,
        |mut frame: Local<u32>,
         mut commands: Commands,
         out: Res<Output>,
         game: Res<GameSession>,
         mut exit: EventWriter<AppExit>| {
            *frame += 1;
            let name = match *frame {
                55 => {
                    assert_eq!(game.player.swim_mode(), Some(SwimMode::Surface));
                    "surface"
                }
                109 => {
                    assert_eq!(game.player.swim_mode(), Some(SwimMode::Dive));
                    "dive"
                }
                150 => "reef",
                172 => "low-air",
                220 => "river",
                238 => "river-fish",
                303 => {
                    assert!(game.player.eye_in_water);
                    "trench"
                }
                333 => "trench-light",
                350 => {
                    exit.send(AppExit::Success);
                    return;
                }
                _ => return,
            };
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(out.0.join(format!("{name}.png"))));
        },
    );
    assert!(!app.run().is_error());
    for name in ["surface", "dive", "reef", "low-air", "river", "river-fish"] {
        assert!(dir.join(format!("{name}.png")).is_file());
    }

    // Verify the HUD in the actual composited frame, including the warning colour.
    let count = |name: &str, warning: bool| {
        let shot = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        let mut n = 0;
        for y in 653..671 {
            for x in 728..892 {
                let [r, g, b] = shot.get_pixel(x, y).0;
                if if warning {
                    r > 155 && g < 140 && b < 140
                } else {
                    b > 185 && g > 140 && r < 170
                } {
                    n += 1;
                }
            }
        }
        n
    };
    assert!(count("reef", false) > 200);
    assert!(count("low-air", true) > 60);
    assert_eq!(count("surface", false), 0);

    let brightness = |name: &str| {
        let shot = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        let mut total = 0u64;
        for y in 400..600 {
            for x in 380..900 {
                total += u64::from(shot.get_pixel(x, y)[1]);
            }
        }
        total
    };
    let trench = brightness("trench");
    assert!(trench < brightness("reef") / 2);
    assert!(trench < brightness("trench-light"));
}
