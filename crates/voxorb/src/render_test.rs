//! Optional end-to-end render check. Requires a desktop GPU and a window server.
//! Uses the real Bevy plugins, an offscreen window, and an isolated temporary save.
use super::*;
use crate::state::{ActiveModal, PauseTab};
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::render::{
    view::{window::ExtractedWindows, ViewTarget},
    Render, RenderApp, RenderSet,
};
use std::path::PathBuf;
use voxorb_core::{player::GameMode, voyage::GraphicsQuality};

mod aquatic;
mod breeding;
mod cave;
mod clouds;
mod dyes;
mod sprint;
mod stations;
mod trees;
mod vacuum;
mod wardrobe;

// A desktop focus change can pause an off-screen run. Keep the test camera
// moving and the light at the same hour, regardless of how long loading takes.
fn benchmark_pose(mut ui: ResMut<UiState>, mut session: ResMut<GameSession>) {
    ui.modal = ActiveModal::None;
    session.simulation_seconds = 12.0;
}

#[derive(Resource)]
struct Output(PathBuf);

fn output_directory() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/render-test")
        .join(format!("{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn desktop_app(dir: &std::path::Path) -> App {
    let mut app = desktop_scene(dir);
    app.sub_app_mut(RenderApp)
        .add_systems(Render, include_egui_in_capture.in_set(RenderSet::Prepare));
    app
}

fn desktop_scene(dir: &std::path::Path) -> App {
    let mut opts = launch::Launch::default();
    opts.save = dir.join("voyages.json");
    opts.mode = Some(GameMode::Creative);
    let (session, mut settings) = GameSession::bootstrap(&opts).unwrap();
    settings.render_distance = 3;
    // Bevy 0.15 drives updates from WM_PAINT on Windows. A fully hidden window never receives it.
    let window = Window {
        position: WindowPosition::At(IVec2::splat(-12000)),
        window_level: bevy::window::WindowLevel::AlwaysOnBottom,
        skip_taskbar: true,
        focused: false,
        ..default()
    };
    let mut app = game_app(session, settings, window);
    app.insert_resource(bevy::winit::WinitSettings::game())
        .insert_resource(Output(dir.to_owned()));
    app
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_mining() {
    use voxorb_core::block_ids::block;
    let dir = output_directory();
    println!("Mining captures: {}", dir.display());
    let mut app = desktop_app(&dir);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.player.set_mode(GameMode::Survival);
    game.player.x = 8.5;
    game.player.y = 192.;
    game.player.z = 10.6;
    game.player.pitch = -0.58;
    game.player.yaw = 0.;
    game.world.ensure_chunk(0, 0);
    for x in 0..16 {
        for z in 0..16 {
            game.world.set_block(x, 191, z, block::DIRT, 0);
        }
    }
    for x in 7..=9 {
        game.world.set_block(x, 192, 8, block::SAVANNA_GRASS, 0);
    }
    app.add_systems(
        Update,
        (|mut commands: Commands,
          mut frame: Local<u32>,
          out: Res<Output>,
          mut game: ResMut<GameSession>,
          mut ui: ResMut<UiState>,
          mut exit: EventWriter<AppExit>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            game.simulation_seconds = 12.;
            // Keep the offscreen window unfocused and feed fixed progress to the real shader.
            let step = frame.saturating_sub(80) / 22;
            let stages = [
                ("intact", 0.),
                ("start", 0.12),
                ("middle", 0.52),
                ("end", 0.95),
                ("reset", 0.),
            ];
            if *frame >= 80 && (step as usize) < stages.len() {
                let (name, progress) = stages[step as usize];
                if progress > 0. {
                    game.player.mining_target = Some((8, 192, 8));
                    game.player.mining_progress = progress;
                }
                if (*frame - 80) % 22 == 19 {
                    commands
                        .spawn(Screenshot::primary_window())
                        .observe(save_to_disk(out.0.join(format!("{name}.png"))));
                }
            }
            if *frame == 230 {
                exit.send(AppExit::Success);
            }
        })
        .after(crate::input_sim::step_simulation_and_interactions)
        .before(crate::SceneSync),
    );
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let intact = read("intact");
    let darkened = |name: &str, x0, x1, y0, y1| {
        let frame = read(name);
        (x0..x1)
            .flat_map(|x| (y0..y1).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                intact.get_pixel(x, y)[0].saturating_sub(frame.get_pixel(x, y)[0]) > 20
            })
            .count()
    };
    // Count the sunlit top and shaded dirt face independently. Exclude the HUD bar.
    for (y0, y1) in [(202, 270), (280, 395)] {
        let counts =
            ["start", "middle", "end", "reset"].map(|name| darkened(name, 520, 760, y0, y1));
        println!("Darkened pixels in rows {y0}..{y1}: {counts:?}");
        assert!(counts[0] > 100 && counts[0] < counts[1] && counts[1] < counts[2]);
        assert!(counts[3] < 50 && darkened("end", 350, 470, y0, y1) < 50);
    }
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_tools() {
    let dir = output_directory();
    let mut app = desktop_app(&dir);
    // Drive both projections before PostUpdate, as an OS resize would.
    // Mutating Window in Last would resize the target after camera updates.
    app.add_systems(First, resize_tool_window);
    app.add_systems(Last, tool_frames);
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let empty = read("empty");
    for name in [
        "pick", "axe", "sword", "spade", "hoe", "pail", "lava", "flint", "swing",
    ] {
        let frame = read(name);
        let changed = (290..575)
            .flat_map(|y| (735..1180).map(move |x| (x, y)))
            .filter(|&(x, y)| frame.get_pixel(x, y)[2].abs_diff(empty.get_pixel(x, y)[2]) > 30)
            .count();
        assert!(changed > 900, "missing {name} model ({changed} pixels)");
    }
    // Detect the blue steel of the idle pick against the green terrain.
    // A stale projection or a clipped head can otherwise pass a whole-frame check.
    for (name, aspect) in [("narrow", 4. / 3.), ("wide", 21. / 9.)] {
        let frame = read(name);
        let (w, h) = frame.dimensions();
        assert!((w as f32 / h as f32 - aspect).abs() < 0.01);
        let mut steel = 0;
        let mut right = 0;
        for y in h * 2 / 5..h * 7 / 10 {
            for x in w * 3 / 5..w {
                let [r, _, b] = frame.get_pixel(x, y).0;
                if b > 135 && b.saturating_sub(r) > 12 {
                    steel += 1;
                    right = right.max(x);
                }
            }
        }
        assert!(
            steel > 900 && right < w - 10,
            "missing or cropped pick in {name}"
        );
    }
    // The section has a large mint cave network and orange lava near the base.
    for name in ["scanner", "scanner-narrow"] {
        let screen = read(name);
        let count = |rgb: [u8; 3]| {
            screen
                .pixels()
                .filter(|p| p.0.iter().zip(rgb).all(|(&a, b)| a.abs_diff(b) < 5))
                .count()
        };
        assert!(count([155, 237, 224]) > 5000, "missing caves on {name}");
        assert!(count([255, 118, 41]) > 500, "missing lava on {name}");
    }
    let held = read("scanner-held");
    let result = read("scanner-result");
    let changed = (440..620)
        .flat_map(|y| (760..1030).map(move |x| (x, y)))
        .filter(|&(x, y)| held.get_pixel(x, y)[1].abs_diff(result.get_pixel(x, y)[1]) > 40)
        .count();
    assert!(changed > 2000, "the hand display did not receive the scan");
    for name in ["forecast", "forecast-narrow"] {
        let img = read(name);
        let highlighted = img.pixels().filter(|p| p.0 == [24, 76, 87]).count();
        assert!(
            highlighted > 1500,
            "missing selected forecast day on {name}"
        );
    }
    let held = read("forecast-held");
    let snow = read("forecast-snow");
    // Only count the sun on the hand display. Snow also changes the terrain behind it.
    let sun = |img: &image::RgbImage| {
        (475..535)
            .flat_map(|y| (800..930).map(move |x| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y)[0].saturating_sub(img.get_pixel(x, y)[2]) > 60)
            .count()
    };
    assert!(
        sun(&held) > 100 && sun(&snow) < 10,
        "weather did not change on hand display"
    );
    println!("{}", dir.display());
}

fn resize_tool_window(
    mut frame: Local<u32>,
    mut windows: Query<(Entity, &mut Window), With<bevy::window::PrimaryWindow>>,
    mut resized: EventWriter<bevy::window::WindowResized>,
) {
    *frame += 1;
    let width = match *frame {
        405 => 960.,
        440 => 1680.,
        475 => 1280.,
        579 => 960.,
        610 => 1280.,
        738 => 960.,
        756 => 1280.,
        _ => return,
    };
    let (window, mut target) = windows.single_mut();
    target.resolution.set(width, 720.);
    resized.send(bevy::window::WindowResized {
        window,
        width,
        height: 720.,
    });
}

fn tool_frames(
    mut frame: Local<u32>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut session: ResMut<GameSession>,
    mut ui: ResMut<UiState>,
) {
    use voxorb_core::{block_ids::item::*, blocks::ItemStack, perspective::Perspective};
    *frame += 1;
    session.simulation_seconds = 12.;
    if ui.modal == ActiveModal::Pause {
        ui.modal = ActiveModal::None;
    }
    if *frame == 1 {
        session.player.pitch = -0.2;
        let ids = [
            IRON_PICKAXE,
            DIAMOND_AXE,
            DIAMOND_SWORD,
            IRON_SHOVEL,
            STONE_HOE,
            IRON_BUCKET_WATER,
            FLINT_PICKAXE,
            IRON_BUCKET_LAVA,
        ];
        for (i, id) in ids.into_iter().enumerate() {
            session.player.inventory.slots[i] =
                Some(ItemStack::new(id, 1, [185, 183].get(i).copied()));
        }
        session.player.selected_slot = 8;
    }
    let mut capture = |name: &str| {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("{name}.png"))));
    };
    match *frame {
        50 => capture("empty"),
        51..=242 => {
            let n = (*frame - 51) as usize;
            session.player.selected_slot = n / 24;
            if n % 24 == 23 {
                capture(
                    [
                        "pick", "axe", "sword", "spade", "hoe", "pail", "flint", "lava",
                    ][n / 24],
                );
            }
        }
        243 => session.player.selected_slot = 0,
        264..=268 => session.player.swing_timer = 0.56,
        269 => capture("swing"),
        274 => session.perspective = Perspective::ThirdFront,
        290 => capture("third"),
        305 => {
            session.perspective = Perspective::First;
            let p = &session.player;
            let (x, y, z, yaw) = (p.x - p.yaw.sin() * 2.9, p.y, p.z - p.yaw.cos() * 2.9, p.yaw);
            session.drops.spawn_drop(x, y + 0.5, z, DIAMOND_PICKAXE, 1);
            let d = session.drops.drops.last_mut().unwrap();
            d.vx = 0.;
            d.vz = 0.;
            d.spin = yaw - 0.95;
        }
        341 => capture("drop"),
        350 => {
            ui.modal = ActiveModal::Inventory {
                station: voxorb_core::crafting::Station::Pocket,
            };
            ui.show_item_library = true;
            ui.library_category = 2;
        }
        362 => capture("tools"),
        370 => {
            ui.modal = ActiveModal::None;
            session.player.set_mode(GameMode::Survival);
            session.player.hp = 14;
            session.player.air = 4.;
            session.player.selected_slot = 1;
        }
        398 => capture("survival"),
        405 => session.player.selected_slot = 0,
        435 => capture("narrow"),
        470 => capture("wide"),
        475 => {
            session.player.inventory.slots[8] = Some(ItemStack::new(TERRAIN_SCANNER, 1, None));
            session.player.selected_slot = 8;
        }
        511 => capture("scanner-held"),
        514 => ui.modal = ActiveModal::TerrainScanner,
        575 => capture("scanner"),
        603 => capture("scanner-narrow"),
        610 => ui.modal = ActiveModal::None,
        652 => capture("scanner-result"),
        654 => {
            session.player.inventory.slots[8] = Some(ItemStack::new(WEATHER_FORECASTER, 1, None));
        }
        682 => capture("forecast-held"),
        683 => session.weather_mode = weather::WeatherMode::Snow,
        702 => capture("forecast-snow"),
        703 => ui.modal = ActiveModal::WeatherForecast,
        714 => capture("forecast-manual"),
        715 => session.weather_mode = weather::WeatherMode::Auto,
        735 => capture("forecast"),
        753 => capture("forecast-narrow"),
        770 => {
            exit.send(AppExit::Success);
        }
        _ => {}
    }
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_scenes() {
    let dir = output_directory();
    let mut app = desktop_app(&dir);
    app.add_systems(Last, visit_scenes);
    assert!(!app.run().is_error());
    for name in [
        "surface",
        "inventory",
        "navigation",
        "held",
        "settings",
        "evening",
        "midnight",
        "morning",
        "graphics",
        "audio",
        "map",
        "save",
        "low",
        "high",
        "open-ocean",
        "frozen-river",
        "underground",
        "caves",
        "resurfaced",
        "space",
        "rotation",
        "pole-positive",
        "pole-negative",
        "polar-detail",
    ] {
        let path = dir.join(format!("{name}.png"));
        let img = image::open(&path).unwrap().into_rgb8();
        let mut colors = std::collections::HashSet::new();
        for p in img.pixels().step_by(71) {
            colors.insert(p.0);
        }
        assert!(colors.len() > 64, "blank {name} frame");
        if [
            "surface",
            "low",
            "high",
            "resurfaced",
            "pole-positive",
            "pole-negative",
            "polar-detail",
        ]
        .contains(&name)
        {
            assert!(colors.len() > 700, "terrain missing from {name} frame");
        }
        if name == "underground" {
            // Across the cave the ground is solid. Previously an illuminated
            // wall and a wedge of sky filled this part of the spectator view.
            let bright = (220..580)
                .flat_map(|y| (320..960).map(move |x| (x, y)))
                .filter(|&(x, y)| img.get_pixel(x, y)[1] > 100)
                .count();
            assert!(bright < 1000, "exposed distant terrain or sky underground");
        }
        if name == "caves" {
            let lava = img.pixels().filter(|p| p[0] > 150 && p[2] < 90).count();
            assert!(lava > 500, "fog obscured nearby underground lava");
        }
        if name == "open-ocean" {
            // A spurious wall at the edge of the full meshes used to paint a
            // dark rectangle across this section of the open sea.
            let blue_water = (345..560)
                .flat_map(|y| (260..600).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let [r, _, b] = img.get_pixel(x, y).0;
                    b > 130 && b.saturating_sub(r) > 55
                })
                .count();
            assert!(blue_water > 60_000, "unexpected break in the ocean surface");
        }
        println!("{} ({} sampled colors)", path.display(), colors.len());
    }
    // The camera follows the center. A changing interior is surface motion,
    // not merely a different location of the planet against the sky.
    let start = image::open(dir.join("space.png")).unwrap().into_rgb8();
    let end = image::open(dir.join("rotation.png")).unwrap().into_rgb8();
    let mut moved = 0;
    for x in 510..770 {
        for y in 250..510 {
            moved += usize::from(start.get_pixel(x, y)[1].abs_diff(end.get_pixel(x, y)[1]) > 10);
        }
    }
    assert!(
        moved > 6000,
        "stationary planet texture ({moved} changed pixels)"
    );
}

// Bevy redirects the camera to the capture attachment, whereas bevy_egui 0.33
// normally targets the swap chain directly. Keep both on the same output.
fn include_egui_in_capture(
    views: Query<(&ViewTarget, &bevy::render::camera::ExtractedCamera)>,
    mut windows: ResMut<ExtractedWindows>,
) {
    let window_view = views.iter().find(|(_, c)| {
        matches!(
            c.target,
            Some(bevy::render::camera::NormalizedRenderTarget::Window(_))
        )
    });
    if let (Some(entity), Some((view, _))) = (windows.primary, window_view) {
        if let Some(w) = windows.windows.get_mut(&entity) {
            w.swap_chain_texture_view = Some(view.out_texture().clone());
        }
    }
}

fn visit_scenes(
    mut frame: Local<u32>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut session: ResMut<GameSession>,
    mut ui: ResMut<UiState>,
    mut settings: ResMut<GameSettings>,
) {
    *frame += 1;
    // A focus change can pause the offscreen window between scripted scenes.
    if ui.modal == ActiveModal::Pause && !(97..125).contains(&*frame) {
        ui.modal = ActiveModal::None;
    }
    let mut capture = |name: &str| {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("{name}.png"))));
    };
    match *frame {
        1 => {
            session.player.pitch = -0.2;
        }
        48 => capture("surface"),
        53 => {
            ui.modal = ActiveModal::Inventory {
                station: voxorb_core::crafting::Station::Pocket,
            };
            ui.show_item_library = true;
            session.player.inventory.add(256, 4, None);
        }
        60 => capture("inventory"),
        65 => {
            ui.modal = ActiveModal::StarMap;
        }
        73 => capture("navigation"),
        78 => {
            ui.modal = ActiveModal::None;
            session
                .player
                .inventory
                .add(voxorb_core::block_ids::item::IRON_PICKAXE, 1, None);
            session.player.selected_slot = 1;
        }
        90 => capture("held"),
        97 => {
            ui.modal = ActiveModal::Pause;
            session.set_local_hour(12);
        }
        103 => capture("settings"),
        104 => session.set_local_hour(18),
        106 => capture("evening"),
        107 => session.set_local_hour(0),
        109 => capture("midnight"),
        110 => session.set_local_hour(7),
        112 => capture("morning"),
        113 => ui.pause_tab = PauseTab::Graphics,
        115 => capture("graphics"),
        116 => ui.pause_tab = PauseTab::Map,
        118 => capture("map"),
        119 => ui.pause_tab = PauseTab::Save,
        121 => capture("save"),
        122 => ui.pause_tab = PauseTab::Audio,
        124 => capture("audio"),
        125 => {
            ui.modal = ActiveModal::None;
            settings.apply_quality(GraphicsQuality::Low);
        }
        135 => capture("low"),
        140 => settings.apply_quality(GraphicsQuality::High),
        212 => capture("high"),
        219 => {
            let (x, z, _) = session
                .world
                .find_nearest_region(8., 8., "热带海洋")
                .unwrap();
            let (px, py, pz) = session.world.find_teleport_landing(x, z);
            session.player.x = px;
            session.player.y = py + 6.;
            session.player.z = pz;
            session.player.flying = true;
            session.player.pitch = -0.24;
            session.player.yaw = 0.;
            settings.apply_quality(GraphicsQuality::Medium);
            settings.distant_distance = 64;
        }
        309 => capture("open-ocean"),
        316 => {
            // The HUD samples the block under the camera, even past a pole.
            settings.apply_quality(GraphicsQuality::Medium);
            session.player.x = -68772.64;
            session.player.z = 80199.41;
            session.player.y = 130.8;
            session.player.pitch = -0.44;
            session.player.yaw = -1.71;
            session.player.selected_slot = 2;
        }
        394 => {
            let p = &session.player;
            let col = session
                .world
                .terrain
                .column_at(p.x.floor() as i32, p.z.floor() as i32);
            assert_eq!(col.biome_name, "冰封河道");
            capture("frozen-river");
        }
        401 => {
            settings.apply_quality(GraphicsQuality::Medium);
            session.player.set_mode(GameMode::Spectator);
            session.player.x = -115.2;
            session.player.y = 97.3;
            session.player.z = -619.6;
            session.player.yaw = -2.14;
            session.player.pitch = -0.46;
            session.simulation_seconds = 104.2;
        }
        505 => capture("underground"),
        508 => {
            // Look across the nearby deep lava pool from just above its west edge.
            session.player.x = -89.5;
            session.player.y = voxorb_core::planets::LAVA_LEVEL as f32 + 2.;
            session.player.z = -632.5;
            session.player.yaw = -1.55;
            session.player.pitch = -0.27;
        }
        512 => capture("caves"),
        516 => {
            session.player.x = -115.2;
            session.player.y = 145.;
            session.player.z = -619.6;
            session.player.yaw = -2.14;
            session.player.pitch = -0.46;
        }
        522 => capture("resurfaced"),
        529 => {
            let system = session.current_system.clone();
            let planet = session.current_body.clone();
            session.warp_to_orbit(system, planet);
        }
        612 => capture("space"),
        617 => session.space.observation_rate = Some(12),
        659 => capture("rotation"),
        665 | 683 | 701 => {
            // Observe each cap in summer, then descend over the frozen river.
            use voxorb_core::{
                orbits::body_orientation,
                planet_frame::{
                    orbit_radius_at_height, space_planet_radius, surface_frame, vector_heading,
                },
                space_navigation::{space_planet_entry_radius, space_planet_position},
            };
            let time = if *frame == 683 { 1650. } else { 750. };
            let body = &session.current_body;
            let center = space_planet_position(&session.current_system, body, time);
            let q = body_orientation(&session.current_system, body, time);
            let half = body.size_blocks as f64 / 2.;
            let (x, z, r) = match *frame {
                665 => (0., half, space_planet_radius(body) * 1.65),
                683 => (0., -half, space_planet_radius(body) * 1.65),
                _ => (8027., 73400., orbit_radius_at_height(body, 580.)),
            };
            let normal = surface_frame(x, z, body.size_blocks as f64, Some(q)).normal;
            let (yaw, pitch) = vector_heading(normal.scale(-1.));
            session.space.nearest_clearance = r - space_planet_entry_radius(body);
            session.simulation_seconds = time;
            session.space.observation_rate = Some(0);
            session.space.pos = center + normal.scale(r);
            session.space.yaw = yaw;
            session.space.pitch = pitch;
        }
        679 => capture("pole-positive"),
        697 => capture("pole-negative"),
        760 => capture("polar-detail"),
        770 => {
            exit.send(AppExit::Success);
        }
        _ => {}
    }
}

/// Fixed aerial view. Measure wall time, including presentation and both Bevy worlds.
#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_performance() {
    let dir = output_directory();
    let mut opts = launch::Launch::default();
    opts.save = dir.join("benchmark.json");
    opts.mode = Some(GameMode::Spectator);
    let (mut session, mut settings) = GameSession::bootstrap(&opts).unwrap();
    session.player.y = 155.0;
    session.player.pitch = -0.55;
    match std::env::var("VOXORB_BENCH").as_deref() {
        Ok("low") => settings.apply_quality(GraphicsQuality::Low),
        Ok("low-far") => {
            settings.apply_quality(GraphicsQuality::Low);
            settings.distant_distance = 64;
        }
        Ok("high") => settings.apply_quality(GraphicsQuality::High),
        Ok("12") => settings.render_distance = 12,
        Ok("far") => {
            settings.distant_distance = 64;
            session.player.y = 195.0;
            session.player.yaw += 2.7;
            session.player.pitch = -0.35;
        }
        Ok("ground") => {
            session.player.set_mode(GameMode::Creative);
            session.player.y = session.player.spawn[1];
            session.player.pitch = -0.1;
        }
        Ok("cap") => {
            settings.apply_quality(GraphicsQuality::Low);
            settings.max_fps = 45;
        }
        _ => (),
    }
    settings.show_f3 = true;
    let window = Window {
        position: WindowPosition::At(IVec2::splat(-12000)),
        window_level: bevy::window::WindowLevel::AlwaysOnBottom,
        skip_taskbar: true,
        focused: false,
        ..default()
    };
    let mut app = game_app(session, settings, window);
    app.sub_app_mut(RenderApp)
        .add_systems(Render, include_egui_in_capture.in_set(RenderSet::Prepare));
    app.insert_resource(bevy::winit::WinitSettings::game())
        .insert_resource(Output(dir))
        .add_systems(First, benchmark_pose)
        .add_systems(Last, measure);
    assert!(!app.run().is_error());
}

#[derive(Default)]
struct Samples {
    last: Option<std::time::Instant>,
    loading: Vec<f32>,
    steady: Vec<f32>,
    flight: Vec<f32>,
    ready: usize,
}

fn report(label: &str, samples: &mut [f32]) {
    samples.sort_by(f32::total_cmp);
    let secs = samples.iter().sum::<f32>() / 1000.0;
    println!(
        "{label}: {} frames in {secs:.2}s, {:.1} FPS, median {:.1} ms, p95 {:.1} ms",
        samples.len(),
        samples.len() as f32 / secs,
        samples[samples.len() / 2],
        samples[samples.len() * 95 / 100]
    );
}

fn measure(
    mut samples: Local<Samples>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut session: ResMut<GameSession>,
    settings: Res<GameSettings>,
    distant: Res<crate::distant::DistantTerrain>,
) {
    let now = std::time::Instant::now();
    let Some(last) = samples.last.replace(now) else {
        return;
    };
    let ms = (now - last).as_secs_f32() * 1000.0;
    if samples.ready == 0 {
        samples.loading.push(ms);
        let target = (settings.render_distance * 2 + 1).pow(2) as usize;
        if samples.loading.len().is_multiple_of(50) {
            println!(
                "loading {} / {target}, {:.1} ms",
                session.chunk_entities.len(),
                ms
            );
        }
        assert!(samples.loading.len() < 3000);
        if !distant.ready()
            || session.chunk_entities.len() < target
            || session.world.chunks.values().any(|c| c.mesh_dirty)
        {
            return;
        }
        report("loading", &mut samples.loading);
        println!(
            "chunks {}, sun {:.2}",
            session.world.chunks.len(),
            session.sun_dir.y
        );
        println!(
            "quality {:?}, near {}, far {}, scale {}%, screenshots {}",
            settings.quality,
            settings.render_distance,
            settings.distant_distance,
            settings.render_scale,
            out.0.display()
        );
    }
    samples.ready += 1;
    if samples.ready > 106 {
        match samples.ready {
            107 => {
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(out.0.join("aerial.png")));
            }
            120.. if session.player.mode == GameMode::Spectator => {
                samples.flight.push(ms);
                session.player.z -= 0.8;
                if samples.flight.len() == 120 {
                    report("flight", &mut samples.flight);
                    exit.send(AppExit::Success);
                }
            }
            120.. => {
                exit.send(AppExit::Success);
            }
            _ => {}
        }
    } else if samples.ready > 16 {
        samples.steady.push(ms);
        if samples.steady.len() == 90 {
            report("steady", &mut samples.steady);
        }
    }
}

/// Fixed poses make brightness comparisons independent of mouse capture,
/// frame rate and the time spent compiling the GPU pipelines.
#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_flight() {
    let dir = output_directory();
    let mut opts = launch::Launch::default();
    opts.save = dir.join("flight.json");
    opts.mode = Some(GameMode::Creative);
    let (mut session, mut settings) = GameSession::bootstrap(&opts).unwrap();
    settings.render_distance = 3;
    settings.show_minimap = false;
    session.player.flying = true;
    let window = Window {
        position: WindowPosition::At(IVec2::splat(-12000)),
        window_level: bevy::window::WindowLevel::AlwaysOnBottom,
        skip_taskbar: true,
        focused: false,
        ..default()
    };
    println!("flight images {}", dir.display());
    let mut app = game_app(session, settings, window);
    app.sub_app_mut(RenderApp)
        .add_systems(Render, include_egui_in_capture.in_set(RenderSet::Prepare));
    app.insert_resource(bevy::winit::WinitSettings::game())
        .insert_resource(Output(dir.clone()))
        .add_systems(Last, flight_frames);
    assert!(!app.run().is_error());
    let frame = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let brightness = |name: &str| {
        let img = frame(name);
        let mut sum = 0.;
        for y in 410..580 {
            for x in 480..800 {
                sum += img.get_pixel(x, y)[0] as f64;
            }
        }
        sum / (170. * 320.)
    };
    let dark = brightness("dark");
    for name in ["held-light", "torch", "lava"] {
        let level = brightness(name);
        println!("{name} red {level:.1}, unlit {dark:.1}");
        assert!(level > dark + 12., "{name} did not light the platform");
    }
    assert!((brightness("removed") - dark).abs() < 2., "residual light");
    let sun = frame("sun");
    assert!(sun.get_pixel(640, 365)[0] > 220, "missing solar disc");
    let volcanic = frame("scorched");
    assert!(
        volcanic
            .pixels()
            .filter(|p| p[0] > 170 && p[0] > p[2].saturating_add(80))
            .count()
            > 1000,
        "missing natural lava emission"
    );
    let a = frame("edge");
    for other in ["orbit", "return"] {
        let b = frame(other);
        let mut difference = 0.;
        for y in 100..650 {
            for x in 0..1280 {
                for channel in 0..3 {
                    difference +=
                        a.get_pixel(x, y)[channel].abs_diff(b.get_pixel(x, y)[channel]) as f64;
                }
            }
        }
        let mean = difference / (1280. * 550. * 3.);
        println!("{other} boundary mean RGB delta {mean:.3}");
        assert!(mean < 6.);
    }
    for name in ["polar-219", "polar-179", "polar-168", "polar-153"] {
        let img = frame(name);
        // The same sand bar stays in the upper right as the orbital patch
        // gives way to the voxel mesh. Haze adds blue at the highest pose.
        let sand = (115..310)
            .flat_map(|y| (780..970).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let [r, _, b] = img.get_pixel(x, y).0;
                r.saturating_add(10) > b
            })
            .count();
        assert!(sand > 1000, "shore shifted in {name}: {sand}");
        if name != "polar-219" {
            // This region was empty sky outside the diagonal strip.
            let edges = (480..580)
                .flat_map(|y| (850..1150).map(move |x| (x, y)))
                .filter(|&(x, y)| img.get_pixel(x, y)[0].abs_diff(img.get_pixel(x + 1, y)[0]) > 2)
                .count();
            assert!(edges > 500, "missing polar terrain in {name}: {edges}");
        }
    }
}

fn flight_frames(
    mut frame: Local<u32>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut s: ResMut<GameSession>,
    mut ui: ResMut<UiState>,
    mut settings: ResMut<GameSettings>,
) {
    use voxorb_core::{block_ids::block, blocks::ItemStack, planet_frame::vector_heading};
    *frame += 1;
    let mut capture = |name: &str| {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("{name}.png"))));
    };
    ui.modal = ActiveModal::None;
    let f = *frame;
    if f < 374 {
        s.simulation_seconds = if f < 205 { 165. } else { 20. };
    }
    if f == 1 {
        s.player.x = 8.5;
        s.player.z = 13.5;
        s.player.y = 193.;
        s.player.pitch = -0.53;
        s.player.yaw = 0.;
        for z in 0..16 {
            for x in 0..16 {
                s.world.set_block(x, 191, z, block::STONE, 0);
            }
        }
        s.player.inventory.slots[0] = Some(ItemStack::new(block::TORCH as u16, 1, None));
        settings.dynamic_lights = false;
    }
    match f {
        85 => capture("dark"),
        90 => settings.dynamic_lights = true,
        102 => capture("held-light"),
        109 => {
            settings.dynamic_lights = false;
            s.player.inventory.slots[0] = None;
            s.world.set_block(8, 192, 8, block::TORCH, 0);
        }
        134 => capture("torch"),
        139 => s.world.set_block(8, 192, 8, block::LAVA, 0),
        166 => capture("lava"),
        171 => s.world.set_block(8, 192, 8, block::AIR, 0),
        194 => capture("removed"),
        205 => {
            s.update_astronomy();
            let (yaw, pitch) = vector_heading(s.sun_dir);
            s.player.yaw = yaw as f32;
            s.player.pitch = pitch as f32;
        }
        225 => capture("sun"),
        230 => {
            s.player.z = -15.;
            s.player.pitch = -0.37;
            s.player.yaw = 0.;
            s.player.y = 200.;
        }
        283 => capture("low-sky"),
        288 => s.player.y = 230.,
        300 => capture("rise"),
        305 => s.player.y = 260.,
        317 => capture("middle"),
        322 => s.player.y = 290.,
        334 => capture("upper"),
        339 => s.player.y = 320.,
        351 => capture("top"),
        356 => s.player.y = 339.99,
        369 => capture("edge"),
        374 => {
            s.player.y = 340.;
            s.launch_to_space();
        }
        386 => capture("orbit"),
        391 => {
            crate::input_sim::step_space_flight(
                &mut s,
                voxorb_core::player::MoveInput {
                    descend: true,
                    ..default()
                },
                0.02,
            );
            assert_eq!(s.scene, state::SceneMode::Surface);
            // Hold the returned pose for the capture. Residual descent over
            // four variable-length frames adds several blocks of cloud parallax.
            s.player.vy = 0.;
        }
        395 => capture("return"),
        407 => {
            // Descend over the reflected chart beyond the north pole.
            // The shoreline is the registration target, so use clear skies
            // on both cameras. The flight above exercises the cloudy handoff.
            s.current_body.config.atmosphere.has_clouds = false;
            let id = s.current_body.id.clone();
            let body = s
                .current_system
                .planets
                .iter_mut()
                .find(|b| b.id == id)
                .unwrap();
            body.config.atmosphere.has_clouds = false;
            s.player.set_mode(GameMode::Spectator);
            s.player.x = -882.;
            s.player.z = 86630.;
            s.player.y = 323.;
            s.player.pitch = -1.51;
            s.player.yaw = 1.16;
            s.player.roll = 0.;
            s.player.vy = 0.;
            s.simulation_seconds = 204.3;
        }
        495 => capture("polar-219"),
        500 => s.player.y = 283.,
        506 => capture("polar-179"),
        510 => s.player.y = 272.,
        516 => capture("polar-168"),
        520 => s.player.y = 257.,
        526 => capture("polar-153"),
        532 => {
            let options = launch::Launch::parse(["--planet".to_string(), "scorched".to_string()])
                .unwrap()
                .unwrap();
            let (system, body) = options.destination(&mut s.galaxy, None).unwrap();
            s.land_on_body(system, body);
            s.player.set_mode(GameMode::Spectator);
            let sea = s.world.terrain.config.sea_level;
            let mut shore = None;
            'search: for r in 0..200 {
                for z in -r..=r {
                    for x in [-r, r] {
                        if s.world.terrain.column_at(x, z).height < sea - 2 {
                            shore = Some((x, z));
                            break 'search;
                        }
                    }
                }
            }
            let (x, z) = shore.unwrap();
            s.player.x = x as f32;
            s.player.z = z as f32 + 14.;
            s.player.y = sea as f32 + 15.;
            s.player.pitch = -0.8;
            s.player.yaw = 0.;
            for _ in 0..100 {
                s.update_astronomy();
                if s.sun_dir.y < -0.5 {
                    break;
                }
                s.simulation_seconds += 7.;
            }
            assert!(s.sun_dir.y < -0.5);
        }
        616 => capture("scorched"),
        630 => {
            exit.send(AppExit::Success);
        }
        _ => {}
    }
}
