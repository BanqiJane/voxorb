use crate::{
    launch::Launch,
    state::{GameSession, SceneMode, UiState},
};
use std::{fs, io, path::PathBuf};
use voxorb_core::{
    block_ids::{block, item},
    blocks::ItemStack,
    planets::Generation,
    player::GameMode,
    shapes::BlockAccess,
    voyage::VoyageStore,
};

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/session-tests")
            .join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir.join("voyages.json"))
    }

    pub(super) fn options(&self) -> Launch {
        let mut opts = Launch::default();
        opts.save = self.0.clone();
        opts
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.0.with_added_extension("lock"));
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

#[test]
fn weather_follows_climate_and_respects_orbit() {
    use crate::weather::{local_conditions, CloudKind, WeatherMode};
    let file = Scratch::new("weather-climate");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.weather_mode = WeatherMode::Cloud(CloudKind::Nimbostratus);
    game.player.x = 8.5;
    game.player.z = 8.5;
    let rain = local_conditions(&game);
    assert!(rain.precipitation > 0. && !rain.snow);
    game.player.z = game.current_body.size_blocks as f32 * 0.5;
    let snow = local_conditions(&game);
    assert!(snow.precipitation > 0. && snow.snow);
    assert_eq!(snow.below(300.), 0.);
    game.scene = SceneMode::Space;
    assert_eq!(local_conditions(&game).precipitation, 0.);
}

#[test]
fn rain_hardens_only_exposed_cement_below_the_clouds() {
    use crate::weather::{apply_precipitation, CloudKind, WeatherMode};
    use voxorb_core::dyes::Dye;
    let file = Scratch::new("rain-cement");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    (game.player.x, game.player.z) = (8.5, 8.5);
    game.world.ensure_chunk(1, 0);
    let dye = Dye::Orange;
    for x in [5, 6, 7, 8, 16] {
        game.world.set_block(x, 150, 8, dye.cement(), 0);
    }
    game.world.set_block(5, 154, 8, block::GLASS, 0);
    game.world.set_block(6, 154, 8, block::LEAVES, 0);
    game.world.set_block(7, 151, 8, block::CEMENT, 0);
    game.world.set_block(8, 151, 8, block::TORCH, 0);
    game.world.set_block(9, 220, 8, block::CEMENT, 0);
    for mode in [WeatherMode::Clear, WeatherMode::Snow] {
        game.weather_mode = mode;
        apply_precipitation(&mut game, (0, 0), 1);
        assert_eq!(game.world.get_block(8, 150, 8), dye.cement());
    }
    game.weather_mode = WeatherMode::Cloud(CloudKind::Nimbostratus);
    apply_precipitation(&mut game, (0, 0), 2);
    for x in [5, 6, 7] {
        assert_eq!(game.world.get_block(x, 150, 8), dye.cement());
    }
    assert_eq!(game.world.get_block(7, 151, 8), block::CONCRETE);
    assert_eq!(game.world.get_block(8, 150, 8), dye.concrete());
    assert_eq!(game.world.get_block(8, 151, 8), block::TORCH);
    assert_eq!(game.world.get_block(9, 220, 8), block::CEMENT);
    assert_eq!(game.world.get_block(16, 150, 8), dye.concrete());
    game.world.set_block(5, 154, 8, block::AIR, 0);
    apply_precipitation(&mut game, (0, 0), 3);
    assert_eq!(game.world.get_block(5, 150, 8), dye.concrete());
}

#[test]
fn only_snowfall_builds_persistent_layers_around_the_player() {
    use crate::weather::{apply_precipitation, CloudKind, WeatherMode};
    let file = Scratch::new("snowfall");
    let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.x = 8.5;
    game.player.y = 201.;
    game.player.z = 8.5;
    for x in 0..16 {
        for z in 0..16 {
            game.world.set_block(x, 200, z, block::STONE, 0);
        }
    }
    let count = |game: &GameSession, id| {
        (0..256)
            .filter(|i| game.world.get_block(i % 16, 201, i / 16) == id)
            .count()
    };
    for mode in [
        WeatherMode::Clear,
        WeatherMode::Cloud(CloudKind::Nimbostratus),
    ] {
        game.weather_mode = mode;
        apply_precipitation(&mut game, (0, 0), 0);
        assert_eq!(count(&game, block::AIR), 256);
    }
    game.weather_mode = WeatherMode::Snow;
    // At the manual snowfall rate, about 39% of the floor has snow after a minute.
    let minute = 60 * 4;
    for batch in 0..minute {
        apply_precipitation(&mut game, (0, 0), batch);
    }
    let covered = count(&game, block::SNOW_LAYER);
    assert!(
        (70..130).contains(&covered),
        "snow on {covered} of 256 cells"
    );
    assert_eq!(count(&game, block::SNOW), 0);
    for batch in minute..9_000 {
        apply_precipitation(&mut game, (0, 0), batch);
    }
    assert!(count(&game, block::SNOW) > 200);
    assert_eq!(game.world.get_block(8, 201, 8), block::AIR);
    assert_eq!(game.world.get_block(8, 202, 8), block::AIR);
    let snow = count(&game, block::SNOW);
    game.save(&settings, &UiState::default()).unwrap();
    drop(game);
    let (loaded, _) = GameSession::bootstrap(&file.options()).unwrap();
    assert_eq!(count(&loaded, block::SNOW), snow);
    assert_eq!(loaded.weather_mode, WeatherMode::Auto);
}

#[test]
fn forecast_matches_local_weather_through_the_end_of_a_solar_month() {
    use crate::weather::{
        forecast::{glance, Forecast, DAYS, PER_DAY, PER_HOUR},
        local_conditions, CloudKind, Sky, WeatherMode,
    };
    use voxorb_core::orbits::solar_day_period;
    let file = Scratch::new("weather-forecast");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.x = -28577.38;
    game.player.z = 13853.23;
    game.simulation_seconds = 105.6;
    let start = game.simulation_seconds;
    let period = solar_day_period(&game.current_system, &game.current_body);
    let forecast = Forecast::new(&game);
    assert_eq!(game.simulation_seconds, start);
    assert!(forecast.current(&game));
    assert_eq!(DAYS, 30);
    assert_eq!(forecast.samples.len(), 30 * PER_DAY + 1);
    assert_eq!(
        forecast.samples[0].regime.dominant(),
        CloudKind::Stratocumulus
    );
    assert_eq!(
        glance(&game),
        [0, 6, 12, 18].map(|h| forecast.samples[h * PER_HOUR].sky())
    );
    let first_rain = forecast.precipitation_change().unwrap();
    let mut map = crate::weather::maps::MapView::default();
    assert!(forecast.samples[first_rain].sky().wet());
    assert!(forecast.summary[first_rain / PER_DAY].wet());
    for index in [
        0,
        1,
        PER_HOUR,
        first_rain,
        PER_DAY,
        14 * PER_DAY + 3,
        30 * PER_DAY,
    ] {
        game.simulation_seconds = start + period * index as f64 / PER_DAY as f64;
        let actual = local_conditions(&game);
        map.time = game.simulation_seconds;
        let (_, reading) = map.inspect(&game, bevy::math::Vec2::splat(0.5));
        assert_eq!(reading.sky(), actual.sky());
        assert_eq!(reading.precipitation, actual.precipitation);
        let expected = forecast.samples[index];
        assert_eq!(actual.sky(), expected.sky());
        assert_eq!(actual.regime.dominant(), expected.regime.dominant());
        assert_eq!(actual.wind, expected.wind);
        let (h, m) = game.local_time();
        assert_eq!(forecast.clock(index), format!("{h:02}:{m:02}"));
    }
    assert!(!forecast.current(&game));
    game.simulation_seconds = start;
    game.player.z = game.current_body.size_blocks as f32 * 0.5;
    assert!(!forecast.current(&game));
    let polar = Forecast::new(&game);
    assert!(polar.summary.contains(&Sky::Snow));
    assert!(!polar
        .samples
        .iter()
        .any(|c| matches!(c.sky(), Sky::Rain | Sky::Storm)));
    game.weather_mode = WeatherMode::Clear;
    assert!(!polar.current(&game));
    assert_eq!(Forecast::new(&game).summary, [Sky::Clear; DAYS]);
    game.weather_mode = WeatherMode::Snow;
    let snow = Forecast::new(&game);
    assert_eq!(snow.summary, [Sky::Snow; DAYS]);
    assert_eq!(snow.precipitation_change(), None);
    game.current_body.config.atmosphere.has_atmosphere = false;
    assert!(Forecast::new(&game)
        .samples
        .iter()
        .all(|c| !c.regime.enabled));
}

#[test]
fn weather_tablet_selects_day_thirty_and_returns_to_now() {
    use bevy_egui::egui;
    let file = Scratch::new("weather-tablet");
    let (game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let ctx = egui::Context::default();
    let mut tablet = crate::ui::forecast::Tablet::default();
    let mut chart = crate::weather::maps::MapView::default();
    let mut frame = |events| {
        let mut closed = false;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960., 720.),
                )),
                events,
                ..Default::default()
            },
            |ctx| closed = tablet.show(ctx, &game, &mut chart),
        );
        let labels = output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        (closed, labels)
    };
    let mut click = |target: &str| {
        let pos = frame(vec![])
            .1
            .into_iter()
            .find(|(label, _)| label == target)
            .unwrap()
            .1;
        let input = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        frame(input(true));
        frame(input(false))
    };
    assert!(click("第 30 天")
        .1
        .iter()
        .any(|(t, _)| t.contains("29 至 30 天后")));
    assert!(click("卫星云图")
        .1
        .iter()
        .any(|(t, _)| t.contains("+696 小时")));
    assert!(click("播放").1.iter().any(|(t, _)| t.contains("预报时刻")));
    assert!(click("雨雪雷达")
        .1
        .iter()
        .any(|(t, _)| t.contains("降水回波")));
    assert!(click("暂停").1.iter().any(|(t, _)| t.contains("+696 小时")));
    assert!(click("近地").1.iter().any(|(t, _)| t.contains("4096 格")));
    assert!(click("实况").1.iter().any(|(t, _)| t.contains("实时观测")));
    click("30 天预报");
    click("第 30 天");
    assert!(click("回到现在")
        .1
        .iter()
        .any(|(t, _)| t.contains("未来 24 小时")));
    assert!(click("关闭  Esc").0);
}

#[test]
fn pause_tabs_and_local_time_buttons_work_without_resuming_play() {
    use crate::state::{ActiveModal, PauseTab};
    use bevy_egui::egui;

    let file = Scratch::new("pause-menu");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    assert!(!settings.auto_jump);
    assert!(!settings.keep_inventory && !settings.show_sound_captions);
    let mut ui = UiState {
        modal: ActiveModal::Pause,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let mut click = |label: &str, game: &mut GameSession, ui: &mut UiState| {
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280., 760.),
                )),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                crate::ui::draw_pause_menu(ctx, game, &mut settings, ui, None)
            })
        };
        // Let the anchored window settle before locating the button by its visible caption.
        frame(vec![]);
        let pos = frame(vec![])
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing button: {label}"));
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    };

    click("自动天气", &mut game, &mut ui);
    click("晴空", &mut game, &mut ui);
    assert_eq!(game.weather_mode, crate::weather::WeatherMode::Clear);
    click("晴空", &mut game, &mut ui);
    click("自动天气", &mut game, &mut ui);
    assert_eq!(game.weather_mode, crate::weather::WeatherMode::Auto);
    game.player.x = -31842.5;
    game.player.z = 0.0;
    for (label, hour) in [
        ("早晨 07:00", 7),
        ("中午 12:00", 12),
        ("傍晚 18:00", 18),
        ("深夜 00:00", 0),
    ] {
        let before = game.simulation_seconds;
        click(label, &mut game, &mut ui);
        assert_eq!(ui.modal, ActiveModal::Pause);
        assert_eq!(game.local_time(), (hour, 0));
        assert!((0.0..300.0).contains(&(game.simulation_seconds - before)));
        assert_eq!((game.player.x, game.player.z), (-31842.5, 0.0));
        assert!(game.save_pending);
        match hour {
            7 => assert!(game.sun_dir.x > 0.8 && game.sun_dir.y > 0.1),
            12 => assert!(game.sun_dir.y > 0.85),
            18 => assert!(game.sun_dir.x < -0.8 && game.sun_dir.y.abs() < 0.1),
            _ => assert!(game.sun_dir.y < -0.85 && game.sun_factor < 0.2),
        }
    }
    click("画面", &mut game, &mut ui);
    assert_eq!(ui.pause_tab, PauseTab::Graphics);
    click("声音", &mut game, &mut ui);
    assert_eq!(ui.pause_tab, PauseTab::Audio);
    click("试听音效", &mut game, &mut ui);
    assert_eq!(game.sounds.pop(), Some(crate::audio::Cue::Craft));
    game.save_pending = false;
    click("静音", &mut game, &mut ui);
    assert!(game.save_pending);
    game.save_pending = false;
    click("声音字幕", &mut game, &mut ui);
    assert!(game.save_pending);
    click("试听音效", &mut game, &mut ui);
    assert!(game.sounds.is_empty());
    click("地图与传送", &mut game, &mut ui);
    assert_eq!(ui.pause_tab, PauseTab::Map);
    click("存档", &mut game, &mut ui);
    assert_eq!(ui.pause_tab, PauseTab::Save);
    click("重置当前地表", &mut game, &mut ui);
    assert!(ui.confirm_reset_surface);
    click("游戏", &mut game, &mut ui);
    assert!(!ui.confirm_reset_surface);
    click("返回游戏 (Esc)", &mut game, &mut ui);
    assert_eq!(ui.modal, ActiveModal::None);

    // The save page should offer the previous surface as soon as we leave it.
    let other = game.current_system.find_body("p4").unwrap().clone();
    game.land_on_body(game.current_system.clone(), other);
    ui.modal = ActiveModal::Pause;
    click("存档", &mut game, &mut ui);
    click("进入", &mut game, &mut ui);
    assert_eq!(game.current_body.id, "p2");
    assert_eq!(ui.modal, ActiveModal::None);

    ui.modal = ActiveModal::Pause;
    click("游戏", &mut game, &mut ui);
    game.save_pending = false;
    click("自动跳跃", &mut game, &mut ui);
    assert!(game.save_pending);
    game.save_pending = false;
    click("死亡不掉落", &mut game, &mut ui);
    assert!(game.save_pending && settings.auto_jump && settings.keep_inventory);
    game.save(&settings, &ui).unwrap();
    let (_, restored) = GameSession::bootstrap(&file.options()).unwrap();
    assert!(restored.auto_jump);
    assert!(restored.keep_inventory && restored.show_sound_captions);
    assert!(restored.audio.muted);
}

#[test]
fn hostile_spawning_defaults_off_and_requires_confirmation_to_enable() {
    use crate::state::{ActiveModal, GameSettings};
    use bevy_egui::egui;

    let file = Scratch::new("hostile-spawn-confirm");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    assert!(!settings.spawn_hostile);
    assert!(!game.mobs.spawn_hostile);
    let mut ui = UiState {
        modal: ActiveModal::Pause,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let click =
        |label: &str, game: &mut GameSession, settings: &mut GameSettings, ui: &mut UiState| {
            let mut frame = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280., 760.),
                    )),
                    events,
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    crate::ui::draw_pause_menu(ctx, game, settings, ui, None)
                })
            };
            frame(vec![]);
            let pos = frame(vec![])
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing control: {label}"));
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };

    // Checking the box only opens a confirmation prompt; it stays off until confirmed.
    click("敌对生物生成", &mut game, &mut settings, &mut ui);
    assert!(ui.confirm_hostile_spawn);
    assert!(!settings.spawn_hostile);

    // Cancelling leaves it off.
    click("取消", &mut game, &mut settings, &mut ui);
    assert!(!ui.confirm_hostile_spawn);
    assert!(!settings.spawn_hostile);

    // Confirming enables it.
    click("敌对生物生成", &mut game, &mut settings, &mut ui);
    assert!(ui.confirm_hostile_spawn);
    assert!(!settings.spawn_hostile);
    click("确认开启", &mut game, &mut settings, &mut ui);
    assert!(!ui.confirm_hostile_spawn);
    assert!(settings.spawn_hostile);

    // Turning it off takes effect immediately without confirmation.
    click("敌对生物生成", &mut game, &mut settings, &mut ui);
    assert!(!ui.confirm_hostile_spawn);
    assert!(!settings.spawn_hostile);
}

#[test]
fn local_hour_follows_polar_longitude_and_moon_days_and_survives_reload() {
    let file = Scratch::new("local-hour");
    let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.z = game.current_body.size_blocks as f32;
    game.set_local_hour(12);
    assert!(game.sun_dir.y > 0.85);
    let noon = game.simulation_seconds;
    game.set_local_hour(12);
    assert!((game.simulation_seconds - noon).abs() < 1e-9);
    game.save(&settings, &UiState::default()).unwrap();
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    assert_eq!(game.local_time(), (12, 0));
    assert!(game.sun_dir.y > 0.85);
    let sys = game.current_system.clone();
    for moon in sys.planet_moons("p2") {
        game.land_on_body(sys.clone(), moon.clone());
        game.player.z = 0.0;
        for hour in [18, 0, 7, 12] {
            game.set_local_hour(hour);
            assert_eq!(game.local_time(), (hour, 0));
            match hour {
                12 => assert!(game.sun_dir.y > 0.7),
                0 => assert!(game.sun_dir.y < -0.7),
                7 => assert!(game.sun_dir.x > 0.7),
                _ => assert!(game.sun_dir.x < -0.7),
            }
        }
    }
    game.launch_to_space();
    let before = game.simulation_seconds;
    game.set_local_hour(0);
    assert_eq!(game.simulation_seconds, before);
}

#[test]
fn spectator_fog_follows_the_camera_and_respects_open_shafts() {
    use crate::voxel_render::underground_blend;
    use bevy::prelude::Vec3;
    use voxorb_core::terrain_common::HEIGHT;

    let file = Scratch::new("spectator-fog");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let (x, z) = (-116, -620);
    let surface = game.world.terrain.height_at(x, z) + 1;
    let camera = |depth| Vec3::new(x as f32 + 0.8, (surface - depth) as f32, z as f32 + 0.4);
    game.player.set_mode(GameMode::Spectator);
    assert_eq!(underground_blend(&game, camera(8)), 1.);
    game.world.ensure_chunk(-8, -39);
    assert_eq!(underground_blend(&game, camera(0)), 0.);
    assert_eq!(underground_blend(&game, camera(2)), 0.5);
    assert_eq!(underground_blend(&game, camera(8)), 1.);
    for mode in [GameMode::Creative, GameMode::Survival] {
        game.player.set_mode(mode);
        assert_eq!(underground_blend(&game, camera(8)), 0.);
    }
    game.player.set_mode(GameMode::Spectator);
    for y in surface - 8..HEIGHT {
        game.world.set_block(x, y, z, block::AIR, 0);
    }
    game.world.relight_dirty();
    assert_eq!(underground_blend(&game, camera(8)), 0.);
}

#[test]
fn reversing_a_view_distance_change_keeps_the_surface_covered() {
    use crate::{
        distant::DistantTerrain,
        state::GameSettings,
        voxel_render::{stream_and_mesh_chunks, VoxelMaterials},
    };
    use bevy::prelude::*;
    use std::time::{Duration, Instant};
    use voxorb_core::terrain_common::CHUNK;

    let file = Scratch::new("stream");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.x = -0.5;
    game.player.z = 0.5;
    settings.render_distance = 3;
    settings.distant_distance = 12;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .init_resource::<Assets<Mesh>>()
        .init_resource::<VoxelMaterials>()
        .init_resource::<DistantTerrain>()
        .insert_resource(game)
        .insert_resource(settings)
        .add_systems(Update, stream_and_mesh_chunks);
    let settle = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            app.update();
            let game = app.world().resource::<GameSession>();
            if game.chunk_entities.len() == 49 && app.world().resource::<DistantTerrain>().ready() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "terrain streaming did not finish"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    settle(&mut app);
    // Reverse before a worker's first replacement can be uploaded. Also fly
    // across a negative chunk boundary and turn back on the next frame.
    for (radius, offset) in [(2, 0), (3, 0), (3, -1), (3, 0)] {
        app.world_mut()
            .resource_mut::<GameSettings>()
            .render_distance = radius;
        app.world_mut().resource_mut::<GameSession>().player.x = (offset * CHUNK) as f32 - 0.5;
        app.update();
        let game = app.world().resource::<GameSession>();
        let distant = app.world().resource::<DistantTerrain>();
        for z in -3..=3 {
            for x in -4..=2 {
                let key = game.world.chunk_key(x, z);
                assert!(
                    game.chunk_entities.contains_key(&key) || distant.covers(IVec2::new(x, z)),
                    "missing surface at {x}, {z} for radius {radius}, offset {offset}"
                );
            }
        }
    }
    settle(&mut app);
}

#[test]
fn released_fish_follow_their_pond_across_saves_and_world_changes() {
    use voxorb_core::mobs::FishSpecies;
    let file = Scratch::new("fish-pond");
    let opts = file.options();
    let (mut game, mut settings) = GameSession::bootstrap(&opts).unwrap();
    let fish = FishSpecies::Clownfish;
    settings.spawn_passive = false;
    game.world.set_block(8, 200, 8, block::WATER, 0);
    assert!(game.mobs.release_fish(&game.world, fish, (8, 200, 8)));
    game.player
        .inventory
        .add(FishSpecies::Herring.bucket(), 1, None);
    game.save(&settings, &UiState::default()).unwrap();
    drop(game);
    let (mut game, _) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(
        game.player
            .inventory
            .count_of(FishSpecies::Herring.bucket()),
        1
    );
    assert_eq!(game.mobs.kept_fish().len(), 1);
    let sys = game.current_system.clone();
    let home = game.current_body.clone();
    game.land_on_body(sys.clone(), sys.find_body("p4").unwrap().clone());
    assert!(game.mobs.kept_fish().is_empty());
    game.land_on_body(sys, home);
    assert_eq!(
        game.mobs
            .catch_fish(&game.world, [8.5, 202., 8.5], [0., -1., 0.]),
        Some(fish)
    );
    assert!(game.mobs.kept_fish().is_empty());
}

#[test]
fn warp_save_resume_switch_and_reset_keep_surfaces_isolated() {
    let file = Scratch::new("warp");
    let opts = file.options();
    let (mut game, mut settings) = GameSession::bootstrap(&opts).unwrap();
    let mut ui = UiState::default();
    assert!(game.player.inventory.slots.iter().all(Option::is_none));
    game.player.set_mode(GameMode::Creative);
    game.player.inventory.add(item::COPPER_INGOT, 6, None);
    game.player.roll = 0.32;
    game.world.set_block(8, 200, 8, block::ALUMINUM_BLOCK, 0);
    settings.render_distance = 3;
    let sys = game.current_system.clone();
    let home = game.current_body.clone();
    let target = sys.find_body("p4").unwrap().clone();
    game.warp_to_orbit(sys.clone(), target.clone());
    game.space.roll = 0.5;
    ui.held_cursor = Some(ItemStack::new(item::IRON_AXE, 1, Some(12)));
    game.save(&settings, &ui).unwrap();
    let region = &game.store.galaxies["12345"];
    assert_eq!(region.current.body_id, "p2");
    assert!(region.surfaces.contains_key("home/p2"));
    assert!(!region.surfaces.contains_key("home/p4"));
    drop(game);

    let (mut game, settings) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(game.scene, SceneMode::Space);
    assert_eq!(game.space.roll, 0.5);
    assert_eq!(settings.render_distance, 3);
    assert_eq!(game.player.inventory.count_of(item::IRON_AXE), 1);
    let ui = UiState::default();
    game.land_on_body(sys.clone(), target.clone());
    assert_ne!(game.world.get_block(8, 200, 8), block::ALUMINUM_BLOCK);
    game.world.set_block(8, 200, 8, block::COPPER_BLOCK, 0);
    game.land_on_body(sys.clone(), home.clone());
    assert_eq!(game.world.get_block(8, 200, 8), block::ALUMINUM_BLOCK);
    assert_eq!(game.player.roll, 0.32);
    game.reset_current_surface();
    assert_ne!(game.world.get_block(8, 200, 8), block::ALUMINUM_BLOCK);
    game.save(&settings, &ui).unwrap();
    game.land_on_body(sys.clone(), target);
    assert_eq!(game.world.get_block(8, 200, 8), block::COPPER_BLOCK);
    assert_eq!(game.player.inventory.count_of(item::COPPER_INGOT), 6);
    game.save(&settings, &ui).unwrap();
    let (restored, _) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(restored.current_body.id, "p4");
    assert_eq!(restored.world.get_block(8, 200, 8), block::COPPER_BLOCK);
}

#[test]
fn region_visits_follow_the_surface_across_saves_and_resets() {
    let file = Scratch::new("region-visits");
    let opts = file.options();
    let (mut game, mut settings) = GameSession::bootstrap(&opts).unwrap();
    assert!(!settings.avoid_visited_regions);
    let name = "热带雨林";
    let (x, z) = (game.player.x, game.player.z);
    let first = game.world.teleport_to_region(x, z, name, false).unwrap();
    (game.player.x, game.player.y, game.player.z) = first.position;
    settings.avoid_visited_regions = true;
    let system = game.current_system.clone();
    let home = game.current_body.clone();
    game.land_on_body(system.clone(), system.find_body("p4").unwrap().clone());
    game.save(&settings, &UiState::default()).unwrap();
    drop(game);

    let (mut game, settings) = GameSession::bootstrap(&opts).unwrap();
    assert!(settings.avoid_visited_regions);
    let surfaces = &game.store.galaxies["12345"].surfaces;
    assert!(surfaces["home/p2"].region_visits.contains_key(name));
    assert!(!surfaces["home/p4"].region_visits.contains_key(name));
    game.land_on_body(system, home);
    let next = game.world.teleport_to_region(x, z, name, true).unwrap();
    assert_ne!(next.position, first.position);
    assert!(!next.new_round);
    game.reset_current_surface();
    let fresh = game.world.teleport_to_region(x, z, name, true).unwrap();
    assert_eq!(fresh.position, first.position);
}

#[test]
fn stale_revision_and_invalid_json_cannot_replace_a_save() {
    let file = Scratch::new("revision");
    let mut first = VoyageStore::new(30);
    let mut second = first.clone();
    first.save_to_file(&file.0).unwrap();
    assert_eq!(
        second.save_to_file(&file.0).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let mut other = VoyageStore::new(42);
    other.save_to_file(&file.0).unwrap();
    assert_eq!(
        VoyageStore::load_from_file(&file.0).unwrap().galaxies.len(),
        2
    );
    fs::write(&file.0, b"{oops").unwrap();
    assert!(GameSession::bootstrap(&file.options()).is_err());
    assert!(other.save_to_file(&file.0).is_err());
    assert_eq!(fs::read(&file.0).unwrap(), b"{oops");
}

#[test]
fn debug_runs_start_fresh_and_keep_all_prior_saves() {
    let normal = Scratch::new("debug-runs");
    let mut opts = Launch::parse(["--debug".into()]).unwrap().unwrap();
    opts.save = normal.0.clone();
    // An unreadable default save must neither prevent a test run nor be replaced.
    fs::write(&normal.0, b"untouched").unwrap();
    let (mut first, settings) = GameSession::bootstrap(&opts).unwrap();
    let first_file = Scratch(first.save_path.clone());
    assert!(first_file.0.is_file());
    assert!(settings.show_f3);
    let spawn = first.player.x;
    first.player.x += 17.0;
    first.player.inventory.add(item::COPPER_INGOT, 6, None);
    first.world.set_block(8, 200, 8, block::ALUMINUM_BLOCK, 0);
    first.save(&settings, &UiState::default()).unwrap();
    drop(first);

    let (second, settings) = GameSession::bootstrap(&opts).unwrap();
    let second_file = Scratch(second.save_path.clone());
    assert_ne!(first_file.0, second_file.0);
    let root = normal.0.with_file_name("debug");
    assert!(first_file.0.starts_with(&root) && second_file.0.starts_with(&root));
    assert!(settings.show_f3);
    assert_eq!(second.galaxy.seed, 12345);
    assert_eq!(second.current_body.id, "p2");
    assert_eq!(
        second.world.terrain.config.generation,
        Generation::DeepOceans
    );
    assert_eq!(second.player.x, spawn);
    assert!(second.player.inventory.slots.iter().all(Option::is_none));
    assert_ne!(second.world.get_block(8, 200, 8), block::ALUMINUM_BLOCK);
    let fresh = VoyageStore::load_from_file(&second_file.0).unwrap();
    assert_eq!(fresh.galaxies["12345"].generation, Generation::DeepOceans);
    assert_eq!(fs::read(&normal.0).unwrap(), b"untouched");

    let (restored, _) = GameSession::bootstrap(&first_file.options()).unwrap();
    assert_eq!(restored.player.x, spawn + 17.0);
    assert_eq!(restored.player.inventory.count_of(item::COPPER_INGOT), 6);
    assert_eq!(restored.world.get_block(8, 200, 8), block::ALUMINUM_BLOCK);
    drop((first_file, second_file));
    fs::remove_dir(root).unwrap();
}

#[test]
fn existing_desktop_saves_keep_their_terrain_when_adding_a_new_galaxy() {
    let file = Scratch::new("generation");
    let old = r#"{"v":1,"latest_seed":12345,"galaxies":{"12345":{
        "revision":2,"simulation_seconds":0.0,
        "current":{"system_id":"home","body_id":"p2"}
    }}}"#;
    fs::write(&file.0, old).unwrap();
    let (old_session, _) = GameSession::bootstrap(&file.options()).unwrap();
    assert_eq!(
        old_session.world.terrain.config.generation,
        Generation::Legacy
    );
    let mut opts = file.options();
    opts.seed = Some(42);
    let (mut new_session, settings) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(
        new_session.world.terrain.config.generation,
        Generation::DeepOceans
    );
    new_session.save(&settings, &UiState::default()).unwrap();
    let store = VoyageStore::load_from_file(&file.0).unwrap();
    assert_eq!(store.galaxies["12345"].generation, Generation::Legacy);
    assert_eq!(store.galaxies["42"].generation, Generation::DeepOceans);
}

#[test]
fn import_does_not_overwrite_existing_progress() {
    let file = Scratch::new("import");
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../voxorb_core/tests/fixtures/web-v1.json");
    VoyageStore::import_web(&source, &file.0).unwrap();
    assert!(VoyageStore::import_web(&source, &file.0).is_err());
    let (game, settings) = GameSession::bootstrap(&file.options()).unwrap();
    assert_eq!(game.world.terrain.config.generation, Generation::Legacy);
    assert_eq!(game.player.z, 76840.5);
    assert_eq!(game.player.inventory.count_of(item::COPPER_INGOT), 6);
    assert!(!settings.spawn_passive);
    assert!(!settings.spawn_hostile);
}

#[test]
fn pause_map_page_toggles_minimap_coords() {
    use crate::state::{ActiveModal, GameSettings, PauseTab};
    use bevy_egui::egui;

    let file = Scratch::new("pause-map-page");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    settings.show_minimap_coords = false;
    let mut ui = UiState {
        modal: ActiveModal::Pause,
        pause_tab: PauseTab::Map,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let click =
        |label: &str, game: &mut GameSession, settings: &mut GameSettings, ui: &mut UiState| {
            let mut frame = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280., 760.),
                    )),
                    events,
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    crate::ui::draw_pause_menu(ctx, game, settings, ui, None)
                })
            };
            frame(vec![]);
            let pos = frame(vec![])
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing control: {label}"));
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };
    click("显示坐标", &mut game, &mut settings, &mut ui);
    assert!(settings.show_minimap_coords);
    click("显示坐标", &mut game, &mut settings, &mut ui);
    assert!(!settings.show_minimap_coords);
    click("显示小地图 (M)", &mut game, &mut settings, &mut ui);
    assert!(!settings.show_minimap);
}

#[test]
fn z_toggles_surface_map_and_escape_closes_it() {
    use crate::state::ActiveModal;
    use bevy::{
        input::mouse::{MouseMotion, MouseWheel},
        prelude::*,
        window::{WindowCloseRequested, WindowFocused},
    };
    let file = Scratch::new("surface-map-key");
    let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.x = 24.0;
    game.player.z = -18.0;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, crate::input_sim::InputSimPlugin))
        .add_event::<MouseWheel>()
        .add_event::<MouseMotion>()
        .add_event::<WindowFocused>()
        .add_event::<WindowCloseRequested>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<UiState>()
        .insert_resource(game)
        .insert_resource(settings);
    let press = |app: &mut App, key: KeyCode| {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world().resource::<UiState>().modal.clone()
    };
    assert_eq!(press(&mut app, KeyCode::KeyZ), ActiveModal::SurfaceMap);
    assert_eq!(press(&mut app, KeyCode::KeyZ), ActiveModal::None);
    assert_eq!(press(&mut app, KeyCode::KeyZ), ActiveModal::SurfaceMap);
    assert_eq!(press(&mut app, KeyCode::Escape), ActiveModal::None);
    app.world_mut()
        .resource_mut::<GameSession>()
        .launch_to_space();
    assert_eq!(press(&mut app, KeyCode::KeyZ), ActiveModal::None);
}

#[test]
fn surface_map_teleport_and_marker_persist_with_the_surface() {
    use voxorb_core::voyage::SurfaceMarker;
    let file = Scratch::new("surface-map-actions");
    let opts = file.options();
    let (mut game, settings) = GameSession::bootstrap(&opts).unwrap();
    game.player.vx = 3.0;
    game.player.vy = -7.0;
    game.player.vz = 5.0;
    game.player.air = 2.0;
    game.player.eye_in_water = true;
    game.player.eye_in_lava = true;
    game.player.feet_in_water = true;
    game.player.feet_in_lava = true;
    game.player.mounted_boat = Some(0);
    let (tx, tz) = game.world.canonical_xz(180, -140);
    let (lx, ly, lz) = game.teleport_to_surface(tx, tz);
    assert_eq!((lx.floor() as i32, lz.floor() as i32), (tx, tz));
    assert!(ly > 10.0);
    assert_eq!((game.player.x, game.player.y, game.player.z), (lx, ly, lz));
    assert_eq!(
        (game.player.vx, game.player.vy, game.player.vz),
        (0., 0., 0.)
    );
    assert_eq!(game.player.air, game.player.air_max);
    assert!(!game.player.eye_in_water);
    assert!(!game.player.eye_in_lava);
    assert!(!game.player.feet_in_water);
    assert!(!game.player.feet_in_lava);
    assert!(game.player.mounted_boat.is_none());
    assert!(game.save_pending);

    game.set_surface_marker(Some(SurfaceMarker { x: tx, z: tz }));
    assert_eq!(game.world.map_marker, Some(SurfaceMarker { x: tx, z: tz }));
    assert!(game.save_pending);
    game.save(&settings, &UiState::default()).unwrap();
    let (mut restored, _) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(
        restored.world.map_marker,
        Some(SurfaceMarker { x: tx, z: tz })
    );
    assert_eq!(restored.player.x, lx);
    assert_eq!(restored.player.y, ly);
    assert_eq!(restored.player.z, lz);

    restored.set_surface_marker(None);
    restored.save(&settings, &UiState::default()).unwrap();
    let (cleared, _) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(cleared.world.map_marker, None);
}

fn input_app(game: GameSession, settings: crate::state::GameSettings) -> bevy::prelude::App {
    use bevy::{
        input::mouse::{MouseMotion, MouseWheel},
        prelude::*,
        window::{WindowCloseRequested, WindowFocused},
    };
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, crate::input_sim::InputSimPlugin))
        .add_event::<MouseWheel>()
        .add_event::<MouseMotion>()
        .add_event::<WindowFocused>()
        .add_event::<WindowCloseRequested>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<UiState>()
        .insert_resource(game)
        .insert_resource(settings);
    app
}

#[test]
fn double_tap_forward_accelerates_swimming_and_still_allows_diving() {
    use bevy::{prelude::*, time::TimeUpdateStrategy};
    use voxorb_core::player::{SwimMode, FAST_SWIM_SPEED, SWIM_SPEED};
    let file = Scratch::new("fast-swim");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    settings.spawn_passive = false;
    game.world.ensure_chunk(0, 0);
    for z in 1..=15 {
        for y in 194..=200 {
            game.world.set_block(8, y, z, block::WATER, 0);
        }
    }
    (game.player.x, game.player.y, game.player.z) = (8.5, 199.45, 13.5);
    game.player.yaw = 0.;
    let mut app = input_app(game, settings);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(50),
    ));
    app.update();
    let mut tick = |forward, down| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        for (key, held) in [(KeyCode::KeyW, forward), (KeyCode::ShiftLeft, down)] {
            if held {
                keys.press(key);
            } else {
                keys.release(key);
            }
        }
        app.update();
        app.world().resource::<GameSession>().player.clone()
    };
    assert!(!tick(true, false).sprinting);
    tick(false, false);
    assert!(tick(true, false).sprinting);
    for _ in 0..8 {
        tick(true, false);
    }
    let surface = tick(true, false);
    assert_eq!(surface.swim_mode(), Some(SwimMode::Surface));
    assert!(-surface.vz > SWIM_SPEED);
    for _ in 0..12 {
        tick(true, true);
    }
    let dive = tick(true, true);
    assert_eq!(dive.swim_mode(), Some(SwimMode::Dive));
    assert!(dive.sprinting && dive.vy < 0. && (-dive.vz - FAST_SWIM_SPEED).abs() < 0.05);
    assert!(!tick(false, true).sprinting);
    assert!(!tick(true, true).sprinting);
    tick(false, true);
    assert!(tick(true, true).sprinting);
}

#[test]
fn survival_respawn_keeps_inventory_and_armor_only_when_enabled() {
    let file = Scratch::new("keep-inventory");
    for keep in [false, true] {
        let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
        settings.keep_inventory = keep;
        game.player.inventory = Default::default();
        game.player.inventory.slots[0] = Some(ItemStack::new(item::IRON_PICKAXE, 1, Some(12)));
        game.player.inventory.slots[20] = Some(ItemStack::new(block::SAND.into(), 17, None));
        game.player.inventory.armor[0] = Some(ItemStack::new(item::IRON_HELMET, 1, Some(21)));
        let before = game.player.inventory.clone();
        game.player.hp = 0;
        let mut app = input_app(game, settings);
        app.update();
        let game = app.world().resource::<GameSession>();
        assert_eq!(game.player.hp, game.player.max_hp);
        assert_eq!(game.player.air, game.player.air_max);
        if keep {
            assert_eq!(game.player.inventory.slots, before.slots);
            assert_eq!(game.player.inventory.armor, before.armor);
            assert!(game.drops.drops.is_empty());
        } else {
            assert!(game.player.inventory.slots.iter().all(Option::is_none));
            assert!(game.player.inventory.armor.iter().all(Option::is_none));
            assert_eq!(game.drops.drops.len(), 3);
        }
    }
}

#[test]
fn right_click_feeds_before_placement_and_only_empty_hands_deal_less_damage_to_animals() {
    use crate::audio::Cue;
    use bevy::{
        prelude::*,
        time::TimeUpdateStrategy,
        window::{CursorGrabMode, PrimaryWindow},
    };
    use voxorb_core::mobs::{mob_spec, MobKind};
    let file = Scratch::new("feed-animals");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    settings.spawn_passive = false;
    (game.player.x, game.player.y, game.player.z) = (8.5, 200., 11.5);
    game.player.yaw = 0.;
    game.player.pitch = -0.38;
    game.player.selected_slot = 0;
    game.player.inventory.slots[0] = Some(ItemStack::new(block::TALL_GRASS.into(), 1, None));
    for z in 6..=12 {
        game.world.set_block(8, 199, z, block::GRASS, 0);
    }
    game.mobs.mobs.clear();
    game.mobs.spawn_mob(MobKind::Cow, 8.5, 200., 8.5);
    let mut app = input_app(game, settings);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::ZERO,
    ));
    let mut window = Window::default();
    window.cursor_options.grab_mode = CursorGrabMode::Locked;
    app.world_mut().spawn((window, PrimaryWindow));
    let click = |app: &mut App, button| {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(button);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
    };
    click(&mut app, MouseButton::Right);
    let game = app.world().resource::<GameSession>();
    assert!(game.player.inventory.slots[0].is_none());
    assert!((6..=12).all(|z| game.world.get_block(8, 200, z) == block::AIR));
    assert_eq!(
        app.world()
            .resource::<UiState>()
            .status_toast
            .as_ref()
            .unwrap()
            .0,
        "喂食成功"
    );
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.player.inventory.slots[0] = Some(ItemStack::new(block::TALL_GRASS.into(), 1, None));
    click(&mut app, MouseButton::Right);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    assert_eq!(game.player.inventory.slots[0].as_ref().unwrap().count, 1);
    assert!(matches!(game.sounds.as_slice(), [Cue::Eat]));
    assert!((6..=12).all(|z| game.world.get_block(8, 200, z) == block::AIR));
    game.player.inventory.slots[0] = None;
    assert!(app
        .world()
        .resource::<UiState>()
        .status_toast
        .as_ref()
        .unwrap()
        .0
        .contains("吃饱"));
    click(&mut app, MouseButton::Left);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let cow_hp = mob_spec(MobKind::Cow).hp;
    assert_eq!(game.mobs.mobs[0].hp, cow_hp - 1);
    assert!(matches!(game.sounds.as_slice(),
        [Cue::Eat, Cue::MobHurt(v), Cue::Hit] if v.kind == MobKind::Cow));
    game.sounds.clear();
    click(&mut app, MouseButton::Left);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    assert!(game.sounds.is_empty(), "invulnerable hits must be silent");
    game.mobs.mobs[0].hurt_cd = 0.;
    game.player.inventory.slots[0] = Some(ItemStack::new(item::DIAMOND_SWORD, 1, None));
    click(&mut app, MouseButton::Left);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    assert_eq!(game.mobs.mobs[0].hp, cow_hp - 1 - 7);
    assert!(matches!(game.sounds.as_slice(),
        [Cue::MobHurt(v), Cue::Hit] if v.kind == MobKind::Cow));
    game.sounds.clear();
    game.player.inventory.slots[0] = None;
    game.mobs.mobs.clear();
    game.mobs.spawn_mob(MobKind::Zombie, 8.5, 200., 8.5);
    click(&mut app, MouseButton::Left);
    let game = app.world().resource::<GameSession>();
    assert_eq!(game.mobs.mobs[0].hp, mob_spec(MobKind::Zombie).hp - 3);
    assert!(matches!(game.sounds.as_slice(),
        [Cue::MobHurt(v), Cue::Hit] if v.kind == MobKind::Zombie));
}

#[test]
fn q_tosses_one_selected_item_and_preserves_tool_wear() {
    use bevy::prelude::*;
    let file = Scratch::new("toss");
    let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.selected_slot = 4;
    game.player.yaw = 0.;
    game.player.pitch = 0.;
    game.player.inventory.slots[4] = Some(ItemStack::new(block::ACACIA_LOG as u16, 2, None));
    let mut app = input_app(game, settings);
    let press_q = |app: &mut App| {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyQ);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    };
    press_q(&mut app);
    let game = app.world().resource::<GameSession>();
    assert_eq!(game.player.inventory.slots[4].as_ref().unwrap().count, 1);
    let drop = &game.drops.drops[0];
    assert_eq!((drop.id, drop.count), (block::ACACIA_LOG as u16, 1));
    assert!(drop.vz < -3. && drop.no_pickup > 1.);
    press_q(&mut app);
    press_q(&mut app);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    assert!(game.player.inventory.slots[4].is_none());
    assert_eq!(game.drops.drops.len(), 2);
    game.player.inventory.slots[4] = Some(ItemStack::new(item::IRON_PICKAXE, 1, Some(37)));
    app.world_mut().resource_mut::<UiState>().modal = crate::state::ActiveModal::Inventory {
        station: voxorb_core::crafting::Station::Pocket,
    };
    press_q(&mut app);
    assert_eq!(app.world().resource::<GameSession>().drops.drops.len(), 2);
    app.world_mut().resource_mut::<UiState>().modal = crate::state::ActiveModal::None;
    press_q(&mut app);
    let game = app.world().resource::<GameSession>();
    assert_eq!(game.drops.drops[2].dur, Some(37));
    assert!(game.player.inventory.slots[4].is_none());
}

#[test]
fn break_support_uses_normal_loot_even_without_harvesting_the_base() {
    use crate::input_sim::break_block;
    use voxorb_core::terrain_common::CHUNK_VOLUME;
    let file = Scratch::new("support");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.world
        .insert_generated_chunk((12, 0), vec![block::AIR; CHUNK_VOLUME]);
    let x = 200;
    for (base, id, meta) in [
        (block::DIRT, block::TALL_GRASS, 0),
        (block::STONE, block::TORCH, 0),
        (block::DIRT, block::FLOWER_RED, 0),
        (block::DIRT, block::ACACIA_SAPLING, 0),
        (block::FARMLAND, block::CROP3, 0),
        (block::STONE, block::SNOW_LAYER, 5),
    ] {
        game.drops.drops.clear();
        game.world.set_block(x, 200, 8, base, 0);
        game.world.set_block(x, 201, 8, id, meta);
        game.sim_ms = (0..100)
            .find(|&t| voxorb_core::noise::hash3(x, 201, 8, t) < 0.5)
            .unwrap() as u64;
        break_block(&mut game, x, 200, 8, false);
        assert_eq!(game.world.get_block(x, 201, 8), block::AIR);
        let loot: Vec<_> = game.drops.drops.iter().map(|d| (d.id, d.count)).collect();
        match id {
            block::CROP3 => assert_eq!(loot, [(item::WHEAT, 1), (item::SEEDS, 2)]),
            block::SNOW_LAYER => assert_eq!(loot, [(id as u16, 6)]),
            _ => assert_eq!(loot, [(id as u16, 1)]),
        }
    }
    game.drops.drops.clear();
    for (dy, id) in [
        block::STONE,
        block::SAND,
        block::CACTUS,
        block::CACTUS,
        block::STONE,
    ]
    .into_iter()
    .enumerate()
    {
        game.world.set_block(x, 200 + dy as i32, 8, id, 0);
    }
    break_block(&mut game, x, 200, 8, true);
    assert_eq!(game.drops.falling.len(), 1);
    assert_eq!(
        game.drops
            .drops
            .iter()
            .filter(|d| d.id == block::CACTUS as u16)
            .count(),
        2
    );
    assert_eq!(game.world.get_block(x, 204, 8), block::STONE);
    for dy in 0..=2 {
        game.drops.drops.clear();
        game.world.set_block(x, 200, 8, block::DIRT, 0);
        game.world.set_block(x, 201, 8, block::OAK_DOOR, 2);
        game.world.set_block(x, 202, 8, block::OAK_DOOR, 10);
        break_block(&mut game, x, 200 + dy, 8, true);
        assert_eq!(game.world.get_block(x, 201, 8), block::AIR);
        assert_eq!(game.world.get_block(x, 202, 8), block::AIR);
        assert_eq!(
            game.drops
                .drops
                .iter()
                .filter(|d| d.id == block::OAK_DOOR as u16)
                .count(),
            1
        );
    }
}

#[test]
fn torch_propagates_in_open_sky_across_a_chunk_edge_and_clears() {
    use voxorb_core::terrain_common::CHUNK_VOLUME;
    let file = Scratch::new("light");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let world = &mut game.world;
    for cx in [12, 13] {
        world.insert_generated_chunk((cx, 0), vec![block::AIR; CHUNK_VOLUME]);
    }
    let x = 13 * 16 - 1;
    world.set_block(x + 1, 199, 7, block::STONE, 0);
    world.set_block(x, 200, 7, block::TORCH, 0);
    world.relight_dirty();
    assert_eq!(world.get_light(x, 200, 7), (15, 15));
    assert_eq!(world.get_light(x + 1, 200, 7), (15, 14));
    assert_eq!(world.get_light(x, 202, 7), (15, 13));
    for smooth in [false, true] {
        world.smooth_lighting = smooth;
        let mesh = world.build_chunk_mesh(13, 0, 0.14).unwrap();
        assert_eq!(mesh.opaque.positions.len(), mesh.opaque.light.len());
        assert!(mesh
            .opaque
            .light
            .iter()
            .any(|[sky, b]| *sky == 1. && *b > 0.70));
        let mesh = world.build_chunk_mesh(12, 0, 0.14).unwrap();
        assert!(mesh.cutout.light.iter().any(|v| v[1] > 1.));
    }
    world.set_block(x, 200, 7, block::AIR, 0);
    world.relight_dirty();
    assert_eq!(world.get_light(x + 1, 200, 7), (15, 0));
}

#[test]
fn orbital_observation_follows_translation_but_not_spin() {
    use voxorb_core::{
        orbits::{body_orientation, orbit_period},
        player::MoveInput,
        space_navigation::space_planet_position,
    };
    let file = Scratch::new("observe");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let sys = game.current_system.clone();
    let body = game.current_body.clone();
    assert!(orbit_period(&sys, &sys.planets[0]) < orbit_period(&sys, &body));
    game.warp_to_orbit(sys.clone(), body.clone());
    let start = game.simulation_seconds;
    let v = game.space.pos - space_planet_position(&sys, &body, start);
    game.space.observation_rate = Some(4);
    for _ in 0..60 {
        crate::input_sim::step_space_flight(&mut game, MoveInput::default(), 0.05);
    }
    let t = game.simulation_seconds;
    assert!((t - start - 12.).abs() < 1e-5);
    let w = game.space.pos - space_planet_position(&sys, &body, t);
    assert!((v - w).length() < 1e-7);
    let a = body_orientation(&sys, &body, start).unrotate(v.normalize());
    let b = body_orientation(&sys, &body, t).unrotate(w.normalize());
    assert!((a - b).length() > 0.15);
    crate::input_sim::step_space_flight(
        &mut game,
        MoveInput {
            forward: 1.,
            ..Default::default()
        },
        0.02,
    );
    assert!(game.space.observation_rate.is_none());
}

#[test]
fn natural_flight_round_trip_keeps_pose_and_vertical_speed() {
    use voxorb_core::{planet_frame::HANDOFF_ALTITUDE, player::MoveInput};
    let file = Scratch::new("continuous");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.set_mode(GameMode::Spectator);
    game.player.y = HANDOFF_ALTITUDE as f32 + 0.4;
    game.player.pitch = -0.37;
    game.player.roll = 0.30;
    game.player.yaw = 0.88;
    let x = game.player.x;
    let z = game.player.z;
    game.launch_to_space();
    crate::input_sim::step_space_flight(
        &mut game,
        MoveInput {
            descend: true,
            ..Default::default()
        },
        0.02,
    );
    assert_eq!(game.scene, SceneMode::Surface);
    assert!((game.player.x - x).abs() < 0.002 && (game.player.z - z).abs() < 0.002);
    assert!((game.player.y - 339.05).abs() < 0.10);
    assert!((game.player.vy + 67.5).abs() < 0.2);
    assert!((game.player.roll - 0.30).abs() < 0.001);
    assert!((game.player.yaw - 0.88).abs() < 0.001);
    assert!((game.player.pitch + 0.37).abs() < 0.001);
}

#[test]
fn steep_reentry_keeps_the_ground_oriented_while_roll_levels() {
    use voxorb_core::{
        planet_frame::{camera_right, HANDOFF_ALTITUDE},
        player::{MoveInput, PlayerState},
    };
    let file = Scratch::new("polar-reentry");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let descend = MoveInput {
        descend: true,
        ..Default::default()
    };
    let right = |p: &PlayerState| camera_right(p.yaw as f64, p.pitch as f64, p.roll as f64);
    for sign in [-1., 1.] {
        game.player.set_mode(GameMode::Spectator);
        game.player.x = -882.;
        game.player.z = sign * 86630.;
        game.player.y = HANDOFF_ALTITUDE as f32 + 0.4;
        game.player.pitch = -1.51;
        game.player.yaw = 1.16;
        game.player.roll = sign * 2.5;
        let start = right(&game.player);
        game.launch_to_space();
        crate::input_sim::step_space_flight(&mut game, descend, 0.02);
        assert_eq!(game.scene, SceneMode::Surface);
        assert!((game.player.z - sign * 86630.).abs() < 0.01);
        for _ in 0..100 {
            assert!(right(&game.player).dot(start) > 0.995);
            game.player.step_physics(&game.world, descend, 0.05);
        }
        assert!(game.player.y < 240.);
        assert!(game.player.roll.abs() < 0.001);
    }
}

#[test]
fn boosted_forward_approach_cannot_skip_the_transition() {
    use voxorb_core::player::MoveInput;
    let file = Scratch::new("boost");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.player.set_mode(GameMode::Spectator);
    let system = game.current_system.clone();
    let planet = game.current_body.clone();
    game.warp_to_orbit(system, planet);
    let mut approach_frames = 0;
    for _ in 0..240 {
        crate::input_sim::step_space_flight(
            &mut game,
            MoveInput {
                forward: 1.,
                boost: true,
                ..Default::default()
            },
            0.05,
        );
        if game.space.close_altitude < 804. {
            approach_frames += 1;
        }
        if game.scene == SceneMode::Surface {
            break;
        }
    }
    assert_eq!(game.scene, SceneMode::Surface);
    assert!(game.player.y > 329. && game.player.y < 340.);
    assert!(game.player.vy < -120.);
    assert!(approach_frames >= 5);
}

#[test]
fn clearing_two_block_grass_makes_one_tear_without_a_mining_tap() {
    use crate::audio::Cue;
    use bevy::{
        prelude::*,
        time::TimeUpdateStrategy,
        window::{CursorGrabMode, PrimaryWindow},
    };
    let file = Scratch::new("grass-sound");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    settings.spawn_passive = false;
    game.mobs.mobs.clear();
    game.player.set_mode(GameMode::Survival);
    (game.player.x, game.player.y, game.player.z) = (8.5, 192., 10.5);
    game.player.yaw = 0.;
    game.player.pitch = 0.;
    game.world.ensure_chunk(0, 0);
    game.world.set_block(8, 191, 10, block::STONE, 0);
    game.world.set_block(8, 192, 8, block::GRASS, 0);
    game.world.set_block(8, 193, 8, block::TALL_GRASS, 0);
    game.world.set_block(8, 194, 8, block::TALL_GRASS, 0);
    let mut app = input_app(game, settings);
    let mut window = Window::default();
    window.cursor_options.grab_mode = CursorGrabMode::Locked;
    app.world_mut().spawn((window, PrimaryWindow));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(16),
    ));
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    let game = app.world().resource::<GameSession>();
    assert!(game.player.mining_progress > 0. && game.sounds.is_empty());
    for _ in 0..3 {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.update();
    }
    let game = app.world().resource::<GameSession>();
    assert_eq!(game.world.get_block(8, 193, 8), block::AIR);
    assert_eq!(game.world.get_block(8, 194, 8), block::AIR);
    assert_eq!(game.sounds, [Cue::Break(block::TALL_GRASS)]);
}

#[test]
fn only_the_trunk_base_starts_a_fall_and_landing_pays_once() {
    use crate::{
        audio::{Cue, TreeSound},
        felling::advance,
        input_sim::break_block,
    };
    let file = Scratch::new("falling-tree");
    let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.world.ensure_chunk(0, 0);
    let mut yields = std::collections::HashSet::new();
    for tick in 0..9 {
        game.sim_ms = tick * 173;
        game.world.set_block(8, 199, 8, block::DIRT, 0);
        game.world.set_block(8, 200, 8, block::BIRCH_SAPLING, 0);
        for _ in 0..3 {
            assert!(game.world.grow_sapling((8, 200, 8), 35));
        }
        break_block(&mut game, 8, 202, 8, true);
        assert_eq!(game.world.get_block(8, 202, 8), block::BIRCH_LOG);
        assert!(game.falling_trees.is_empty());
        assert!(game.sounds.is_empty());
        let harvest = tick != 0;
        break_block(&mut game, 8, 200, 8, harvest);
        assert_eq!(game.world.get_block(8, 202, 8), block::AIR);
        assert_eq!(game.falling_trees.len(), 1);
        let &[Cue::Tree {
            sound: TreeSound::Crack,
            duration,
            origin,
        }] = game.sounds.as_slice()
        else {
            panic!("expected a single trunk crack");
        };
        game.sounds.clear();
        advance(&mut game, 0.6);
        if tick == 1 {
            game.save(&settings, &UiState::default()).unwrap();
            let (mut resumed, _) = GameSession::bootstrap(&file.options()).unwrap();
            resumed.world.ensure_chunk(0, 0);
            assert_eq!(resumed.world.get_block(8, 200, 8), block::AIR);
            assert!(resumed.falling_trees.is_empty());
            for id in [block::BIRCH_LOG as u16, item::STICK] {
                assert_eq!(resumed.drops.drops.iter().filter(|d| d.id == id).count(), 1);
            }
        }
        assert!(game.drops.drops.is_empty());
        advance(&mut game, duration - 0.65);
        assert_eq!(
            game.sounds,
            [Cue::Tree {
                sound: TreeSound::Crown,
                origin,
                duration
            }]
        );
        game.sounds.clear();
        advance(&mut game, 0.06);
        advance(&mut game, 0.05);
        advance(&mut game, 2.5);
        assert_eq!(
            game.sounds,
            [Cue::Tree {
                sound: TreeSound::Impact,
                origin,
                duration
            }]
        );
        game.sounds.clear();
        assert!(game.falling_trees.is_empty());
        if harvest {
            let amount = |id| {
                let mut drops = game.drops.drops.iter().filter(|d| d.id == id);
                let n = drops.next().unwrap().count;
                assert!(n > 0 && drops.next().is_none());
                n
            };
            yields.insert((amount(block::BIRCH_LOG as u16), amount(item::STICK)));
        } else {
            assert!(game.drops.drops.is_empty());
        }
        game.drops.drops.clear();
    }
    assert!(yields.len() > 1);
    game.world.set_block(8, 202, 8, block::BIRCH_LOG, 0);
    break_block(&mut game, 8, 202, 8, true);
    assert!(game.falling_trees.is_empty());
    assert_eq!(game.sounds, [Cue::Break(block::BIRCH_LOG)]);
    assert_eq!(game.drops.drops[0].count, 1);
}

#[test]
fn harvesting_returns_the_sapling_and_young_trees_give_sticks_and_leaves() {
    use crate::{
        audio::{Cue, TreeSound},
        felling::advance,
        input_sim::break_block,
    };
    let file = Scratch::new("cut-sapling");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.world.ensure_chunk(0, 0);
    game.world.set_block(8, 199, 8, block::DIRT, 0);
    for id in voxorb_core::block_ids::SAPLING_BLOCKS {
        game.world.set_block(8, 200, 8, id, 0);
        break_block(&mut game, 8, 200, 8, true);
        assert_eq!(game.drops.drops.len(), 1);
        let drop = game.drops.drops.pop().unwrap();
        assert_eq!((drop.id, drop.count), (u16::from(id), 1));
    }
    game.world.set_block(8, 200, 8, block::ACACIA_SAPLING, 0);
    assert!(game.world.grow_sapling((8, 200, 8), 35));
    break_block(&mut game, 8, 200, 8, true);
    assert!(game.drops.drops.is_empty());
    game.sounds.clear();
    advance(&mut game, 3.);
    assert!(matches!(
        game.sounds.as_slice(),
        [Cue::Tree {
            sound: TreeSound::Impact,
            ..
        }]
    ));
    assert_eq!(game.drops.drops.len(), 2);
    assert_eq!(game.drops.drops[0].id, item::STICK);
    assert_eq!(game.drops.drops[1].id, u16::from(block::ACACIA_LEAVES));
}

#[test]
fn breeding_family_survives_reload_without_duplicating_a_shorn_parent() {
    use voxorb_core::mobs::{FeedResult, MobKind};
    let file = Scratch::new("breeding");
    let opts = file.options();
    let (mut game, mut settings) = GameSession::bootstrap(&opts).unwrap();
    settings.spawn_passive = false;
    game.mobs.spawn_passive = false;
    game.mobs.mobs.clear();
    game.world.ensure_chunk(0, 0);
    for x in 5..12 {
        for z in 5..12 {
            game.world.set_block(x, 199, z, block::GRASS, 0);
        }
    }
    (game.player.x, game.player.y, game.player.z) = (8.5, 200., 11.);
    game.player.selected_slot = 0;
    game.player.inventory.slots[0] = Some(ItemStack::new(block::TALL_GRASS.into(), 4, None));
    for x in [7.5, 9.5] {
        game.mobs.spawn_mob(MobKind::Sheep, x, 200., 8.5);
        assert_eq!(
            game.mobs.try_feed(
                &game.world,
                &mut game.player,
                [x, 201.5, 8.5],
                [0., -1., 0.]
            ),
            Some(FeedResult::Fed)
        );
    }
    game.mobs.mobs[0].wool_ready_at = Some(game.simulation_seconds + 300.);
    for _ in 0..32 {
        game.mobs.update(&game.world, &mut game.player, false, 0.1);
    }
    assert_eq!(game.mobs.mobs.len(), 3);
    game.save(&settings, &UiState::default()).unwrap();
    drop(game);
    let (game, _) = GameSession::bootstrap(&opts).unwrap();
    assert_eq!(game.mobs.mobs.len(), 3);
    assert_eq!(
        game.mobs
            .mobs
            .iter()
            .filter(|m| m.wool_ready_at.is_some())
            .count(),
        1
    );
    assert_eq!(game.mobs.mobs.iter().filter(|m| m.is_juvenile()).count(), 1);
    assert_eq!(
        game.mobs
            .mobs
            .iter()
            .filter(|m| m.breeding.cooldown > 299.)
            .count(),
        2
    );
}

#[test]
fn shearing_requires_line_of_sight_and_regrows_after_three_local_days_across_saves() {
    use crate::input_sim::shear_sheep;
    use voxorb_core::{mobs::MobKind, orbits::solar_day_period};
    let file = Scratch::new("shearing");
    let opts = file.options();
    let (mut game, mut settings) = GameSession::bootstrap(&opts).unwrap();
    settings.spawn_passive = false;
    game.mobs.mobs.clear();
    game.world.ensure_chunk(0, 0);
    game.mobs.spawn_mob(MobKind::Sheep, 8.5, 200., 8.5);
    game.player.set_mode(GameMode::Survival);
    game.player.selected_slot = 0;
    game.player.inventory.slots[0] = Some(ItemStack::new(item::SHEARS, 1, Some(2)));
    let eye = [8.5, 200.5, 11.5];
    let dir = [0., 0., -1.];
    game.world.set_block(8, 200, 10, block::STONE, 0);
    assert!(!shear_sheep(&mut game, eye, dir));
    game.world.set_block(8, 200, 10, block::AIR, 0);
    assert!(shear_sheep(&mut game, eye, dir));
    assert!(!shear_sheep(&mut game, eye, dir));
    assert_eq!(game.drops.drops.len(), 1);
    let wool = &game.drops.drops[0];
    assert_eq!(wool.id, u16::from(block::WOOL));
    assert!((2..=5).contains(&wool.count));
    assert_eq!(
        game.player.inventory.slots[0].as_ref().unwrap().dur,
        Some(1)
    );
    let ready =
        game.simulation_seconds + 3. * solar_day_period(&game.current_system, &game.current_body);
    game.save(&settings, &UiState::default()).unwrap();
    drop(game);
    let (mut game, _) = GameSession::bootstrap(&opts).unwrap();
    game.world.ensure_chunk(0, 0);
    assert_eq!(game.mobs.shorn_sheep().len(), 1);
    game.simulation_seconds = ready - 0.01;
    game.mobs.regrow_wool(game.simulation_seconds);
    assert!(!shear_sheep(&mut game, eye, dir));
    game.simulation_seconds = ready;
    game.mobs.regrow_wool(ready);
    assert!(game.mobs.shorn_sheep().is_empty());
    assert!(shear_sheep(&mut game, eye, dir));
    assert!(game.player.inventory.slots[0].is_none());
    game.mobs.mobs[0].hp = 0;
    game.player.x = 8.;
    game.player.z = 8.;
    let loot = game.mobs.update(&game.world, &mut game.player, false, 0.);
    assert!(loot.iter().any(|d| d.3 == item::MUTTON));
    assert!(!loot.iter().any(|d| d.3 == u16::from(block::WOOL)));
}
