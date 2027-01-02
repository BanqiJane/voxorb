//! Short-lived sound descriptions, independent of the output device and volume.
use super::{Clip, Cue, GameSession, Soundscape, TreeSound};
use bevy::prelude::*;
use voxorb_core::{
    blocks::block_def,
    mobs::{mob_spec, MobKind},
};

#[derive(Resource, Default)]
pub(crate) struct Captions {
    pub recent: Vec<Caption>,
    pub ambience: String,
}

pub(crate) struct Caption {
    pub text: String,
    pub origin: Option<Vec3>,
    pub remaining: f32,
}

impl Captions {
    pub(super) fn clear(&mut self) {
        self.recent.clear();
        self.ambience.clear();
    }

    pub(super) fn update(&mut self, game: &GameSession, scene: &Soundscape, dt: f32) {
        self.ambience.clear();
        for (clip, label) in [
            (Clip::Rain, "雨声"),
            (Clip::Waves, "海浪声"),
            (Clip::Deep, "水下暗流"),
            (Clip::Engine, "引擎声"),
            (Clip::Wind, "风声"),
        ] {
            if scene.level(clip) > 0.05 {
                if !self.ambience.is_empty() {
                    self.ambience.push_str(" · ");
                }
                self.ambience.push_str(label);
            }
        }

        self.recent.retain_mut(|line| {
            line.remaining -= dt;
            line.remaining > 0.
        });
        for &cue in &game.sounds {
            if cue.audibility(game) <= 0. {
                continue;
            }
            if cue == Cue::Travel {
                self.recent.clear();
            }
            let origin = match cue {
                Cue::Tree { origin, .. } => Some(origin),
                Cue::Call(v) | Cue::MobHurt(v) => Some(v.pos),
                _ => None,
            };
            let text = description(cue, game);
            // A held mining action or repeated footsteps refresh one line.
            self.recent.retain(|line| line.text != text);
            self.recent.push(Caption {
                text,
                origin,
                remaining: 2.5,
            });
            if self.recent.len() > 4 {
                self.recent.remove(0);
            }
        }
    }
}

fn description(cue: Cue, game: &GameSession) -> String {
    match cue {
        Cue::Step(id, _) => format!("脚步 · {}", block_def(id).name),
        Cue::Mine(id) => format!("敲击 · {}", block_def(id).name),
        Cue::Place(id) => format!("放置 · {}", block_def(id).name),
        Cue::Use(id) => format!("互动 · {}", block_def(id).name),
        Cue::Board => "登上木船".into(),
        Cue::Shear => "剪羊毛".into(),
        Cue::Break(id) => format!("破坏 · {}", block_def(id).name),
        Cue::Tree { sound, .. } => match sound {
            TreeSound::Crack => "树干开裂",
            TreeSound::Crown => "树冠扫过",
            TreeSound::Impact => "树木倒地",
        }
        .into(),
        Cue::Jump => "起跳".into(),
        Cue::Splash => "水花飞溅".into(),
        Cue::Paddle if game.player.mounted_boat.is_some() => "船桨划水".into(),
        Cue::Paddle => "水面划水".into(),
        Cue::Swim => "水下划水".into(),
        Cue::Hit => "攻击命中".into(),
        Cue::Call(v) => {
            let action = match v.kind {
                MobKind::Fish(_) | MobKind::Tadpole => "摆尾",
                MobKind::Squid => "喷水",
                MobKind::SeaTurtle => "游动",
                MobKind::Zombie => "低吼",
                _ => "叫声",
            };
            format!("{}{}", mob_spec(v.kind).name, action)
        }
        Cue::MobHurt(v) => format!("{}受伤", mob_spec(v.kind).name),
        Cue::Hurt => "玩家受伤".into(),
        Cue::Eat => "进食".into(),
        Cue::Pickup => "拾取物品".into(),
        Cue::Craft => "合成物品".into(),
        Cue::Open => "打开界面".into(),
        Cue::Close => "关闭界面".into(),
        Cue::Select => "切换物品".into(),
        Cue::Travel if game.scene == crate::state::SceneMode::Space => "进入太空".into(),
        Cue::Travel => "进入地表".into(),
        Cue::Thunder(_) => "雷声".into(),
    }
}
