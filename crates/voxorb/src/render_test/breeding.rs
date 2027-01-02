//! Exercise feeding, courtship, birth and the transition to cooldown in-game.
use super::*;
use bevy::time::TimeUpdateStrategy;
use voxorb_core::{
    block_ids::block,
    mobs::{FeedResult, MobKind},
};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_breeding() {
    let dir = output_directory();
    println!("Breeding captures: {}", dir.display());
    let mut app = desktop_app(&dir);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1. / 30.),
    ));
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.show_minimap = false;
    settings.spawn_passive = false;
    settings.fov_deg = 49.;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.set_local_hour(10);
    game.player.set_mode(GameMode::Survival);
    (game.player.x, game.player.y, game.player.z) = (8.5, 156., 13.);
    game.player.yaw = 0.;
    game.player.pitch = -0.25;
    game.player.inventory.clear();
    game.player.selected_slot = 0;
    game.player.inventory.add(block::TALL_GRASS.into(), 4, None);
    game.world.ensure_chunk(0, 0);
    for x in 0..16 {
        for z in 0..16 {
            game.world.set_block(x, 155, z, block::GRASS, 0);
        }
    }
    game.mobs.mobs.clear();
    for x in [7.3, 9.7] {
        game.mobs.spawn_mob(MobKind::Sheep, x, 156., 8.5);
        game.mobs.mobs.last_mut().unwrap().ai_timer = 100.;
    }
    app.add_systems(
        Last,
        |mut frame: Local<u32>,
         mut commands: Commands,
         out: Res<Output>,
         mut game: ResMut<GameSession>,
         mut ui: ResMut<UiState>,
         mut exit: EventWriter<AppExit>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            let s = &mut *game;
            let name = match *frame {
                30 | 70 => {
                    s.player.yaw = if *frame == 30 { 0.26 } else { 0. };
                    let m = &s.mobs.mobs[usize::from(*frame == 70)];
                    let eye = s.player.eye_pos();
                    let dir = (Vec3::new(m.x, m.y + 0.65, m.z) - Vec3::from_array(eye)).normalize();
                    assert_eq!(
                        s.mobs
                            .try_feed(&s.world, &mut s.player, eye, dir.to_array()),
                        Some(FeedResult::Fed)
                    );
                    return;
                }
                44 => "fed",
                63 => "waiting",
                125 => {
                    assert!(s.mobs.mobs.iter().all(|m| m.breeding.paired()));
                    "breeding"
                }
                172 => {
                    assert_eq!(s.mobs.mobs.len(), 3);
                    assert!(s.mobs.mobs[2].is_juvenile());
                    assert!(s.mobs.mobs[..2].iter().all(|m| m.breeding.cooldown > 299.));
                    "newborn"
                }
                190 => {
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
    let red = |name: &str| {
        let frame = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        frame
            .enumerate_pixels()
            .filter(|(x, y, p)| {
                (230..1050).contains(x) && *y < 380 && p[0] > 160 && p[1] < 105 && p[2] < 150
            })
            .count()
    };
    assert!(red("fed") > red("waiting") + 100);
    assert!(red("waiting") > red("newborn") + 100);
    assert!(red("breeding") > red("waiting") + 300);
}
