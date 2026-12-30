//! The two map layers share the location, scale and a frozen playback origin.
use super::{
    button, description, draw_weather, label, text, Layer, MapView, DAYS, MINT, MUTED, PANEL, TEXT,
};
use crate::{
    state::GameSession,
    weather::{cyclones::Kind, maps::ASPECT, WeatherMode},
};
use bevy::math::Vec2;
use bevy_egui::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Stroke, Ui};
use voxorb_core::orbits::solar_day_period;

#[derive(Default)]
pub(super) struct Timeline {
    origin: Option<(f64, usize)>,
    playing: bool,
    hour: f32,
}

impl Timeline {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        game: &GameSession,
        map: &mut MapView,
        day: &mut usize,
        area: Rect,
        s: f32,
    ) {
        let (h, m) = game.local_time();
        let now = (game.simulation_seconds, (h * 60 + m) as usize);
        if *day != 0 && self.origin.is_none() {
            self.origin = Some(now);
        }
        let row = area.left_bottom() - vec2(0., 61. * s);
        let button_at = |x| row + vec2(x * s, 0.);
        let live = self.origin.is_none();
        if button(ui, row, 68., "实况", live, s) {
            *self = Self::default();
            *day = 0;
        }
        let play_label = if self.playing { "暂停" } else { "播放" };
        if button(ui, button_at(76.), 68., play_label, self.playing, s) {
            self.origin.get_or_insert(now);
            self.playing = !self.playing;
        }
        if button(ui, button_at(166.), 32., "−", false, s) {
            self.origin.get_or_insert(now);
            *day = day.saturating_sub(1);
        }
        if button(ui, button_at(284.), 32., "+", false, s) {
            self.origin.get_or_insert(now);
            *day = (*day + 1).min(DAYS - 1);
        }
        text(
            ui.painter(),
            button_at(241.),
            Align2::CENTER_CENTER,
            format!("第 {} 天", *day + 1),
            15. * s,
            TEXT,
        );
        if self.playing {
            self.hour = (self.hour + ui.input(|i| i.stable_dt.min(0.1)) * 1.5) % 24.;
            ui.ctx().request_repaint();
        }
        let track = Rect::from_min_max(
            area.left_bottom() - vec2(0., 34. * s),
            area.right_bottom() - vec2(0., 13. * s),
        );
        let response = ui
            .interact(
                track,
                ui.id().with("map-timeline"),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(pos) = response.interact_pointer_pos() {
            self.origin.get_or_insert(now);
            self.playing = false;
            self.hour =
                (((pos.x - track.left()) / track.width()).clamp(0., 1.) * 144.).round() / 6.;
        }
        let p = ui.painter();
        let t = self.hour / 24.;
        let x = track.left() + track.width() * t;
        let y = track.center().y;
        p.line_segment(
            [track.left_center(), track.right_center()],
            Stroke::new(4. * s, Color32::from_rgb(53, 79, 99)),
        );
        p.line_segment([track.left_center(), pos2(x, y)], Stroke::new(4. * s, MINT));
        for i in 0..=8 {
            let at = pos2(track.left() + track.width() * i as f32 / 8., y);
            p.circle_filled(at, 3. * s, MUTED);
            text(
                p,
                at + vec2(0., 16. * s),
                Align2::CENTER_CENTER,
                format!("+{}h", i * 3),
                12. * s,
                MUTED,
            );
        }
        p.circle_filled(pos2(x, y), 7. * s, MINT);
        let (seconds, start) = self.origin.unwrap_or(now);
        let minutes = (*day * 1440) + (self.hour * 60.).round() as usize;
        map.time = seconds
            + minutes as f64 / 1440. * solar_day_period(&game.current_system, &game.current_body);
        let local = start + minutes;
        let stamp = if self.origin.is_none() {
            "实时观测"
        } else {
            "预报时刻"
        };
        text(
            p,
            button_at(345.),
            Align2::LEFT_CENTER,
            format!(
                "{stamp}  {:02}:{:02}   ·   +{} 小时 {:02} 分",
                local / 60 % 24,
                local % 60,
                minutes / 60,
                minutes % 60
            ),
            15. * s,
            MINT,
        );
        let status = if game.weather_mode == WeatherMode::Auto {
            "自动天气"
        } else {
            "手动天气已锁定"
        };
        text(
            p,
            pos2(area.right(), row.y),
            Align2::RIGHT_CENTER,
            status,
            14. * s,
            MUTED,
        );

        let h = area.height() - 94. * s;
        let w = (area.width() - 245. * s).min(h * ASPECT);
        let plot = Rect::from_center_size(
            pos2(area.left() + w * 0.5, area.top() + h * 0.5),
            vec2(w, w / ASPECT),
        );
        let side = Rect::from_min_max(
            pos2(plot.right() + 15. * s, plot.top()),
            pos2(area.right(), plot.bottom()),
        );
        let at = |x, y| side.min + vec2(x, y) * s;
        ui.painter().rect_filled(side, 8., PANEL);
        label(ui.painter(), at(14., 22.), "观测范围", 15. * s, TEXT);
        for (i, name) in ["广域", "区域", "近地"].into_iter().enumerate() {
            let width = (side.width() / s - 36.) / 3.;
            if button(
                ui,
                at(13. + (width + 5.) * i as f32, 56.),
                width,
                name,
                map.zoom == i,
                s,
            ) && map.zoom != i
            {
                map.zoom = i;
                map.texture = None;
            }
        }
        let width = map.span(game.current_body.size_blocks);
        let uv = draw_map(ui, plot, map, game, width, s);
        let (pos, conditions) = map.inspect(game, uv);
        let p = ui.painter();
        let center = uv == Vec2::splat(0.5);
        let (site_hour, site_minute) = if center {
            (local / 60 % 24, local % 60)
        } else {
            let (h, m) = game.time_at_longitude(map.time, pos.x as f64);
            (h as usize, m as usize)
        };
        text(
            p,
            at(side.width() / s - 14., 100.),
            Align2::RIGHT_CENTER,
            format!("{site_hour:02}:{site_minute:02}"),
            14. * s,
            MINT,
        );
        label(
            p,
            at(14., 100.),
            if center {
                "人物所在地"
            } else {
                "光标位置"
            },
            14. * s,
            MINT,
        );
        label(
            p,
            at(14., 126.),
            format!("X {}    Z {}", pos.x, pos.y),
            13. * s,
            MUTED,
        );
        draw_weather(
            p,
            conditions.sky(),
            site_hour,
            Rect::from_center_size(at(42., 173.), vec2(57., 57.) * s),
        );
        label(p, at(80., 164.), conditions.label(), 20. * s, TEXT);
        label(
            p,
            at(80., 189.),
            if conditions.sky().wet() {
                format!(
                    "{}强度 {:.0}%",
                    if conditions.snow { "降雪" } else { "降雨" },
                    conditions.precipitation * 100.
                )
            } else {
                "无降水".to_owned()
            },
            13. * s,
            MUTED,
        );
        label(
            p,
            at(14., 224.),
            format!(
                "{}   ·   {:.1} 格/秒",
                description(conditions),
                conditions.wind.length()
            ),
            13. * s,
            TEXT,
        );
        label(
            p,
            at(14., 253.),
            format!("图幅宽度  {:.0} 格", width),
            13. * s,
            MUTED,
        );
        legend(ui, side, map.layer, s);
    }
}

fn draw_map(ui: &Ui, rect: Rect, map: &MapView, game: &GameSession, width: f32, s: f32) -> Vec2 {
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 0., PANEL);
    if let Some(id) = map.texture {
        p.image(
            id,
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        text(
            &p,
            rect.center(),
            Align2::CENTER_CENTER,
            "正在测绘地表…",
            17. * s,
            MINT,
        );
        return Vec2::splat(0.5);
    }
    let c = rect.center();
    let radar = map.layer == Layer::Radar;
    let grid = Stroke::new(
        1_f32,
        Color32::from_white_alpha(if radar { 62 } else { 27 }),
    );
    if radar {
        for r in [0.15, 0.30, 0.45] {
            p.circle_stroke(c, rect.height() * r, grid);
            let at = c + vec2(0.707, -0.707) * rect.height() * r;
            p.rect_filled(
                Rect::from_center_size(at, vec2(61., 19.) * s),
                4.,
                Color32::from_black_alpha(137),
            );
            text(
                &p,
                at,
                Align2::CENTER_CENTER,
                format!("{:.0} 格", r * width / ASPECT),
                11. * s,
                TEXT,
            );
        }
        p.hline(rect.x_range(), c.y, grid);
        p.vline(c.x, rect.y_range(), grid);
    } else {
        for i in 1..8 {
            p.vline(
                rect.left() + rect.width() * i as f32 / 8.,
                rect.y_range(),
                grid,
            );
        }
        for i in 1..5 {
            p.hline(
                rect.left()..=rect.right(),
                rect.top() + rect.height() * i as f32 / 5.,
                grid,
            );
        }
    }
    for (uv, storm) in map.storm_centers(game) {
        let kind = storm.kind;
        let eye = rect.min + vec2(uv.x * rect.width(), uv.y * rect.height());
        if !rect.contains(eye) {
            continue;
        }
        let color = super::color(match kind {
            Kind::Tropical => super::Sky::TropicalCyclone,
            Kind::Temperate => super::Sky::TemperateCyclone,
        });
        let side = if eye.x > rect.right() - 155. * s {
            -1.
        } else {
            1.
        };
        let offset = vec2(
            42. * side,
            if eye.y < rect.top() + 80. * s {
                53.
            } else {
                -53.
            },
        ) * s;
        let tropical = kind == Kind::Tropical;
        let tag = Rect::from_center_size(
            eye + offset + vec2(39. * side * s, 0.),
            vec2(80., if tropical { 42. } else { 23. }) * s,
        );
        let leader = [eye + offset.normalized() * 13. * s, eye + offset];
        p.line_segment(leader, Stroke::new(2.5 * s, Color32::from_black_alpha(160)));
        p.line_segment(leader, Stroke::new(1.2 * s, color));
        if !tropical {
            p.circle_stroke(eye, 6. * s, Stroke::new(2. * s, color));
        }
        p.rect_filled(tag, 4., Color32::from_rgb(15, 31, 45));
        if tropical {
            text(
                &p,
                tag.center() + vec2(0., 9. * s),
                Align2::CENTER_CENTER,
                storm.structure.stage.name(),
                12. * s,
                TEXT,
            );
        }
        text(
            &p,
            tag.center() - vec2(0., if tropical { 9. * s } else { 0. }),
            Align2::CENTER_CENTER,
            kind.name(),
            14. * s,
            color,
        );
    }
    let hint = rect.min + vec2(13., 13.) * s;
    p.rect_filled(
        Rect::from_min_size(hint, vec2(124., 29.) * s),
        5.,
        Color32::from_black_alpha(170),
    );
    label(
        &p,
        hint + vec2(11., 14.) * s,
        if radar {
            "雨雪雷达   ↑ 北"
        } else {
            "卫星云图   ↑ 北"
        },
        14. * s,
        TEXT,
    );
    p.circle_filled(c, 9. * s, Color32::from_black_alpha(205));
    p.circle_filled(c, 6. * s, Color32::WHITE);
    p.circle_filled(c, 4. * s, Color32::from_rgb(236, 56, 81));
    if let Some(at) = ui
        .ctx()
        .pointer_hover_pos()
        .filter(|v| rect.contains(*v) && v.distance(c) > 9. * s)
    {
        p.circle_stroke(at, 7. * s, Stroke::new(3. * s, Color32::BLACK));
        p.circle_stroke(at, 7. * s, Stroke::new(1.5 * s, TEXT));
        return Vec2::new(
            (at.x - rect.left()) / rect.width(),
            (at.y - rect.top()) / rect.height(),
        );
    }
    Vec2::splat(0.5)
}

fn legend(ui: &Ui, area: Rect, layer: Layer, s: f32) {
    let p = ui.painter();
    let at = |x, y| area.left_bottom() + vec2(x, y) * s;
    let width = area.width() - 28. * s;
    p.hline(
        area.left() + 14. * s..=area.right() - 14. * s,
        at(0., -150.).y,
        Stroke::new(1_f32, Color32::from_rgb(51, 75, 97)),
    );
    let ramp = |y, name: &str, colors: &[[u8; 3]]| {
        label(p, at(14., y), name, 14. * s, TEXT);
        let start = at(65., y);
        let w = width - 51. * s;
        for i in 0..80 {
            let f = i as f32 / 80. * (colors.len() - 1) as f32;
            let j = f as usize;
            let a = colors[j];
            let b = colors[j + 1];
            let [r, g, b]: [u8; 3] = std::array::from_fn(|k| {
                (a[k] as f32 + (b[k] as f32 - a[k] as f32) * f.fract()) as u8
            });
            p.rect_filled(
                Rect::from_min_size(
                    start + vec2(i as f32 * w / 80., -6. * s),
                    vec2(w / 80. + 0.5, 12. * s),
                ),
                0.,
                Color32::from_rgb(r, g, b),
            );
        }
    };
    if layer == Layer::Radar {
        label(p, at(14., -128.), "降水回波    弱 → 强", 14. * s, MINT);
        ramp(
            -98.,
            "降雨",
            &[
                [20, 171, 163],
                [92, 235, 102],
                [255, 207, 46],
                [255, 69, 56],
            ],
        );
        ramp(
            -70.,
            "降雪",
            &[[138, 230, 255], [135, 145, 255], [227, 97, 255]],
        );
    } else {
        label(p, at(14., -128.), "云层厚度    薄 → 厚", 14. * s, MINT);
        ramp(
            -98.,
            "云层",
            &[[63, 101, 137], [156, 188, 211], [255, 255, 255]],
        );
        label(p, at(14., -70.), "白色越亮，云层越厚", 13. * s, MUTED);
    }
    label(p, at(14., -39.), "中心红点为人物位置", 13. * s, MUTED);
    label(p, at(14., -17.), "悬停查看各地天气", 13. * s, MUTED);
}
