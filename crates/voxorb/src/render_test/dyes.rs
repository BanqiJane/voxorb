//! Inspect the material palette, the held pane and the dye recipe book together.
use super::*;
use voxorb_core::{
    block_ids::{block, item},
    crafting::RECIPE_CATEGORIES,
    dyes::{Dye, FLOWERS},
};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_flower_fields() {
    let dir = output_directory();
    println!("Meadow captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.render_distance = 4;
    settings.fov_deg = 57.;
    settings.spawn_passive = false;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let landing = game
        .world
        .teleport_to_region(8., 8., "花海", false)
        .unwrap();
    let (x, y, z) = landing.position;
    game.player.set_mode(GameMode::Spectator);
    (game.player.x, game.player.y, game.player.z) = (x, y, z);
    game.set_local_hour(10);
    game.weather_mode = crate::weather::WeatherMode::Clear;
    app.add_systems(
        Last,
        move |mut frame: Local<u32>,
              mut commands: Commands,
              out: Res<Output>,
              mut game: ResMut<GameSession>,
              mut ui: ResMut<UiState>,
              mut exit: EventWriter<AppExit>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            let (height, yaw, pitch) = match *frame {
                0..=100 => (0., 0.45, -0.29),
                101..=126 => (2.75, 2.7, -0.29),
                127..=155 => (14., 2.72, -0.60),
                _ => (0.45, 2.18, -0.19),
            };
            game.player.y = y + height;
            game.player.yaw = yaw;
            game.player.pitch = pitch;
            let name = match *frame {
                98 => "flowers",
                124 => "hill",
                153 => "meadow",
                180 => "field",
                192 => {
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
    let image = image::open(dir.join("flowers.png")).unwrap().into_rgb8();
    let blooms = image
        .pixels()
        .filter(|p| p[0].max(p[2]).saturating_sub(p[1]) > 55)
        .count();
    assert!(
        blooms > 3000,
        "meadow missing colorful blooms ({blooms} pixels)"
    );
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_dyes() {
    use Dye::*;
    let dir = output_directory();
    println!("Dye captures: {}", dir.display());
    let mut app = desktop_app(&dir);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.show_minimap = false;
    settings.fov_deg = 48.;
    // Light the front of the samples instead of looking at their shaded backs.
    app.add_systems(
        Update,
        (|mut game: ResMut<GameSession>| {
            game.sun_dir = voxorb_core::eclipse::Vec3d::new(-0.4, 0.82, 0.42).normalize();
        })
        .after(crate::input_sim::step_simulation_and_interactions)
        .before(crate::SceneSync),
    );
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.set_local_hour(12);
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.player.set_mode(GameMode::Spectator);
    (game.player.x, game.player.y, game.player.z) = (8., 152., 17.);
    game.player.yaw = 0.;
    game.player.pitch = -0.095;
    for cx in -1..=1 {
        for cz in 0..=1 {
            game.world.ensure_chunk(cx, cz);
        }
    }
    let colors = [
        Brown, Red, Orange, Yellow, Lime, Green, Cyan, LightBlue, Blue, Purple, Magenta, Pink,
        White, LightGray, Gray, Black,
    ];
    for x in -6..22 {
        for z in 1..=17 {
            game.world.set_block(x, 150, z, block::GRASS, 0);
        }
        if (-1..=16).contains(&x) {
            game.world.set_block(x, 155, 3, block::LIMESTONE, 0);
            for y in 151..155 {
                let id = match colors.get(x as usize) {
                    None => block::LIMESTONE,
                    Some(dye) if y <= 152 => dye.cement(),
                    Some(dye) => dye.glass(),
                };
                game.world.set_block(x, y, 3, id, 0);
            }
        }
    }
    // Wet only the bottom row, then drain the water before taking the picture.
    for (x, dye) in colors.into_iter().enumerate() {
        let x = x as i32;
        game.world.set_block(x, 151, 4, block::WATER, 0);
        game.world.set_block(x, 151, 4, block::AIR, 0);
        assert_eq!(game.world.get_block_raw(x, 151, 3), dye.concrete());
        assert_eq!(game.world.get_block_raw(x, 152, 3), dye.cement());
    }
    for (i, (id, _, _)) in FLOWERS.into_iter().enumerate() {
        game.world.set_block(i as i32 + 2, 151, 7, id, 0);
    }
    let inv = &mut game.player.inventory;
    inv.clear();
    inv.add(Cyan.glass().into(), 8, None);
    for id in [
        block::LIMESTONE,
        block::CLAY,
        block::CEMENT,
        block::GLASS,
        block::CACTUS,
    ] {
        inv.add(id.into(), 8, None);
    }
    inv.add(item::INK_SAC, 2, None);
    for (id, _, _) in FLOWERS {
        inv.add(id.into(), 1, None);
    }
    for dye in colors {
        inv.add(dye.item(), 2, None);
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
            ui.modal = if *frame < 150 {
                ActiveModal::None
            } else {
                ActiveModal::Inventory {
                    station: voxorb_core::crafting::Station::Pocket,
                }
            };
            let name = match *frame {
                72 => "palette",
                74 => {
                    game.player.set_mode(GameMode::Creative);
                    game.player.selected_slot = 0;
                    return;
                }
                145 => "glass",
                150 => {
                    ui.show_item_library = false;
                    ui.recipe_category =
                        RECIPE_CATEGORIES.iter().position(|&s| s == "染色").unwrap();
                    return;
                }
                166 => "recipes",
                180 => {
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
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    // Both red blocks, the pane above the wrist, and the red powder in
    // the bag should each be visible in their respective part of the frame.
    let palette = read("palette");
    let glass = read("glass");
    let recipes = read("recipes");
    let red = |image: &image::RgbImage, x, y, w, h| {
        image::imageops::crop_imm(image, x, y, w, h)
            .to_image()
            .pixels()
            .filter(|p| p[0].saturating_sub(p[1]) > 80)
            .count()
    };
    assert!(red(&palette, 190, 347, 50, 48) > 1000);
    assert!(red(&palette, 190, 413, 50, 48) > 1000);
    assert!(red(&recipes, 280, 390, 390, 125) > 300);
    let tinted = (485..560)
        .flat_map(|y| (890..1040).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let bg = palette.get_pixel(x, y);
            let held = glass.get_pixel(x, y);
            bg[1] > 170 && bg[0].saturating_sub(held[0]) > 15 && held[0] > 90 && held[1] > 150
        })
        .count();
    assert!(
        tinted > 900,
        "missing transparent held pane ({tinted} pixels)"
    );
}
