use super::*;
use voxorb_core::{block_ids::block, blocks::ItemStack, player::RayHit};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_cave_torches() {
    let dir = output_directory();
    println!("Cave captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.player.x = 8.5;
    game.player.y = 30.;
    game.player.z = 12.5;
    game.player.yaw = 0.;
    game.player.pitch = 0.04;
    game.world.ensure_chunk(0, 0);
    // Enclose the camera in stone so neither sunlight nor nearby lava can
    // reach the ceiling. The torch is the only thing that changes.
    for x in 4..=12 {
        for z in 1..=14 {
            for y in 29..=35 {
                let shell = x == 4 || x == 12 || z == 1 || z == 14 || y == 29 || y == 35;
                game.world
                    .set_block(x, y, z, if shell { block::STONE } else { block::AIR }, 0);
            }
        }
    }
    app.add_systems(
        Last,
        |mut commands: Commands,
         mut frame: Local<u32>,
         out: Res<Output>,
         mut game: ResMut<GameSession>,
         mut settings: ResMut<GameSettings>,
         mut ui: ResMut<UiState>,
         mut exit: EventWriter<AppExit>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            game.simulation_seconds = 165.;
            let mut capture = |name: &str| {
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(out.0.join(format!("{name}.png"))));
            };
            match *frame {
                1 => {
                    game.player.inventory.slots[0] =
                        Some(ItemStack::new(block::TORCH.into(), 1, None));
                    settings.dynamic_lights = false;
                }
                75 => capture("dark"),
                80 => settings.dynamic_lights = true,
                90 => capture("held"),
                95 => {
                    settings.dynamic_lights = false;
                    game.player.inventory.slots[0] = None;
                    game.world.set_block(8, 30, 6, block::TORCH, 0);
                }
                110 => capture("standing"),
                115 => {
                    game.world.set_block(8, 30, 6, block::AIR, 0);
                    let hit = RayHit {
                        bx: 4,
                        by: 31,
                        bz: 6,
                        nx: 1,
                        ny: 0,
                        nz: 0,
                        block_id: block::STONE,
                    };
                    let game = &mut *game;
                    game.player.inventory.slots[0] =
                        Some(ItemStack::new(block::TORCH.into(), 1, None));
                    assert!(game.player.interact_or_place(&mut game.world, hit, false));
                    game.player.inventory.slots[0] = None;
                }
                130 => capture("wall"),
                135 => game.world.set_block(5, 31, 6, block::AIR, 0),
                150 => capture("removed"),
                160 => {
                    exit.send(AppExit::Success);
                }
                _ => {}
            }
        },
    );
    assert!(!app.run().is_error());

    let ceiling = |name: &str| {
        let img = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8();
        let mut rgb = [0.; 3];
        for y in 70..140 {
            for x in 440..840 {
                for (sum, value) in rgb.iter_mut().zip(img.get_pixel(x, y).0) {
                    *sum += value as f64 / (400. * 70.);
                }
            }
        }
        println!("{name} ceiling RGB {rgb:.1?}");
        rgb
    };
    let dark = ceiling("dark");
    assert!(dark[0] < 10., "test cave is not dark");
    for name in ["held", "standing", "wall"] {
        let [r, _, b] = ceiling(name);
        assert!(
            r > dark[0] + 42. && r > b + 15.,
            "missing warm light from {name}"
        );
    }
    assert!((ceiling("removed")[0] - dark[0]).abs() < 2.);
}
