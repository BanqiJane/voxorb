//! Exercise the machine windows, hand model and wool change in an isolated scene.
use super::*;
use voxorb_core::{
    block_ids::{block, item},
    blocks::ItemStack,
    crafting::Station,
    mobs::MobKind,
};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_stations() {
    let dir = output_directory();
    println!("Station captures: {}", dir.display());
    let mut app = desktop_app(&dir);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.show_minimap = false;
    settings.spawn_passive = false;
    settings.fov_deg = 50.;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.set_local_hour(10);
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.player.set_mode(GameMode::Survival);
    (game.player.x, game.player.y, game.player.z) = (8.5, 156., 11.5);
    game.player.yaw = 0.;
    game.player.pitch = -0.24;
    game.world.ensure_chunk(0, 0);
    for x in 0..16 {
        for z in 0..16 {
            game.world.set_block(x, 155, z, block::GRASS, 0);
        }
    }
    game.world.set_block(10, 156, 7, block::CUTTER, 0);
    game.world.set_block(6, 156, 7, block::CROP_MILL, 0);
    game.player.inventory.clear();
    game.player.selected_slot = 0;
    for id in [
        item::SHEARS,
        item::FLINT_PICKAXE,
        item::FLINT_AXE,
        item::RAW_IRON,
        item::RAW_GOLD,
        item::RAW_COPPER,
        item::RAW_ALUMINUM,
        block::CUTTER.into(),
        block::CROP_MILL.into(),
    ] {
        game.player.inventory.add(id, 1, None);
    }
    for id in [
        block::LOG,
        block::TALL_GRASS,
        block::FERN,
        block::LEAVES,
        block::STONE,
        block::COBBLE,
        block::PLANKS,
    ] {
        game.player.inventory.add(id.into(), 12, None);
    }
    game.mobs.mobs.clear();
    game.mobs.spawn_mob(MobKind::Sheep, 8.5, 156., 8.);
    game.mobs.spawn_mob(MobKind::Sheep, 9.25, 156., 9.15);
    let lamb = &mut game.mobs.mobs[1];
    lamb.make_juvenile(0.);
    lamb.yaw = 2.65;
    lamb.ai_timer = 100.;
    game.player.inventory.slots.swap(0, 10); // Hold the tall grass for the feeding prompt.
    game.player.yaw = -0.31;
    game.player.pitch = -0.465;
    app.add_systems(
        Last,
        |mut frame: Local<u32>,
         mut commands: Commands,
         out: Res<Output>,
         mut game: ResMut<GameSession>,
         mut ui: ResMut<UiState>,
         mut exit: EventWriter<AppExit>| {
            *frame += 1;
            let sheep = &mut game.mobs.mobs[0];
            sheep.ai_timer = 100.;
            sheep.yaw = 2.36;
            ui.modal = match *frame {
                0..=110 => ActiveModal::None,
                111..=140 => ActiveModal::Inventory {
                    station: Station::Cutter,
                },
                141..=170 => ActiveModal::Inventory {
                    station: Station::Mill,
                },
                171..=200 => ActiveModal::Inventory {
                    station: Station::Pocket,
                },
                _ => ActiveModal::Inventory {
                    station: Station::Workbench,
                },
            };
            ui.show_item_library = false;
            let name = match *frame {
                42 => "feeding",
                46 => {
                    game.mobs.mobs.pop();
                    game.player.inventory.slots.swap(0, 10);
                    game.player.yaw = 0.;
                    game.player.pitch = -0.24;
                    return;
                }
                72 => "wool",
                74 => {
                    let eye = game.player.eye_pos();
                    assert!(crate::input_sim::shear_sheep(
                        &mut game,
                        eye,
                        [0., -0.2377, -0.9713]
                    ));
                    return;
                }
                108 => "shorn",
                112 => {
                    ui.craft_grid[0] = Some(ItemStack::new(block::STONE.into(), 1, None));
                    return;
                }
                137 => "cutter",
                142 => {
                    ui.craft_grid[0] = Some(ItemStack::new(block::LEAVES.into(), 1, None));
                    return;
                }
                165 => "mill",
                171 => {
                    ui.craft_grid = Default::default();
                    ui.craft_grid[0] = Some(ItemStack::new(item::FLINT_AXE, 1, Some(20)));
                    ui.craft_grid[1] = Some(ItemStack::new(block::BIRCH_LOG.into(), 3, None));
                    return;
                }
                195 => "split",
                201 => {
                    ui.craft_grid = Default::default();
                    ui.craft_grid[1] = Some(ItemStack::new(item::IRON_INGOT, 1, None));
                    ui.craft_grid[3..6].fill(Some(ItemStack::new(block::STONE.into(), 1, None)));
                    return;
                }
                224 => "bench",
                240 => {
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
    for (a, b) in [
        ("feeding", "wool"),
        ("wool", "shorn"),
        ("cutter", "mill"),
        ("split", "bench"),
    ] {
        let read = |name: &str| {
            image::open(dir.join(format!("{name}.png")))
                .unwrap()
                .into_rgb8()
        };
        let (a, b) = (read(a), read(b));
        let changed = a
            .enumerate_pixels()
            .filter(|&(x, y, p)| {
                (500..780).contains(&x)
                    && (240..500).contains(&y)
                    && p[1].abs_diff(b.get_pixel(x, y)[1]) > 30
            })
            .count();
        assert!(changed > 500, "missing visible change ({changed})");
    }
}
