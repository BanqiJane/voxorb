//! Compact, non-interactive sound captions in the lower-right HUD.
use crate::{audio::Captions, state::GameSession};
use bevy::prelude::Vec3;
use bevy_egui::egui::{self, vec2, Color32, FontId, Rect, Stroke};
use voxorb_core::perspective::Perspective;

// Up on the indicator means ahead. Rotate with the view, including front view.
fn bearing(game: &GameSession, origin: Vec3) -> Option<egui::Vec2> {
    let p = &game.player;
    let delta = vec2(origin.x - p.x, origin.z - p.z);
    if delta.length_sq() < 0.25 {
        return None;
    }
    let (s, c) = p.yaw.sin_cos();
    let dir = vec2(c * delta.x - s * delta.y, s * delta.x + c * delta.y).normalized();
    Some(if game.perspective == Perspective::ThirdFront {
        -dir
    } else {
        dir
    })
}

pub(super) fn draw(ctx: &egui::Context, game: &GameSession, captions: &Captions) {
    let ambient = !captions.ambience.is_empty();
    if !ambient && captions.recent.is_empty() {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("sound_captions"),
    ));
    let screen = ctx.screen_rect();
    let accent = Color32::from_rgb(136, 222, 241);
    let mut rows = Vec::with_capacity(5);
    if ambient {
        let label =
            painter.layout_no_wrap(captions.ambience.clone(), FontId::proportional(13.), accent);
        rows.push((label, None, 1.));
    }
    for line in &captions.recent {
        let opacity = (line.remaining / 0.6).min(1.);
        let label = painter.layout_no_wrap(
            line.text.clone(),
            FontId::proportional(15.),
            Color32::WHITE.gamma_multiply(opacity),
        );
        rows.push((
            label,
            line.origin.and_then(|pos| bearing(game, pos)),
            opacity,
        ));
    }
    let width = rows
        .iter()
        .map(|(text, ..)| text.size().x + 48.)
        .fold(122., f32::max);
    let height = 12. + rows.len() as f32 * 24.;
    // Lift above the hotbar and oxygen meter in narrow windows.
    let bottom = if screen.width() * 0.30 < width + 38. {
        154.
    } else {
        14.
    };
    let rect = Rect::from_min_size(
        screen.right_bottom() - vec2(width + 14., height + bottom),
        vec2(width, height),
    );
    let alpha = if ambient { 1. } else { rows.last().unwrap().2 };
    painter.rect_filled(
        rect,
        7.,
        Color32::from_rgba_unmultiplied(9, 16, 26, 205).gamma_multiply(alpha),
    );
    for (i, (label, dir, opacity)) in rows.into_iter().enumerate() {
        let center = rect.min + vec2(19., 18. + 24. * i as f32);
        let ink = accent.gamma_multiply(opacity);
        if let Some(dir) = dir {
            let tip = center + dir * 6.;
            let tail = center - dir * 4.;
            let side = dir.rot90() * 4.;
            painter.add(egui::Shape::convex_polygon(
                vec![tip, tail + side, tail - side],
                ink,
                Stroke::NONE,
            ));
        } else if ambient && i == 0 {
            for (i, h) in [2., 5., 7., 4., 2.].into_iter().enumerate() {
                painter.vline(
                    center.x + (i as f32 - 2.) * 3.,
                    center.y - h..=center.y + h,
                    Stroke::new(1.6_f32, ink),
                );
            }
        } else {
            painter.circle_filled(center, 2.4, ink);
        }
        painter.galley(
            center + vec2(16., -label.size().y * 0.5),
            label,
            Color32::WHITE,
        );
    }
}
