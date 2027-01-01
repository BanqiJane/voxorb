use super::*;
use voxorb_core::{
    block_ids::{block, item},
    blocks::ItemStack,
    growth::TreeStage,
    noise::hash2,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    world::World,
};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_bone_meal() {
    use voxorb_core::player::RayHit;
    let dir = output_directory();
    println!("Bone meal captures: {}", dir.display());
    let mut app = desktop_app(&dir);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.show_minimap = false;
    settings.spawn_passive = false;
    settings.fov_deg = 54.;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.set_local_hour(11);
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.player.flying = true;
    (game.player.x, game.player.y, game.player.z) = (8.5, 157.2, 13.);
    game.player.yaw = 0.;
    game.player.pitch = -0.5;
    game.player.selected_slot = 0;
    game.player.inventory.slots[0] = Some(ItemStack::new(item::BONE_MEAL, 1, None));
    game.world.ensure_chunk(0, 0);
    for x in 0..16 {
        for z in 0..16 {
            let pond = (9..=12).contains(&x) && (6..=10).contains(&z);
            let deep = pond && z >= 9;
            game.world.set_block(x, 153, z, block::MUD, 0);
            game.world
                .set_block(x, 154, z, if deep { block::WATER } else { block::MUD }, 0);
            game.world
                .set_block(x, 155, z, if pond { block::WATER } else { block::GRASS }, 0);
        }
    }
    let plants = [
        (8, 156, 8, block::TALL_GRASS),
        (5, 156, 8, block::FLOWER_RED),
        (10, 155, 7, block::LOTUS_ROOT),
        (11, 156, 8, block::WATER_HYACINTH),
        (9, 154, 9, block::WATER_GRASS),
        (10, 154, 9, block::KELP),
    ];
    for (x, y, z, id) in plants {
        game.world.set_block(x, y, z, id, 0);
    }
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
            let name = match *frame {
                75 => "before",
                80 => {
                    let s = &mut *game;
                    for (bx, by, bz, block_id) in plants.into_iter().chain([plants[2]]) {
                        let hit = RayHit {
                            bx,
                            by,
                            bz,
                            nx: 0,
                            ny: 1,
                            nz: 0,
                            block_id,
                        };
                        assert!(s.player.interact_or_place(&mut s.world, hit, false));
                    }
                    return;
                }
                115 => "after",
                130 => {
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
    let [before, after] = ["before", "after"].map(|name| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    });
    // The top of the new blades should be visible above the original tuft.
    let changes = (120..265)
        .flat_map(|y| (560..720).map(move |x| (x, y)))
        .filter(|&(x, y)| before.get_pixel(x, y)[1].abs_diff(after.get_pixel(x, y)[1]) > 20)
        .count();
    assert!(
        changes > 500,
        "missing upper grass blades ({changes} pixels)"
    );
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_tree_felling() {
    let dir = output_directory();
    println!("Tree captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1. / 40.),
    ));
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.player.x = 12.5;
    game.player.z = 15.5;
    game.player.y = 171.;
    game.player.flying = true;
    game.player.inventory.slots[0] = Some(ItemStack::new(item::IRON_AXE, 1, None));
    game.player.selected_slot = 0;
    game.set_local_hour(11);
    for cx in -1..=1 {
        for cz in -1..=1 {
            game.world.ensure_chunk(cx, cz);
        }
    }
    for x in -16..32 {
        for z in -16..32 {
            game.world.set_block(x, 169, z, block::DIRT, 0);
            game.world.set_block(x, 170, z, block::GRASS, 0);
            if hash2(x, z, 912) < 0.08 && (x - 8_i32).abs().max((z - 8_i32).abs()) > 4 {
                game.world.set_block(x, 171, z, block::TALL_GRASS, 0);
            }
        }
    }
    for (x, z, sapling) in [
        (8, 8, block::SAPLING),
        (-3, 6, block::BIRCH_SAPLING),
        (10, -8, block::SPRUCE_SAPLING),
        (19, 0, block::POPLAR_SAPLING),
        (20, 10, block::SAPLING),
        (-10, -7, block::SPRUCE_SAPLING),
    ] {
        game.world.set_block(x, 171, z, sapling, 0);
        let seed = (0..1000).find(|&s| hash2(x, z, s) > 0.93).unwrap();
        if (x, z) != (8, 8) {
            for stage in 1..=3 {
                assert!(
                    game.world.grow_sapling((x, 171, z), seed),
                    "tree at ({x},{z}) blocked in stage {stage}"
                );
            }
        }
    }
    app.add_systems(
        Update,
        frames
            .after(crate::input_sim::step_simulation_and_interactions)
            .before(crate::SceneSync),
    );
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let stages = ["seedling", "young", "branching", "tree"].map(read);
    for pair in stages.windows(2) {
        let diff = (220..465)
            .flat_map(|y| (438..842).map(move |x| (x, y)))
            .filter(|&(x, y)| pair[0].get_pixel(x, y)[1].abs_diff(pair[1].get_pixel(x, y)[1]) > 25)
            .count();
        assert!(diff > 800, "growth stage was not visible ({diff} pixels)");
    }
    let [tree, falling, landed] = ["tree", "falling", "landed"].map(read);
    // All three use a fixed camera. Check that the moving crown is visible,
    // including on the frame after the static terrain has been rebuilt.
    let changes = |a: &image::RgbImage, b: &image::RgbImage| {
        (100..590)
            .flat_map(|y| (320..900).map(move |x| (x, y)))
            .filter(|&(x, y)| a.get_pixel(x, y)[1].abs_diff(b.get_pixel(x, y)[1]) > 35)
            .count()
    };
    assert!(changes(&tree, &falling) > 10000);
    assert!(changes(&falling, &landed) > 10000);
    assert!(changes(&read("roots"), &read("branches")) > 10000);
    assert!(changes(&read("saplings"), &landed) > 10000);
    assert!(changes(&read("mature"), &read("giant")) > 10000);
}

fn frames(
    mut commands: Commands,
    mut frame: Local<u32>,
    out: Res<Output>,
    mut game: ResMut<GameSession>,
    mut ui: ResMut<UiState>,
    mut exit: EventWriter<AppExit>,
) {
    *frame += 1;
    ui.modal = ActiveModal::None;
    game.ray_hit = None;
    let (distance, pitch) = match *frame {
        86..=101 => (3.8, 0.44),
        102..=116 => (3.3, -0.24),
        _ => (8.4, 0.29),
    };
    let yaw = 0.47_f32;
    game.player.x = 8.5 + distance * yaw.sin();
    game.player.z = 8.5 + distance * yaw.cos();
    game.player.y = 171.;
    game.player.yaw = yaw;
    game.player.pitch = pitch;
    // Compare planted acacia with neighboring tall grass at the same distance.
    if *frame == 214 {
        assert!(game.falling_trees.is_empty());
        assert!(game.drops.drops.iter().any(|d| d.id == item::STICK));
        // Keep the spinning log from lining up with the sapling's crown.
        game.drops.drops.clear();
        for (x, id) in [
            (5, block::TALL_GRASS),
            (6, block::ACACIA_SAPLING),
            (7, block::TALL_GRASS),
        ] {
            game.world.set_block(x, 171, 10, id, 0);
        }
    }
    if *frame >= 214 {
        game.player.x = 6.5;
        game.player.z = 12.9;
        game.player.yaw = 0.;
        game.player.pitch = -0.46;
    }
    if *frame >= 222 {
        game.player.x = 9.0 + 17.0 * yaw.sin();
        game.player.z = 9.0 + 17.0 * yaw.cos();
        game.player.yaw = yaw;
        game.player.pitch = 0.38;
    }
    if *frame == 222 {
        game.world.set_block(6, 171, 10, block::AIR, 0);
        game.world.set_block(8, 171, 8, block::SAPLING, 0);
        for _ in 0..3 {
            assert!(game.world.grow_sapling((8, 171, 8), 271));
        }
    }
    if *frame == 244 {
        use voxorb_core::{growth::TreeStage, player::RayHit};
        let g = &mut *game;
        let hit = RayHit {
            bx: 8,
            by: 171,
            bz: 8,
            nx: 0,
            ny: 1,
            nz: 0,
            block_id: block::LOG,
        };
        g.player.inventory.slots[1] = Some(ItemStack::new(item::BONE_MEAL, 1, None));
        g.player.selected_slot = 1;
        for _ in 0..10000 {
            assert!(g.player.interact_or_place(&mut g.world, hit, false));
            if g.world.tree_stage((8, 171, 8)) == Some(TreeStage::Giant) {
                break;
            }
        }
        assert_eq!(g.world.tree_stage((8, 171, 8)), Some(TreeStage::Giant));
        g.player.selected_slot = 0;
    }
    if matches!(*frame, 43 | 57 | 71) {
        let seed = (0..1000).find(|&s| hash2(8, 8, s) > 0.93).unwrap();
        assert!(game.world.grow_sapling((8, 171, 8), seed));
    }
    if *frame == 124 {
        crate::input_sim::break_block(&mut game, 8, 171, 8, true);
    }
    if (120..=208).contains(&*frame)
        && (*frame).is_multiple_of(2)
        && std::env::var_os("VOXORB_TREE_FRAMES").is_some()
    {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("frame-{}.png", *frame))));
    }
    let name = match *frame {
        42 => "seedling",
        56 => "young",
        70 => "branching",
        85 => "tree",
        101 => "branches",
        116 => "roots",
        179 => "falling",
        210 => "landed",
        220 => "saplings",
        241 => "mature",
        264 => "giant",
        280 => {
            exit.send(AppExit::Success);
            return;
        }
        _ => return,
    };
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(out.0.join(format!("{name}.png"))));
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_wild_forest() {
    let dir = output_directory();
    println!("Wild forest captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let terrain = forest_terrain();
    let trees: Vec<_> = (-414..=-408)
        .flat_map(|x| (1443..=1449).map(move |z| (x, z)))
        .flat_map(|(x, z)| terrain.distant_trees(x, z))
        .collect();
    // Frame naturally occurring saplings with nearby examples of other ages.
    let focus = trees
        .iter()
        .filter(|t| t.stage == TreeStage::Sapling)
        .max_by_key(|t| {
            trees
                .iter()
                .filter(|other| (other.x - t.x).pow(2) + (other.z - t.z).pow(2) < 20 * 20)
                .map(|other| other.stage as u8)
                .collect::<std::collections::HashSet<_>>()
                .len()
        })
        .unwrap()
        .base;
    println!("Focus: {focus:?}");
    game.world = World::new(terrain);
    game.player.set_mode(GameMode::Spectator);
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.player.x = focus.0 as f32 + 0.5;
    game.player.z = focus.2 as f32 + 0.5;
    game.player.y = focus.1 as f32;
    game.set_local_hour(10);
    app.add_systems(
        Update,
        (move |mut commands: Commands,
               mut frame: Local<u32>,
               mut game: ResMut<GameSession>,
               mut ui: ResMut<UiState>,
               out: Res<Output>,
               mut exit: EventWriter<AppExit>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            let view = frame.saturating_sub(60) / 21;
            let yaw = view as f32 * std::f32::consts::FRAC_PI_4;
            let distance = if view < 8 { 4.7 } else { 13. };
            game.player.x = focus.0 as f32 + 0.5 + distance * yaw.sin();
            game.player.z = focus.2 as f32 + 0.5 + distance * yaw.cos();
            game.player.y = focus.1 as f32 + if view < 8 { 0.3 } else { 8. };
            game.player.yaw = yaw;
            game.player.pitch = if view < 8 { -0.05 } else { -0.39 };
            if *frame >= 60 && (*frame - 60) % 21 == 20 && view < 12 {
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(out.0.join(format!("wild-{view}.png"))));
            }
            if *frame == 327 {
                exit.send(AppExit::Success);
            }
        })
        .after(crate::input_sim::step_simulation_and_interactions)
        .before(crate::SceneSync),
    );
    assert!(!app.run().is_error());
    for i in 0..12 {
        let image = image::open(dir.join(format!("wild-{i}.png")))
            .unwrap()
            .into_rgb8();
        assert!(
            image
                .pixels()
                .filter(|p| p[1] > p[0] && p[1] > p[2])
                .count()
                > 1000
        );
    }
}

fn forest_terrain() -> PlanetTerrain {
    PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Life, Richness::Lush, None),
        Some(153600),
    )
}

/// Measure frame times for the same 64 simultaneous plantings as forest_perf.
/// Keep the camera, quality and loaded forest identical across both samples.
#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_forest_growth_cost() {
    use std::time::Instant;
    let mut app = desktop_scene(&output_directory());
    app.world_mut()
        .resource_mut::<GameSettings>()
        .render_distance = 6;
    let center = (-411, 1455);
    {
        let mut game = app.world_mut().resource_mut::<GameSession>();
        game.world = World::new(forest_terrain());
        game.player.set_mode(GameMode::Spectator);
        game.player.x = (center.0 * 16 + 8) as f32;
        game.player.z = (center.1 * 16 + 8) as f32;
        game.player.y = 216.;
        game.player.pitch = -0.65;
        game.weather_mode = crate::weather::WeatherMode::Clear;
    }
    let mut last = Instant::now();
    let mut planted = Vec::new();
    let mut before = Vec::new();
    let mut during = Vec::new();
    let mut count = 0;
    app.add_systems(First, benchmark_pose).add_systems(
        Last,
        move |mut game: ResMut<GameSession>,
              distant: Res<crate::distant::DistantTerrain>,
              mut exit: EventWriter<AppExit>| {
            let now = Instant::now();
            let ms = now.duration_since(last).as_secs_f32() * 1000.;
            last = now;
            assert!(game.sim_ms < 90_000, "forest benchmark timed out");
            if planted.is_empty() {
                if !distant.ready()
                    || game.chunk_entities.len() != 169
                    || game.world.chunks.values().any(|c| c.mesh_dirty)
                {
                    return;
                }
                for dz in -4..4 {
                    for dx in -4..4 {
                        let x = (center.0 + dx) * 16 + 8;
                        let z = (center.1 + dz) * 16 + 8;
                        game.world.set_block(x, 199, z, block::DIRT, 0);
                        game.world.set_block(x, 200, z, block::SAPLING, 0);
                        planted.push((x, 200, z));
                    }
                }
                // Skip the first 32 seconds, still leaving time to finish
                // meshing the planting beds before measuring steady frames.
                let tick = game.sim_ms / 50;
                for t in tick..tick + 32 * 20 {
                    game.world.random_tick(t, center);
                }
                game.sim_ms += 32_000;
                return;
            }
            let advanced = planted
                .iter()
                .filter(|&&base| game.world.tree_stage(base) == Some(TreeStage::Young))
                .count();
            if advanced == 0 {
                if game.world.tree_growth(planted[0]).unwrap().seconds_left <= 4 {
                    before.push(ms);
                }
            } else {
                during.push(ms);
                if count == planted.len() && game.world.chunks.values().all(|c| !c.mesh_dirty) {
                    report("before growth", &mut before);
                    report("64 growing", &mut during);
                    println!(
                        "peak frame before {:.1} ms, during {:.1} ms",
                        before.last().unwrap(),
                        during.last().unwrap()
                    );
                    exit.send(AppExit::Success);
                }
            }
            count = advanced;
        },
    );
    assert!(!app.run().is_error());
}
