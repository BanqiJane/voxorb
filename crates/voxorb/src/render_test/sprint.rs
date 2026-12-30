use super::*;
use crate::ui::wardrobe::styles;
use voxorb_core::block_ids::block;

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_sprint() {
    use crate::input_sim::step_simulation_and_interactions;
    use crate::voxel_render::MainCamera;
    use bevy::time::TimeUpdateStrategy;
    use voxorb_core::{
        perspective::Perspective,
        player::{Stance, WALK_SPEED},
    };
    let dir = output_directory();
    println!("Sprint captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1. / 60.),
    ));
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.set_local_hour(13);
    game.player.x -= 8.;
    game.player.z += 2.;
    game.player.y = game.player.y.ceil() + 3.;
    game.player.yaw = -std::f32::consts::FRAC_PI_2;
    game.player.pitch = -0.24;
    game.player.flying = false;
    game.player.selected_slot = 8;
    game.player.inventory.slots[8] = None;
    let (x, y, z) = (
        game.player.x.floor() as i32,
        game.player.y as i32,
        game.player.z.floor() as i32,
    );
    for i in x - 2..=x + 18 {
        for j in z - 5..=z + 5 {
            let (chunk, _, _) = voxorb_core::world::World::chunk_of(i, j);
            game.world.ensure_chunk(chunk.0, chunk.1);
            game.world.set_block(i, y - 1, j, block::GRASS, 0);
            for k in y..y + 4 {
                game.world.set_block(i, k, j, block::AIR, 0);
            }
        }
    }
    app.add_systems(
        Update,
        (|mut frame: Local<u32>,
          mut keys: ResMut<ButtonInput<KeyCode>>,
          mut ui: ResMut<UiState>,
          mut game: ResMut<GameSession>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            match *frame {
                61 | 71 => keys.press(KeyCode::KeyW),
                66 | 139 => keys.release(KeyCode::KeyW),
                160 => game.player.wardrobe.worn = styles()[4].1,
                182 => {
                    game.player.wardrobe.worn = default();
                    game.player.pitch = 0.;
                    game.perspective = Perspective::ThirdFront;
                }
                196 => keys.press(KeyCode::ShiftRight),
                215 => keys.press(KeyCode::ControlLeft),
                217 => keys.release(KeyCode::ShiftRight),
                239 => keys.press(KeyCode::KeyW),
                268 => keys.release(KeyCode::ControlLeft),
                269 => keys.release(KeyCode::KeyW),
                270 => game.perspective = Perspective::First,
                279 => keys.press(KeyCode::ControlRight),
                280 => keys.release(KeyCode::ControlRight),
                _ => {}
            }
        })
        .before(step_simulation_and_interactions),
    );
    // Inspect the articulated hips, knees and elbows from the same angle for each pose.
    app.add_systems(
        Update,
        (|game: Res<GameSession>, mut camera: Query<&mut Transform, With<MainCamera>>| {
            if game.perspective == Perspective::ThirdFront {
                let p = &game.player;
                let focus = Vec3::new(p.x, p.y + 0.82, p.z);
                *camera.single_mut() =
                    Transform::from_translation(focus + Vec3::new(1.55, 0.36, 2.15))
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
         camera: Query<&Transform, With<MainCamera>>,
         mut exit: EventWriter<AppExit>| {
            *frame += 1;
            let p = &game.player;
            let name = match *frame {
                55 => "idle".to_owned(),
                64 | 140 => {
                    assert!(!p.sprinting);
                    return;
                }
                100 | 106 | 112 | 118 => {
                    assert!(p.sprinting && p.vx > WALK_SPEED);
                    format!("run-{frame:03}", frame = *frame)
                }
                175 => "uniform-sleeve".to_owned(),
                192 => "standing".to_owned(),
                210 => {
                    assert_eq!(p.stance, Stance::Crouching);
                    "crouching".to_owned()
                }
                235 => {
                    assert_eq!(p.stance, Stance::Prone);
                    "prone".to_owned()
                }
                251 | 265 => {
                    assert_eq!(p.stance, Stance::Prone);
                    assert!(!p.sprinting && p.vx > 1.);
                    format!("crawl-{}", *frame)
                }
                276 => {
                    assert_eq!(camera.single().translation.to_array(), p.eye_pos());
                    assert!(p.eye_pos()[1] < p.y + 0.6);
                    "prone-view".to_owned()
                }
                302 => {
                    assert_eq!(p.stance, Stance::Standing);
                    assert_eq!(camera.single().translation.to_array(), p.eye_pos());
                    assert!(p.eye_pos()[1] > p.y + 1.6);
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
    // Track the upper edge of the turquoise sleeve, independent of terrain scrolling.
    let sleeve = |name: &str| {
        let shot = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        (380..760).find(|&y| {
            (810..1280)
                .filter(|&x| {
                    let [r, g, b] = shot.get_pixel(x, y).0;
                    g > 85 && g.abs_diff(b) < 35 && b.saturating_sub(r) > 50
                })
                .count()
                > 30
        })
    };
    assert!(sleeve("idle").is_some());
    let heights =
        [100, 106, 112, 118].map(|i| sleeve(&format!("run-{i}")).expect("missing sleeve"));
    assert!(
        heights.iter().max().unwrap() - heights.iter().min().unwrap() > 50,
        "{heights:?}"
    );
    assert!(sleeve("uniform-sleeve").is_none());
}
