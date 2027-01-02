use super::*;
use crate::weather::{
    cyclones::{Influence, Kind},
    CloudKind, Conditions, Regime,
};
use crate::{session_tests::Scratch, state::SceneMode};
use voxorb_core::{
    block_ids::item,
    mobs::{FishSpecies, Mob, MobKind},
};

#[test]
fn surface_water_weather_and_space_choose_distinct_layers() {
    let file = Scratch::new("soundscape");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.sun_dir.y = 0.8;
    game.player.y = 120.;
    game.player.x = -1000.;
    game.weather = cyclone_weather(Kind::Tropical, 1.);
    let day = Soundscape::new(&game);
    assert_eq!(day.level(Clip::Day), 1.);
    assert!(day.level(Clip::Wind) > 0. && day.level(Clip::Rain) > 0.);
    game.weather.snow = true;
    assert_eq!(Soundscape::new(&game).level(Clip::Rain), 0.);
    game.sun_dir.y = -0.8;
    game.player.eye_in_water = true;
    let underwater = Soundscape::new(&game);
    assert_eq!(underwater.level(Clip::Day), 0.);
    assert!(underwater.level(Clip::Night) > 0. && underwater.level(Clip::Deep) > 0.);
    assert_eq!(underwater.level(Clip::Wind), 0.);
    game.player.eye_in_water = false;
    game.current_body.config.atmosphere.has_atmosphere = false;
    assert_eq!(Soundscape::new(&game).level(Clip::Wind), 0.);
    game.scene = SceneMode::Space;
    let orbit = Soundscape::new(&game);
    assert_eq!(orbit.level(Clip::Orbit), 1.);
    assert_eq!(orbit.level(Clip::Night), 0.);
    assert!(orbit.level(Clip::Engine) > 0.);
}

#[test]
fn cyclone_wind_and_its_caption_end_even_if_rain_continues() {
    let file = Scratch::new("cyclone-wind");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    (game.player.x, game.player.y, game.player.z) = (-1000., 120., 0.);
    let mut captions = Captions::default();
    for kind in [Kind::Tropical, Kind::Temperate] {
        game.weather = cyclone_weather(kind, 1.);
        let peak = Soundscape::new(&game);
        assert!(peak.level(Clip::Wind) > 0.6);
        captions.update(&game, &peak, 0.1);
        assert!(captions.ambience.contains("风声"));

        game.weather = cyclone_weather(kind, 0.24);
        assert!(!game.weather.regime.cyclone.active() && game.weather.wind.length() > 3.);
        let tail = Soundscape::new(&game);
        assert_eq!(tail.level(Clip::Wind), 0.);
        captions.update(&game, &tail, 0.1);
        assert!(!captions.ambience.contains("风声"));
        assert!(captions.ambience.contains("雨声"));

        game.weather = cyclone_weather(kind, 0.);
        assert_eq!(Soundscape::new(&game).level(Clip::Wind), 0.);
    }
    // An independent thunderstorm can still bring gusts after a cyclone.
    game.weather = Conditions::at(
        Regime {
            enabled: true,
            moisture: 1.,
            from: CloudKind::Cumulonimbus,
            ..default()
        },
        0.,
        12345,
        false,
        false,
    );
    assert!(Soundscape::new(&game).level(Clip::Wind) > 0.);
}

fn cyclone_weather(kind: Kind, weight: f32) -> Conditions {
    let regime = Regime {
        enabled: true,
        moisture: 1.,
        cyclone: Influence {
            kind,
            weight,
            wind: Vec2::NEG_X * if kind == Kind::Tropical { 34. } else { 21. },
            rain: 0.9,
            ..default()
        },
        ..default()
    };
    Conditions::at(regime, 0., 12345, false, false)
}

#[test]
fn walking_uses_distance_and_ignores_teleport_pause_and_flight() {
    let file = Scratch::new("footsteps");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let mut ui = UiState::default();
    let mut listener = Listener::default();
    let mut tick = |game: &mut GameSession, ui: &UiState| {
        listener.observe(game, ui, &Soundscape::new(game), 0.1);
        std::mem::take(&mut game.sounds)
    };
    game.player.on_ground = true;
    (game.player.x, game.player.y, game.player.z) = (8.1, 190., 8.5);
    game.world.ensure_chunk(0, 0);
    game.world.set_block(10, 189, 8, block::PLANKS, 0);
    assert!(tick(&mut game, &ui).is_empty());
    game.player.x += 1.;
    assert!(tick(&mut game, &ui).is_empty());
    game.player.x += 1.2;
    assert_eq!(tick(&mut game, &ui), [Cue::Step(block::PLANKS, 0.43)]);
    game.player.on_ground = false;
    game.player.vy = 7.;
    assert_eq!(tick(&mut game, &ui), [Cue::Jump]);
    game.player.vy = -5.;
    assert!(tick(&mut game, &ui).is_empty());
    game.player.on_ground = true;
    game.player.vy = 0.;
    assert_eq!(tick(&mut game, &ui), [Cue::Step(block::PLANKS, 0.60)]);
    game.player.x += 300.;
    assert!(tick(&mut game, &ui).is_empty());
    game.player.feet_in_water = true;
    assert_eq!(tick(&mut game, &ui), [Cue::Splash]);
    assert!(tick(&mut game, &ui).is_empty());
    ui.modal = ActiveModal::Pause;
    assert_eq!(tick(&mut game, &ui), [Cue::Open]);
    game.player.x += 3.;
    assert!(tick(&mut game, &ui).is_empty());
    ui.modal = ActiveModal::None;
    assert_eq!(tick(&mut game, &ui), [Cue::Close]);
    game.player.flying = true;
    game.player.x += 3.;
    assert!(tick(&mut game, &ui).is_empty());
    game.scene = SceneMode::Space;
    assert_eq!(tick(&mut game, &ui), [Cue::Travel]);
    assert!(tick(&mut game, &ui).is_empty());
}

#[test]
fn a_stride_into_shallow_water_skips_the_sand_and_switches_to_strokes() {
    let file = Scratch::new("water-strokes");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let ui = UiState::default();
    let mut listener = Listener::default();
    let mut tick = |game: &mut GameSession| {
        listener.observe(game, &ui, &Soundscape::new(game), 0.1);
        std::mem::take(&mut game.sounds)
    };
    game.world.ensure_chunk(0, 0);
    for x in 7..=13 {
        game.world.set_block(x, 189, 8, block::SAND, 0);
        if x >= 10 {
            game.world.set_block(x, 190, 8, block::WATER, 0);
        }
    }
    game.player.on_ground = true;
    (game.player.x, game.player.y, game.player.z) = (7.95, 190., 8.5);
    assert!(tick(&mut game).is_empty());
    game.player.x = 9.99;
    assert!(tick(&mut game).is_empty());

    // Cross the shoreline on the substep that completes a dry stride.
    game.player.vx = 4.;
    game.player.step_physics(&game.world, default(), 1. / 120.);
    assert!(game.player.x >= 10. && game.player.on_ground);
    assert_eq!(tick(&mut game), [Cue::Splash]);
    game.player.step_physics(&game.world, default(), 1. / 120.);
    assert!(game.player.feet_in_water);
    assert!(tick(&mut game).is_empty());
    game.player.x += 2.7;
    assert_eq!(tick(&mut game), [Cue::Paddle]);

    game.player.on_ground = false;
    game.player.eye_in_water = true;
    game.player.y -= 2.7;
    assert_eq!(tick(&mut game), [Cue::Swim]);
    assert!(tick(&mut game).is_empty());
    assert_eq!(Cue::Splash.sample(1.).0, Clip::Splash);
    assert_eq!(Cue::Paddle.sample(1.).0, Clip::Paddle);
    assert_eq!(Cue::Swim.sample(1.).0, Clip::Swim);
}

#[test]
fn nearby_living_animals_take_turns_and_pause_with_the_world() {
    let file = Scratch::new("animal-calls");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let mut ui = UiState::default();
    let mut listener = Listener::default();
    game.mobs.mobs.clear();
    game.world.ensure_chunk(0, 0);
    (game.player.x, game.player.y, game.player.z) = (8., 120., 8.);
    game.mobs.spawn_mob(MobKind::Pig, 8., 120., 8.);
    game.mobs.mobs[0].hp = 0;
    game.mobs.spawn_mob(MobKind::Chicken, 8., 70., 8.);
    game.mobs.spawn_mob(MobKind::Goose, 8., 120., 8.);
    game.mobs.mobs[2].flee_timer = 1.;
    let mut ticks = |game: &mut GameSession, ui: &UiState, n| {
        for _ in 0..n {
            listener.observe(game, ui, &Soundscape::new(game), 0.1);
        }
        std::mem::take(&mut game.sounds)
    };
    assert!(ticks(&mut game, &ui, 30).is_empty());
    for _ in 0..20 {
        game.mobs.spawn_mob(MobKind::Sheep, 9., 120., 9.);
    }
    ui.modal = ActiveModal::Pause;
    assert_eq!(ticks(&mut game, &ui, 90), [Cue::Open]);
    ui.modal = ActiveModal::None;
    let calls = ticks(&mut game, &ui, 35);
    assert!(matches!(calls.as_slice(),
        [Cue::Close, Cue::Call(v)] if v.kind == MobKind::Sheep));
    let Cue::Call(caller) = calls[1] else {
        unreachable!()
    };
    assert!(caller.interrupted(&[Cue::MobHurt(caller)]));
    assert!(!caller.interrupted(&[Cue::MobHurt((&game.mobs.mobs[2]).into())]));
    assert!(ticks(&mut game, &ui, 60)
        .iter()
        .any(|c| matches!(c, Cue::Call(_))));
    game.scene = SceneMode::Space;
    assert_eq!(ticks(&mut game, &ui, 90), [Cue::Travel]);
}

#[test]
fn voice_mix_tracks_distance_water_age_and_separate_sliders() {
    let file = Scratch::new("animal-levels");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    (game.player.x, game.player.y, game.player.z) = (0., 80., 0.);
    let mut cow = Mob::new(1, MobKind::Cow, 0., 80., 2., 0.);
    let adult = Voice::from(&cow);
    cow.make_juvenile(1.);
    let calf = Voice::from(&cow);
    assert!(Cue::Call(calf).sample(1.).2 > Cue::Call(adult).sample(1.).2);
    assert!(Cue::MobHurt(calf).sample(1.).2 > Cue::MobHurt(adult).sample(1.).2);
    let call = Effect {
        cue: Cue::Call(adult),
        gain: 1.,
    };
    let hurt = Effect {
        cue: Cue::MobHurt(adult),
        gain: 1.,
    };
    let mut levels = Levels {
        ambience: 1.,
        music: 0.,
        effects: 0.,
    };
    assert_eq!(levels.effect(&call, &game), 1.);
    assert_eq!(levels.effect(&hurt, &game), 0.);
    game.player.x = 12.;
    assert!((0.1..0.9).contains(&levels.effect(&call, &game)));
    game.player.x = 30.;
    assert_eq!(levels.effect(&call, &game), 0.);
    game.player.x = 0.;
    levels.ambience = 0.;
    levels.effects = 1.;
    assert_eq!(levels.effect(&call, &game), 0.);
    assert_eq!(levels.effect(&hurt, &game), 1.);
    for species in FishSpecies::ALL {
        let fish = Mob::new(2, MobKind::Fish(species), 0., 79., 1., 0.);
        let v = Voice::from(&fish);
        game.player.eye_in_water = false;
        assert_eq!(v.audibility(&game, false), 0.);
        assert!(v.audibility(&game, true) > 0.);
        game.player.eye_in_water = true;
        assert!(v.audibility(&game, false) > 0.);
    }
}

#[test]
fn a_flash_has_one_delayed_thunderclap() {
    let file = Scratch::new("thunder");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    let ui = UiState::default();
    let mut listener = Listener::default();
    game.weather.storm = 1.;
    game.weather.flash = 1.;
    game.weather.precipitation = 1.;
    game.player.x = -1000.;
    let scene = Soundscape::new(&game);
    listener.observe(&mut game, &ui, &scene, 0.1);
    assert!(game.sounds.is_empty());
    for _ in 0..30 {
        listener.observe(&mut game, &ui, &scene, 0.1);
    }
    assert!(matches!(game.sounds.as_slice(), [Cue::Thunder(_)]));
}

#[test]
fn use_sound_respects_interaction_priority() {
    assert_eq!(
        Cue::interaction(block::OAK_DOOR, Some(item::BREAD), false),
        Cue::Use(block::OAK_DOOR)
    );
    assert_eq!(
        Cue::interaction(block::OAK_DOOR, Some(item::BREAD), true),
        Cue::Eat
    );
    assert_eq!(
        Cue::interaction(block::DIRT, Some(block::GLASS as u16), false),
        Cue::Place(block::GLASS)
    );
    assert_eq!(
        Cue::interaction(block::STONE, Some(item::IRON_BUCKET_WATER), false),
        Cue::Splash
    );
}

fn app_with_audio(output: bool) -> App {
    let file = Scratch::new("audio-backend");
    let (mut game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
    game.mobs.mobs.clear();
    settings.audio.master = 2;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    if output {
        app.add_plugins(bevy::audio::AudioPlugin::default());
    } else {
        app.init_asset::<AudioSource>();
    }
    app.insert_resource(game)
        .insert_resource(settings)
        .init_resource::<UiState>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(100),
        ))
        .add_plugins(GameAudioPlugin);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    app
}

#[test]
fn sound_captions_work_muted_without_a_device_and_expire() {
    let mut app = app_with_audio(false);
    let mut settings = app.world_mut().resource_mut::<GameSettings>();
    settings.show_sound_captions = true;
    settings.audio.muted = true;
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.weather.precipitation = 1.;
    (game.player.x, game.player.y, game.player.z) = (-1000., 120., 0.);
    let cow = Mob::new(1, MobKind::Cow, -998., 120., 0., 0.);
    let far = Mob::new(2, MobKind::Pig, -900., 120., 0., 0.);
    game.sounds.extend([
        Cue::Mine(block::STONE),
        Cue::Mine(block::STONE),
        Cue::Call(Voice::from(&cow)),
        Cue::Call(Voice::from(&far)),
    ]);
    app.update();
    let captions = app.world().resource::<Captions>();
    assert!(captions.ambience.contains("雨声"));
    assert_eq!(captions.recent.len(), 2);
    assert_eq!(
        captions.recent[0].text,
        format!("敲击 · {}", block_def(block::STONE).name)
    );
    assert_eq!(captions.recent[1].text, "牛叫声");
    assert_eq!(
        captions.recent[1].origin,
        Some(Vec3::new(cow.x, cow.y, cow.z))
    );
    assert!(app.world().resource::<GameSession>().sounds.is_empty());
    for _ in 0..30 {
        app.update();
    }
    assert!(app.world().resource::<Captions>().recent.is_empty());
    app.world_mut()
        .resource_mut::<GameSettings>()
        .show_sound_captions = false;
    app.world_mut()
        .resource_mut::<GameSession>()
        .sounds
        .push(Cue::Splash);
    app.update();
    let captions = app.world().resource::<Captions>();
    assert!(captions.ambience.is_empty() && captions.recent.is_empty());
}

#[test]
fn unavailable_output_drops_cues_without_spawning_more_players() {
    let mut app = app_with_audio(false);
    for _ in 0..20 {
        app.world_mut()
            .resource_mut::<GameSession>()
            .sounds
            .push(Cue::Craft);
        app.update();
    }
    let world = app.world_mut();
    assert!(world.resource::<GameSession>().sounds.is_empty());
    assert_eq!(world.query::<&AudioPlayer>().iter(world).count(), 8);
}

#[test]
#[ignore = "requires a default audio device"]
fn audio_output_pauses_wind_after_each_cyclone_passes() {
    let mut app = app_with_audio(true);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    (game.player.x, game.player.y, game.player.z) = (-1000., 120., 0.);
    let wind = |app: &mut App| {
        let world = app.world_mut();
        let (track, sink) = world
            .query::<(&Track, &AudioSink)>()
            .iter(world)
            .find(|(track, _)| track.clip == Clip::Wind)
            .unwrap();
        (track.level, sink.is_paused())
    };
    for kind in [Kind::Tropical, Kind::Temperate] {
        app.world_mut().resource_mut::<GameSession>().weather = cyclone_weather(kind, 1.);
        for _ in 0..10 {
            app.update();
        }
        let (peak, paused) = wind(&mut app);
        assert!(peak > 0.6 && !paused);
        app.world_mut().resource_mut::<GameSession>().weather = cyclone_weather(kind, 0.24);
        app.update();
        let (fading, paused) = wind(&mut app);
        assert!(fading < peak && fading > 0. && !paused);
        for _ in 0..9 {
            app.update();
        }
        assert_eq!(wind(&mut app), (0., true));
    }
}

#[test]
#[ignore = "requires a default audio device"]
fn audio_output_tree_sounds_follow_world_pause_and_distance() {
    let mut app = app_with_audio(true);
    app.update();
    let mut game = app.world_mut().resource_mut::<GameSession>();
    let origin = Vec3::from_array(game.player.eye_pos());
    game.sounds.push(Cue::Tree {
        sound: TreeSound::Crown,
        origin,
        duration: 1.5,
    });
    let tree_sink = |app: &mut App| {
        let world = app.world_mut();
        let (_, sink) = world
            .query::<(&Effect, &AudioSink)>()
            .iter(world)
            .find(|(effect, _)| matches!(effect.cue, Cue::Tree { .. }))
            .unwrap();
        (sink.is_paused(), sink.volume())
    };
    app.update();
    let (paused, near) = tree_sink(&mut app);
    assert!(!paused && near > 0.);
    app.world_mut().resource_mut::<UiState>().modal = ActiveModal::Pause;
    app.update();
    assert!(tree_sink(&mut app).0);
    app.world_mut().resource_mut::<UiState>().modal = ActiveModal::None;
    app.world_mut().resource_mut::<GameSession>().player.x += 19.;
    app.update();
    let (paused, far) = tree_sink(&mut app);
    assert!(!paused && far > 0. && far < near);
}

#[test]
#[ignore = "requires a default audio device"]
fn audio_output_replaces_a_call_with_the_victims_reaction() {
    let mut app = app_with_audio(true);
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.world.ensure_chunk(0, 0);
    (game.player.x, game.player.y, game.player.z) = (8., 120., 8.);
    game.mobs.spawn_mob(MobKind::Cow, 8., 120., 9.);
    let voice = Voice::from(&game.mobs.mobs[0]);
    for _ in 0..20 {
        app.update();
    }
    let world = app.world_mut();
    let (effect, sink) = world.query::<(&Effect, &AudioSink)>().single(world);
    assert_eq!(effect.cue, Cue::Call(voice));
    assert!(sink.volume() > 0.);
    world
        .resource_mut::<GameSession>()
        .sounds
        .push(Cue::MobHurt(voice));
    app.update();
    std::thread::sleep(std::time::Duration::from_millis(100));
    app.update();
    let world = app.world_mut();
    let (effect, sink) = world.query::<(&Effect, &AudioSink)>().single(world);
    assert_eq!(effect.cue, Cue::MobHurt(voice));
    assert!(sink.volume() > 0.);
}

#[test]
#[ignore = "requires a default audio device"]
fn audio_output_crossfades_mutes_and_releases_effects() {
    let mut app = app_with_audio(true);
    let volume = |app: &mut App, clip| {
        let world = app.world_mut();
        let (_, sink) = world
            .query::<(&Track, &AudioSink)>()
            .iter(world)
            .find(|(track, _)| track.clip == clip)
            .expect("audio output missing");
        if sink.is_paused() {
            0.
        } else {
            sink.volume()
        }
    };
    app.world_mut().resource_mut::<GameSession>().sun_dir.y = 0.9;
    for _ in 0..35 {
        app.update();
    }
    let day = volume(&mut app, Clip::Day);
    assert!(day > 0.);
    app.world_mut().resource_mut::<GameSession>().scene = SceneMode::Space;
    app.update();
    assert!(volume(&mut app, Clip::Day) < day && volume(&mut app, Clip::Day) > 0.);
    assert!(volume(&mut app, Clip::Orbit) > 0.);
    app.world_mut().resource_mut::<GameSettings>().audio.muted = true;
    app.update();
    assert_eq!(volume(&mut app, Clip::Orbit), 0.);
    let world = app.world_mut();
    assert_eq!(world.query::<&Effect>().iter(world).count(), 1);
    world.resource_mut::<GameSettings>().audio.muted = false;
    world.query::<&mut Window>().single_mut(world).focused = false;
    app.update();
    assert_eq!(volume(&mut app, Clip::Orbit), 0.);
    std::thread::sleep(std::time::Duration::from_secs(2));
    app.update();
    let world = app.world_mut();
    assert_eq!(world.query::<&Effect>().iter(world).count(), 0);
}
