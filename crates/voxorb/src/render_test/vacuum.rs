use super::*;
use crate::{distant::DistantTerrain, voxel_render::MainCamera};
use voxorb_core::planet_frame::SURFACE_DATUM;

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_vacuum_descent() {
    let dir = output_directory();
    println!("Vacuum captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let system = game.current_system.clone();
    let moon = system
        .moons
        .iter()
        .find(|b| b.name == "远潮 卫一")
        .unwrap()
        .clone();
    assert!(!moon.config.atmosphere.has_atmosphere);
    game.land_on_body(system, moon);
    game.player.set_mode(GameMode::Spectator);
    game.player.x = 8.5;
    game.player.z = 13.5;
    game.player.y = SURFACE_DATUM as f32 + 220.;
    game.player.yaw = 0.;
    game.player.pitch = -0.53;
    game.set_local_hour(14);
    let time = game.simulation_seconds;
    let poses = [
        ("220", 220., -0.53, 32),
        ("169", 169., -0.53, 32),
        ("138", 138., -0.53, 32),
        ("98", 98., -0.53, 32),
        ("down200", 200., -1.55, 32),
        ("down169", 169., -1.55, 32),
        ("short169", 169., -0.53, 12),
    ];
    let mut elapsed = 0;
    let mut ready = 0;
    app.add_systems(
        Last,
        move |mut commands: Commands,
              mut s: ResMut<GameSession>,
              mut ui: ResMut<UiState>,
              distant: Res<DistantTerrain>,
              out: Res<Output>,
              mut exit: EventWriter<AppExit>,
              mut settings: ResMut<GameSettings>,
              fog: Single<&DistanceFog, With<MainCamera>>| {
            ui.modal = ActiveModal::None;
            s.simulation_seconds = time;
            elapsed += 1;
            assert!(elapsed < 1000, "terrain did not settle");
            if elapsed < 80 || !distant.ready() {
                return;
            }
            assert_eq!(fog.color.alpha(), 0.);
            if let Some(&(name, height, pitch, far)) = poses.get(ready / 10) {
                s.player.y = SURFACE_DATUM as f32 + height;
                s.player.pitch = pitch;
                settings.distant_distance = far;
                if ready % 10 == 9 {
                    commands
                        .spawn(Screenshot::primary_window())
                        .observe(save_to_disk(out.0.join(format!("{name}.png"))));
                }
            } else if ready >= poses.len() * 10 + 10 {
                exit.send(AppExit::Success);
            }
            ready += 1;
        },
    );
    assert!(!app.run().is_error());

    // The old orbit overlay washed out almost every high-contrast edge
    // at 169 m. Check both bright tops and shadowed sides away from the sky.
    for name in ["169", "138", "down169", "short169"] {
        let image = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        let mut edges = 0;
        for y in 430..680 {
            for x in 400..880 {
                if image.get_pixel(x, y)[0].abs_diff(image.get_pixel(x + 1, y)[0]) > 52 {
                    edges += 1;
                }
            }
        }
        assert!(edges > 1500, "lost terrain contrast in {name}: {edges}");
        // At oblique angles the orbital surface must fill the space between
        // the loaded chunks and the limb, even with a short draw distance.
        if name != "down169" {
            assert!(image.get_pixel(640, 75)[0] < 40);
            assert!(image.get_pixel(640, 200)[0] > 60);
        }
    }
}
