use super::*;
use crate::{session_tests::Scratch, state::SceneMode};
use voxorb_core::block_ids::item;

#[test]
fn surface_water_weather_and_space_choose_distinct_layers() {
    let file = Scratch::new("soundscape");
    let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
    game.sun_dir.y = 0.8;
    game.player.y = 120.;
    game.player.x = -1000.;
    game.weather.precipitation = 1.;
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
        Cue::Place(block::OAK_DOOR)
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
    let (game, mut settings) = GameSession::bootstrap(&file.options()).unwrap();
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
