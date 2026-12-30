//! Compare clear and cloudy renders at the same time, including a downward
//! view below the cloud base where only cast shadows can change the terrain.
use super::*;
use crate::weather::maps::{Layer, MapView};
use crate::weather::{CloudKind, WeatherMode};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_forecast_maps() {
    let dir = output_directory();
    println!("map images {}", dir.display());
    let mut app = weather_app(&dir);
    app.add_systems(Last, map_frames);
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .crop_imm(124, 114, 718, 441)
            .into_rgb8()
    };
    let clear = read("sat-clear");
    let first = read("sat");
    let later = read("sat-later");
    let changed = |a: &image::RgbImage, b: &image::RgbImage| {
        a.pixels()
            .zip(b.pixels())
            .filter(|(a, b)| a[0].abs_diff(b[0]) > 45)
            .count()
    };
    println!(
        "cloud cover {} motion {}",
        changed(&first, &clear),
        changed(&first, &later)
    );
    assert!(changed(&first, &clear) > 5000);
    assert!(changed(&first, &later) > 5000);
    let dry = read("radar-clear");
    let echo = |img: &image::RgbImage| img.pixels().filter(|p| p[1] > 150 && p[2] < 110).count();
    assert!(echo(&dry) < 50, "echo on clear radar");
    assert!(echo(&read("radar")) > 2000);
    let polar = read("rain-snow");
    assert!(echo(&polar) > 2000);
    assert!(
        polar
            .pixels()
            .filter(|p| p[2] > 190 && p[0] > 100 && p[1] < 175)
            .count()
            > 2000
    );
    assert!(changed(&first, &read("sat-local")) > 5000);
    assert!(changed(&polar, &read("moving")) > 5000);
    let rain = read("radar-rain");
    let snow = read("radar-snow");
    assert!(changed(&dry, &rain) > 200000);
    assert!(
        rain.pixels()
            .filter(|p| p[0] > 150 && p[1] > 120 && p[2] < 100)
            .count()
            > 200000
    );
    assert!(
        snow.pixels()
            .filter(|p| p[2] > 190 && p[0] > 100 && p[1] < 175)
            .count()
            > 200000
    );
}

fn map_frames(
    mut ticks: Local<(u32, u32)>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut game: ResMut<GameSession>,
    mut ui: ResMut<UiState>,
    mut map: ResMut<MapView>,
) {
    let (frame, total) = &mut *ticks;
    *total += 1;
    *frame += 1;
    assert!(*total < 1100, "survey timeout");
    let mut capture = |name: &str| {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("{name}.png"))));
    };
    ui.modal = ActiveModal::WeatherForecast;
    game.simulation_seconds = if (109..=123).contains(&*frame) {
        126.
    } else {
        12.
    };
    match *frame {
        1 => map.layer = Layer::Satellite,
        92 if map.texture.is_none() => *frame -= 1,
        108 => capture("sat"),
        123 => capture("sat-later"),
        124 => game.weather_mode = WeatherMode::Clear,
        138 => capture("sat-clear"),
        139 => map.layer = Layer::Radar,
        151 => capture("radar-clear"),
        152 => game.weather_mode = WeatherMode::Auto,
        166 => capture("radar"),
        167 => game.weather_mode = WeatherMode::Cloud(CloudKind::Nimbostratus),
        181 => capture("radar-rain"),
        182 => game.weather_mode = WeatherMode::Snow,
        196 => capture("radar-snow"),
        197 => {
            map.zoom = 2;
            map.layer = Layer::Satellite;
            game.weather_mode = WeatherMode::Auto;
        }
        255 if map.texture.is_none() => *frame -= 1,
        266 => capture("sat-local"),
        267 => {
            map.zoom = 0;
            map.layer = Layer::Radar;
            game.player.z = -39000.;
        }
        340 if map.texture.is_none() => *frame -= 1,
        341..=364 => {
            game.simulation_seconds = 70.;
            if *frame == 364 {
                capture("rain-snow");
            }
        }
        365..=435 => {
            game.simulation_seconds = 70. + f64::from(*frame - 364);
            if *frame == 435 {
                capture("moving");
            }
        }
        450 => {
            exit.send(AppExit::Success);
        }
        _ => {}
    }
}

const SKIES: [&str; 10] = [
    "cirrus",
    "cirrocumulus",
    "cirrostratus",
    "altocumulus",
    "altostratus",
    "nimbostratus",
    "stratus",
    "stratocumulus",
    "cumulus",
    "cumulonimbus",
];

// Keep the simulated interval between setting a clock and rendering the
// next frame constant, especially during the brief lightning flash.
fn weather_app(dir: &std::path::Path) -> App {
    let mut app = desktop_app(dir);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1. / 60.),
    ));
    app
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_puddles() {
    use voxorb_core::block_ids::block;
    let dir = output_directory();
    println!("Puddle captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.render_scale = 100;
    settings.fov_deg = 66.;
    settings.sun_shadows = false;
    settings.spawn_passive = false;
    let mut s = app.world_mut().resource_mut::<GameSession>();
    s.player.set_mode(GameMode::Spectator);
    (s.player.x, s.player.y, s.player.z) = (8.5, 141., 14.5);
    s.player.pitch = -0.38;
    s.player.yaw = 0.;
    s.world.ensure_chunk(0, 0);
    for z in 0..16 {
        for x in 0..16 {
            let ground = if x < 8 { block::SAND } else { block::STONE };
            s.world.set_block(x, 140, z, ground, 0);
            if x >= 9 && z < 8 {
                for dy in 0..(8 - z).min(x - 8).min(4) {
                    s.world.set_block(x, 141 + dy, z, block::STONE_BRICKS, 0);
                }
            }
        }
    }
    app.add_systems(
        Update,
        (|mut frame: Local<u32>,
          mut s: ResMut<GameSession>,
          mut ui: ResMut<UiState>,
          mut commands: Commands,
          out: Res<Output>,
          mut exit: EventWriter<AppExit>| {
            *frame += 1;
            ui.modal = ActiveModal::None;
            s.simulation_seconds = 24.;
            s.weather_mode = match *frame {
                1..=75 | 161..=180 => WeatherMode::Clear,
                121..=140 => WeatherMode::Cloud(CloudKind::Cumulonimbus),
                141..=160 => WeatherMode::Snow,
                _ => WeatherMode::Cloud(CloudKind::Nimbostratus),
            };
            if *frame == 96 {
                for x in 4..=6 {
                    for y in 141..=142 {
                        s.world.set_block(x, y, 7, block::PLANKS, 0);
                    }
                }
            }
            if *frame == 181 {
                // The glass is above the field of view and transmits skylight.
                for x in 2..14 {
                    for z in 8..16 {
                        s.world.set_block(x, 151, z, block::GLASS, 0);
                    }
                }
            }
            let name = match *frame {
                75 => "clear",
                95 => "rain",
                120 => "reflection",
                140 => "storm",
                160 => "snow",
                180 => "dry",
                205 => "sheltered",
                220 => {
                    exit.send(AppExit::Success);
                    return;
                }
                _ => return,
            };
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(out.0.join(format!("{name}.png"))));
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
    let rain = read("rain");
    let reflected = read("reflection");
    // The bottom edge of the wall is at row 300. With the same camera,
    // clock and no shadows, only its reflection can change the sand here.
    let changed = (330..550)
        .flat_map(|y| (200..540).map(move |x| (x, y)))
        .filter(|&(x, y)| rain.get_pixel(x, y)[2].abs_diff(reflected.get_pixel(x, y)[2]) > 12)
        .count();
    println!("Pixels reflecting the wall: {changed}");
    assert!(changed > 300);

    // Neutral stone takes on the blue of the sky in puddles. Even a few
    // bright rain streaks in front of the floor should not pass this test.
    let blue = |img: &image::RgbImage| {
        (330..660)
            .flat_map(|y| (650..1170).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let [r, _, b] = img.get_pixel(x, y).0;
                b > r.saturating_add(15)
            })
            .count()
    };
    let pools = blue(&reflected);
    assert!(pools > 1000 && blue(&read("storm")) > pools * 2);
    for name in ["clear", "snow", "dry", "sheltered"] {
        assert!(blue(&read(name)) < 100, "unexpected puddles in {name}");
    }
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_tropical_clouds() {
    use bevy::render::camera::RenderTarget;
    use voxorb_core::{eclipse::Vec3d, planet_frame::surface_coordinates};
    let dir = output_directory();
    println!("tropical images {}", dir.display());
    let mut app = weather_app(&dir);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let home = game.galaxy.home_system().clone();
    let ocean = home.find_body("p3").unwrap().clone();
    game.land_on_body(home, ocean);
    game.player.set_mode(GameMode::Spectator);
    game.player.y = 136.;
    // Six different storms, then successive snapshots of one southern system.
    let shots = [
        (0, 425),
        (0, 894),
        (0, 1460),
        (1, 190),
        (1, 1682),
        (1, 6580),
        (1, 2978),
        (1, 3012),
        (1, 3038),
        (1, 3064),
        (1, 3090),
        (1, 3115),
        (1, 3153),
        (1, 3177),
        (1, 3191),
        (1, 3215),
        (1, 3270),
        (1, 3330),
    ];
    let mut captures = shots.to_vec();
    if std::env::var_os("VOXORB_CYCLONE_TIMELAPSE").is_some() {
        let storm_at = |t| {
            game.cyclone_basins
                .at(&game.current_body, t, WeatherMode::Auto)[1]
        };
        let seed = storm_at(3153.).structure.seed;
        for time in (2900..3450).step_by(2) {
            if !shots.contains(&(1, time)) && storm_at(time as f64).structure.seed == seed {
                captures.push((1, time));
            }
        }
    }
    let mut index = 0;
    let mut frames = 0;
    app.add_systems(
        Last,
        move |mut commands: Commands,
              out: Res<Output>,
              mut exit: EventWriter<AppExit>,
              mut game: ResMut<GameSession>,
              mut ui: ResMut<UiState>,
              mut map: ResMut<MapView>,
              cameras: Query<&Camera>| {
            frames += 1;
            if index == captures.len() {
                if frames == 15 {
                    exit.send(AppExit::Success);
                }
                return;
            }
            let (slot, time) = captures[index];
            let body = &game.current_body;
            let storm = game.cyclone_basins.at(body, time as f64, WeatherMode::Auto)[slot];
            let p = storm.center;
            let (x, z) = surface_coordinates(
                Vec3d::new(p.x as f64, p.y as f64, p.z as f64),
                body.size_blocks as f64,
                None,
            );
            game.simulation_seconds = time as f64;
            game.player.x = x as f32;
            game.player.z = z as f32;
            ui.modal = ActiveModal::WeatherForecast;
            map.zoom = 1;
            map.layer = Layer::Satellite;
            assert!(frames < 500);
            if frames < 18 || map.texture.is_none() || (index == 0 && frames < 85) {
                return;
            }
            let camera = cameras
                .iter()
                .find(|c| c.order == -4 && c.is_active)
                .unwrap();
            let RenderTarget::Image(target) = &camera.target else {
                panic!("missing map")
            };
            println!("shot {time} {storm:?}");
            commands
                .spawn(Screenshot::image(target.clone()))
                .observe(save_to_disk(out.0.join(format!("storm-{time}.png"))));
            frames = 0;
            index += 1;
        },
    );
    assert!(!app.run().is_error());
    let brightness = |time: i32, half_width: u32| {
        let img = image::open(dir.join(format!("storm-{time}.png")))
            .unwrap()
            .into_rgb8();
        let x = img.width() / 2 - half_width;
        let y = img.height() / 2 - half_width;
        let tile = image::imageops::crop_imm(&img, x, y, 2 * half_width, 2 * half_width);
        tile.to_image()
            .pixels()
            .map(|p| u32::from(p[0]))
            .sum::<u32>()
            / (4 * half_width.pow(2))
    };
    // In the red channel, clear ocean in the eye is much darker than cloud.
    // Verify the small eye, the broader annular one, and the same system
    // opening, clouding over during replacement and reopening wider.
    for (_, time) in shots {
        assert!(brightness(time, 65) > 45, "missing cloud field at {time}");
    }
    assert!(brightness(894, 16) > brightness(1682, 16) + 60);
    assert!(brightness(3038, 5) > brightness(3153, 5) + 60);
    assert!(brightness(3177, 5) > brightness(3153, 5) + 25);
    assert!(brightness(3153, 12) > brightness(3215, 12) + 30);
    assert!(brightness(3270, 5) > brightness(3215, 5) + 40);
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_cyclones() {
    use crate::weather::{local_conditions, Sky};
    use voxorb_core::{eclipse::Vec3d, planet_frame::surface_coordinates};
    let dir = output_directory();
    println!("cyclone images {}", dir.display());
    let mut app = weather_app(&dir);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let home = game.galaxy.home_system().clone();
    let ocean = home.find_body("p3").unwrap().clone();
    game.land_on_body(home, ocean);
    game.player.set_mode(GameMode::Spectator);
    game.player.y = 126.;
    game.player.pitch = 0.05;
    // Find an actual sunlit eyewall, leaving the simulation in automatic mode.
    let time = (0..9000)
        .step_by(5)
        .find(|&sec| {
            let t = sec as f64;
            let c = game
                .cyclone_basins
                .at(&game.current_body, t, WeatherMode::Auto)[0];
            if c.strength < 0.99 || c.structure.opening < 0.995 {
                return false;
            }
            let east = Vec3::new(c.center.y, -c.center.x, 0.).normalize();
            let p = c.center + east * (c.structure.wind_radius * c.radius);
            let (x, z) = surface_coordinates(
                Vec3d::new(p.x as f64, p.y as f64, p.z as f64),
                game.current_body.size_blocks as f64,
                None,
            );
            if game
                .world
                .terrain
                .column_at(x as i32, z as i32)
                .under_water_depth
                < 6
            {
                return false;
            }
            game.player.x = x as f32;
            game.player.z = z as f32;
            game.simulation_seconds = t;
            game.update_astronomy();
            game.sun_factor > 0.75 && local_conditions(&game).sky() == Sky::TropicalCyclone
        })
        .unwrap() as f64;
    println!("Eyewall at {} {} time {time}", game.player.x, game.player.z);
    game.player.yaw = std::f32::consts::FRAC_PI_2;
    let mut frame = 0;
    app.add_systems(
        Last,
        move |mut commands: Commands,
              out: Res<Output>,
              mut exit: EventWriter<AppExit>,
              mut game: ResMut<GameSession>,
              mut ui: ResMut<UiState>,
              mut map: ResMut<MapView>| {
            frame += 1;
            game.simulation_seconds = time;
            ui.modal = if frame < 78 {
                ActiveModal::None
            } else {
                ActiveModal::WeatherForecast
            };
            let mut capture = |name: &str| {
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(out.0.join(format!("{name}.png"))));
            };
            match frame {
                76 => {
                    assert_eq!(game.weather.sky(), Sky::TropicalCyclone);
                    assert!(game.weather.precipitation > 0.95 && game.weather.wind.length() > 25.);
                    capture("eyewall");
                }
                93 => capture("month"),
                94 => {
                    map.zoom = 1;
                    map.layer = Layer::Satellite;
                }
                177 => {
                    assert!(map.texture.is_some());
                    capture("satellite");
                }
                178 => map.layer = Layer::Radar,
                197 => capture("radar"),
                215 => {
                    exit.send(AppExit::Success);
                }
                _ => {}
            }
        },
    );
    assert!(!app.run().is_error());
    for name in ["eyewall", "month", "satellite", "radar"] {
        assert!(dir.join(format!("{name}.png")).is_file());
    }
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_weather() {
    let dir = output_directory();
    println!("weather images {}", dir.display());
    let mut app = weather_app(&dir);
    app.add_systems(Last, weather_frames);
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let clear = read("fair");
    for name in SKIES {
        let sky = read(name);
        let pixels = (90..400)
            .flat_map(|y| (0..1280).map(move |x| (x, y)))
            .filter(|&(x, y)| sky.get_pixel(x, y)[0].abs_diff(clear.get_pixel(x, y)[0]) > 10)
            .count();
        println!("{name} changed {pixels} sky pixels");
        assert!(pixels > 1000, "missing {name} cloud");
    }
    // Against the dark cloud base the particle pass should draw bright
    // streaks and flakes. Rendering it before the cloud composite hid both.
    let bright = |name: &str, threshold| {
        let img = read(name);
        (80..195)
            .flat_map(|y| (0..1280).map(move |x| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y)[0] > threshold)
            .count()
    };
    assert!(bright("rain", 145) > 80);
    assert!(bright("snow", 160) > 80);
    assert!(bright("lightning", 210) > 1000);

    // From just above the deck, parallel rolls can have the same coverage
    // as broken banks. Check for broad openings too, below the limb and
    // above the controls overlay. Only count clouds brighter than the sea.
    let sky = read("upper-auto");
    let sea = read("upper-clear");
    let (cols, rows) = (40..1240, 220..560);
    let mut cloudy = 0;
    let mut open_rows = 0;
    for y in rows.clone() {
        let mut gap = 0;
        let mut widest = 0;
        for x in cols.clone() {
            if sky.get_pixel(x, y)[0].saturating_sub(sea.get_pixel(x, y)[0]) > 25 {
                cloudy += 1;
                gap = 0;
            } else {
                gap += 1;
                widest = widest.max(gap);
            }
        }
        open_rows += usize::from(widest >= cols.len() / 4);
    }
    let coverage = cloudy as f32 / (cols.len() * rows.len()) as f32;
    println!("stratocumulus coverage {coverage:.3}, rows with broad openings {open_rows}");
    assert!((0.10..0.65).contains(&coverage), "coverage {coverage}");
    assert!(
        open_rows > rows.len() / 2,
        "striped cloud deck: {open_rows} open rows"
    );
}

fn weather_frames(
    mut frame: Local<u32>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut s: ResMut<GameSession>,
    mut settings: ResMut<GameSettings>,
    mut ui: ResMut<UiState>,
) {
    *frame += 1;
    let mut capture = |name: &str| {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("{name}.png"))));
    };
    ui.modal = state::ActiveModal::None;
    s.simulation_seconds = if *frame < 286 { 24. } else { 105.6 };
    if *frame == 1 {
        s.player.set_mode(GameMode::Spectator);
        s.player.y = 137.;
        s.player.pitch = 0.42;
        s.player.yaw = 0.;
        settings.show_minimap = false;
        s.weather_mode = WeatherMode::Clear;
    }
    match *frame {
        65 => capture("fair"),
        66..=185 => {
            let n = (*frame - 66) as usize;
            s.weather_mode = WeatherMode::Cloud(CloudKind::ALL[n / 12]);
            if n % 12 == 11 {
                capture(SKIES[n / 12]);
            }
        }
        186 => {
            s.player.pitch = -0.13;
            s.weather_mode = WeatherMode::Cloud(CloudKind::Nimbostratus);
        }
        201 => capture("rain"),
        202 => s.weather_mode = WeatherMode::Snow,
        215 => capture("snow"),
        216..=227 => {
            s.weather_mode = WeatherMode::Cloud(CloudKind::Cumulonimbus);
            s.simulation_seconds =
                23. + voxorb_core::noise::hash3(2, 33, 8, s.current_body.seed) * 8.;
            if *frame == 227 {
                capture("lightning");
            }
        }
        228..=244 => {
            ui.modal = state::ActiveModal::Pause;
            if *frame == 242 {
                capture("menu");
            }
        }
        245 => {
            s.player.y = 226.;
            s.player.pitch = 0.07;
        }
        269 => capture("anvil"),
        270 => {
            s.player.y = 138.;
            s.weather_mode = WeatherMode::Cloud(CloudKind::Cirrostratus);
            s.update_astronomy();
            let (yaw, pitch) = voxorb_core::planet_frame::vector_heading(s.sun_dir);
            s.player.yaw = yaw as f32;
            s.player.pitch = pitch as f32;
        }
        285 => capture("halo"),
        286 => {
            // Automatic stratocumulus, 166 m above sea level over the ocean.
            s.player.x = -28577.38;
            s.player.y = 269.95;
            s.player.z = 13853.23;
            s.player.yaw = 2.74966;
            s.player.pitch = -0.4535;
            s.weather_mode = WeatherMode::Auto;
        }
        350 => {
            assert_eq!(s.weather.regime.dominant(), CloudKind::Stratocumulus);
            capture("upper-auto");
        }
        351 => s.weather_mode = WeatherMode::Clear,
        363 => capture("upper-clear"),
        378 => {
            exit.send(AppExit::Success);
        }
        _ => {}
    }
}

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_clouds() {
    let dir = output_directory();
    println!("cloud images {}", dir.display());
    let mut app = weather_app(&dir);
    app.add_systems(Last, cloud_frames);
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let compare = |a: &str, b: &str, area: [u32; 4], threshold: i32| {
        let clear = read(a);
        let cloudy = read(b);
        let [x0, y0, x1, y1] = area;
        let mut count = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let delta =
                    i32::from(cloudy.get_pixel(x, y)[0]) - i32::from(clear.get_pixel(x, y)[0]);
                count += usize::from(delta * threshold.signum() > threshold.abs());
            }
        }
        println!("{a} vs {b}: {count} changed pixels");
        count
    };
    for preset in ["low", "medium", "high"] {
        assert!(compare("clear", preset, [80, 60, 1200, 425], 25) > 5000);
    }
    assert!(compare("sunlit", "shaded", [50, 65, 1230, 630], -10) > 3000);
    assert!(compare("bare", "planet", [480, 235, 800, 525], 25) > 1000);

    // A naturally dry afternoon should match the disabled volume, with
    // neither residual wisps nor cloud shadows at the morning viewpoint.
    assert!(compare("sunny-reference", "sunny", [80, 60, 1200, 425], 8) < 100);
    assert!(compare("sunny-reference", "sunny", [80, 620, 1200, 740], -12) < 1500);

    // Look obliquely along the limb. Count cloud edges as well as coverage:
    // a tiled sheet of tiny puffs can have the same area as a large bank.
    let reference = read("oblique-reference");
    let oblique = read("oblique");
    let mut cloudy = 0;
    let mut edges = 0;
    for y in 105..557 {
        let mut prev = false;
        for x in 50..895 {
            let cloud =
                oblique.get_pixel(x, y)[0].saturating_sub(reference.get_pixel(x, y)[0]) > 25;
            cloudy += usize::from(cloud);
            edges += usize::from(cloud != prev);
            prev = cloud;
        }
    }
    let rows = 557 - 105;
    let pixels = rows * (895 - 50);
    assert!(
        (pixels / 20..pixels / 2).contains(&cloudy),
        "cloudy pixels {cloudy}/{pixels}"
    );
    assert!(edges < 20 * rows, "fragmented banks: {edges} crossings");
}

fn cloud_frames(
    mut frame: Local<u32>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
    mut s: ResMut<GameSession>,
    mut settings: ResMut<GameSettings>,
    mut ui: ResMut<UiState>,
) {
    *frame += 1;
    ui.modal = state::ActiveModal::None;
    s.simulation_seconds = if (211..233).contains(&*frame) {
        90.
    } else {
        12.
    };
    let mut capture = |name: &str| {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(out.0.join(format!("{name}.png"))));
    };
    match *frame {
        1 => {
            settings.show_minimap = false;
            s.player.set_mode(GameMode::Spectator);
            s.player.y = 145.;
            s.player.pitch = 0.38;
            s.player.yaw = 0.;
            s.current_body.config.atmosphere.has_clouds = false;
        }
        65 => capture("clear"),
        66 => s.current_body.config.atmosphere.has_clouds = true,
        78 => capture("medium"),
        79 => settings.apply_quality(GraphicsQuality::Low),
        92 => capture("low"),
        93 => settings.apply_quality(GraphicsQuality::High),
        125 => capture("high"),
        126 => {
            settings.apply_quality(GraphicsQuality::Medium);
            s.player.y = 160.;
            s.player.pitch = -1.0;
        }
        156 => capture("shaded"),
        157 => s.current_body.config.atmosphere.has_clouds = false,
        164 => capture("sunlit"),
        165 => {
            s.current_body.config.atmosphere.has_clouds = true;
            s.player.y = 193.;
            s.player.pitch = -0.14;
        }
        188 => capture("inside"),
        189 => s.player.y = 249.,
        210 => capture("above"),
        211 => {
            s.player.y = 145.;
            s.player.pitch = 0.38;
        }
        221 => capture("sunny"),
        222 => s.current_body.config.atmosphere.has_clouds = false,
        232 => capture("sunny-reference"),
        233 => {
            s.current_body.config.atmosphere.has_clouds = true;
            let system = s.current_system.clone();
            let planet = s.current_body.clone();
            s.warp_to_orbit(system, planet);
            s.space.observation_rate = Some(0);
        }
        299 => capture("planet"),
        300 | 311 | 338 => {
            let id = s.current_body.id.clone();
            let body = s
                .current_system
                .planets
                .iter_mut()
                .find(|b| b.id == id)
                .unwrap();
            body.config.atmosphere.has_clouds = *frame == 311;
        }
        310 => capture("bare"),
        312 => {
            use voxorb_core::{
                eclipse::Vec3d,
                orbits::body_orientation,
                planet_frame::{surface_to_space, Pose},
                space_navigation::space_planet_position,
            };
            let body = &s.current_body;
            let sys = &s.current_system;
            let center = space_planet_position(sys, body, s.simulation_seconds);
            let q = body_orientation(sys, body, s.simulation_seconds);
            let pose = surface_to_space(
                body,
                center,
                Pose {
                    x: 8.5,
                    y: 1800.,
                    z: 8.5,
                    yaw: 0.,
                    pitch: -0.85,
                    roll: 1.2,
                },
                Some(q),
            );
            s.space.pos = Vec3d::new(pose.x, pose.y, pose.z);
            s.space.yaw = pose.yaw;
            s.space.pitch = pose.pitch;
            s.space.roll = pose.roll;
            s.space.nearest_clearance = 1.;
        }
        337 => capture("oblique"),
        350 => capture("oblique-reference"),
        361 => {
            exit.send(AppExit::Success);
        }
        _ => {}
    }
}
