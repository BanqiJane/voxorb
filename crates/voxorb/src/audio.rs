//! Game audio. Simulation and menus queue successful actions, then we sample the
//! final player pose and local weather once, after both have been updated.
mod bank;
mod captions;
mod listener;
#[cfg(test)]
mod tests;
mod voices;

use crate::state::{ActiveModal, GameSession, GameSettings, PauseTab, SceneMode, UiState};
use bank::{Bank, Clip};
use bevy::{audio::Volume, prelude::*, window::PrimaryWindow};
pub(crate) use captions::Captions;
use listener::{Listener, Soundscape};
use voices::Voice;
use voxorb_core::{
    block_ids::{block, is_block_id},
    blocks::{block_def, item_def, ShapeKind},
    voyage::AudioSettings,
};

pub struct GameAudioPlugin;

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bank>()
            .init_resource::<Captions>()
            .add_systems(Startup, setup)
            .add_systems(Update, mix.after(crate::SceneSync));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TreeSound {
    Crack,
    Crown,
    Impact,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cue {
    Step(u8, f32),
    Mine(u8),
    Place(u8),
    Use(u8),
    Board,
    Shear,
    Break(u8),
    Tree {
        sound: TreeSound,
        origin: Vec3,
        duration: f32,
    },
    Jump,
    Splash,
    Paddle,
    Swim,
    Hit,
    Call(Voice),
    MobHurt(Voice),
    Hurt,
    Eat,
    Pickup,
    Craft,
    Open,
    Close,
    Select,
    Travel,
    Thunder(f32),
}

impl Cue {
    // Both playback and captions respect the source's range, even when muted.
    fn audibility(self, game: &GameSession) -> f32 {
        match self {
            Self::Call(v) => v.audibility(game, false),
            Self::MobHurt(v) => v.audibility(game, true),
            Self::Tree { origin, .. } => {
                let distance = origin.distance(Vec3::from_array(game.player.eye_pos()));
                ((40. - distance) / 34.).clamp(0., 1.)
            }
            _ => 1.,
        }
    }

    pub fn interaction(target: u8, held: Option<u16>, sneak: bool) -> Self {
        if !sneak
            && (matches!(target, block::LAMP_OFF | block::LAMP_ON)
                || matches!(
                    block_def(target).shape,
                    Some(ShapeKind::Door | ShapeKind::Trapdoor | ShapeKind::FenceGate)
                ))
        {
            return Self::Use(target);
        }
        if let Some(item) = held.and_then(item_def) {
            if item.food > 0 {
                return Self::Eat;
            }
            if item.bucket {
                return Self::Splash;
            }
        }
        held.filter(|&id| is_block_id(id))
            .map_or(Self::Use(target), |id| Self::Place(id as u8))
    }
}

#[derive(Component)]
struct Track {
    clip: Clip,
    level: f32,
    rest: f32,
}

#[derive(Component)]
struct Effect {
    gain: f32,
    cue: Cue,
}

fn setup(mut commands: Commands, bank: Res<Bank>) {
    use Clip::*;
    for clip in [Day, Night, Orbit, Wind, Rain, Waves, Deep, Engine] {
        // Rodio caches a whole decoded loop. Stream the longer scores once and
        // re-arm their sinks after a rest, keeping only short ambience in loops.
        let playback = if clip.music() {
            PlaybackSettings::ONCE
        } else {
            PlaybackSettings::LOOP
        };
        commands.spawn((
            Track {
                clip,
                level: 0.,
                rest: 0.,
            },
            AudioPlayer::new(bank[&clip].clone()),
            playback.paused().with_volume(Volume::ZERO),
        ));
    }
}

impl Clip {
    fn music(self) -> bool {
        matches!(self, Self::Day | Self::Night | Self::Orbit)
    }
}

struct Levels {
    music: f32,
    ambience: f32,
    effects: f32,
}

impl Levels {
    fn new(settings: AudioSettings, focused: bool, ui: &UiState) -> Self {
        let master = if settings.muted || !focused {
            0.
        } else {
            settings.master as f32 / 100.
        };
        let preview = ui.modal == ActiveModal::Pause && ui.pause_tab == PauseTab::Audio;
        let quiet = ui.pauses_world() && !preview;
        let gain = |percent: u8| master * percent as f32 / 100.;
        Self {
            music: gain(settings.music) * if quiet { 0.46 } else { 0.8 },
            ambience: gain(settings.ambience) * if quiet { 0.22 } else { 0.7 },
            effects: gain(settings.effects),
        }
    }

    fn effect(&self, effect: &Effect, game: &GameSession) -> f32 {
        let level = match effect.cue {
            Cue::Thunder(_) | Cue::Call(_) => self.ambience,
            _ => self.effects,
        };
        effect.gain * level * effect.cue.audibility(game)
    }
}

impl Track {
    fn fade(&mut self, target: f32, dt: f32) {
        let step = if self.clip.music() { dt / 3. } else { dt * 1.4 };
        self.level += (target - self.level).clamp(-step, step);
    }
}

const MAX_EFFECTS: usize = 16;

fn mix(
    mut commands: Commands,
    mut session: ResMut<GameSession>,
    (ui, settings, bank): (Res<UiState>, Res<GameSettings>, Res<Bank>),
    (time, window): (Res<Time<Real>>, Query<&Window, With<PrimaryWindow>>),
    (mut listener, mut captions): (Local<Listener>, ResMut<Captions>),
    mut tracks: Query<(Entity, &mut Track, &AudioSink)>,
    effects: Query<(&Effect, Option<&AudioSink>)>,
) {
    let show_captions = settings.show_sound_captions && !ui.pauses_world();
    if !show_captions {
        captions.clear();
        if tracks.is_empty() {
            session.sounds.clear();
            return;
        }
    }

    let dt = time.delta_secs().min(0.25);
    let focused = window.get_single().is_ok_and(|win| win.focused);
    let levels = Levels::new(settings.audio, focused, &ui);
    let scene = Soundscape::new(&session);
    listener.observe(&mut session, &ui, &scene, dt);
    if show_captions {
        captions.update(&session, &scene, dt);
    }
    // Captions also work without an output device. Never queue players
    // without sinks in that case, even during a long session.
    if tracks.is_empty() {
        session.sounds.clear();
        return;
    }
    for (entity, mut track, sink) in &mut tracks {
        if sink.empty() {
            track.rest = 16.;
            commands.entity(entity).remove::<AudioSink>();
            continue;
        }
        let clip = track.clip;
        let gain = if clip.music() {
            levels.music
        } else {
            levels.ambience
        };
        let target = scene.level(clip);
        track.fade(target, dt);
        if target > 0. && gain > 0. {
            track.rest = (track.rest - dt).max(0.);
        }
        let volume = gain * track.level;
        if volume <= 0. || track.rest > 0. {
            if !sink.is_paused() {
                sink.pause();
            }
        } else {
            sink.set_volume(volume);
            if clip == Clip::Engine {
                sink.set_speed(0.78 + 0.53 * track.level);
            }
            if sink.is_paused() {
                sink.play();
            }
        }
    }

    let mut slots = MAX_EFFECTS.saturating_sub(effects.iter().count());
    for (effect, sink) in &effects {
        if let Some(sink) = sink {
            // A falling tree freezes with the world. Keep its creaks in sync
            // without pausing interface sounds or carrying them into orbit.
            if matches!(effect.cue, Cue::Tree { .. }) {
                if session.scene == SceneMode::Space {
                    sink.stop();
                    continue;
                }
                if ui.pauses_world() {
                    sink.pause();
                    continue;
                }
                if sink.is_paused() {
                    sink.play();
                }
            }
            if matches!(effect.cue, Cue::Call(v) | Cue::MobHurt(v) if v.interrupted(&session.sounds))
            {
                sink.stop();
            } else {
                sink.set_volume(levels.effect(effect, &session));
            }
        }
    }
    for &cue in &session.sounds {
        if slots == 0 {
            break;
        }
        let (clip, gain, speed) = cue.sample(listener.pitch());
        let effect = Effect { gain, cue };
        let volume = levels.effect(&effect, &session);
        if volume > 0. {
            commands.spawn((
                effect,
                AudioPlayer::new(bank[&clip].clone()),
                PlaybackSettings::DESPAWN
                    .with_speed(speed)
                    .with_volume(Volume::new(volume)),
            ));
            slots -= 1;
        }
    }
    session.sounds.clear();
}
