//! Local forecast tablet. Each day is a full 24-hour interval from now.
mod chart;
use super::tablet::{self, button, label, INK, MINT, MUTED, TEXT};
use crate::{
    atlas::draw_weather,
    state::GameSession,
    weather::{
        forecast::{Forecast, DAYS, MINUTES, PER_DAY, PER_HOUR},
        maps::{Layer, MapView},
        Conditions, Sky, WeatherMode,
    },
};
use bevy_egui::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui,
};
use voxorb_core::block_ids::item;

const PANEL: Color32 = Color32::from_rgb(22, 42, 60);
const SKY: [Sky; 11] = [
    Sky::Clear,
    Sky::Fair,
    Sky::Cloudy,
    Sky::Overcast,
    Sky::Fog,
    Sky::Rain,
    Sky::Storm,
    Sky::Snow,
    Sky::Downpour,
    Sky::TropicalCyclone,
    Sky::TemperateCyclone,
];

fn color(sky: Sky) -> Color32 {
    match sky {
        Sky::Clear => Color32::from_rgb(255, 202, 86),
        Sky::Fair => Color32::from_rgb(143, 221, 223),
        Sky::Cloudy => Color32::from_rgb(118, 171, 210),
        Sky::Overcast => Color32::from_rgb(105, 121, 157),
        Sky::Fog => Color32::from_rgb(175, 205, 182),
        Sky::Rain => Color32::from_rgb(61, 150, 255),
        Sky::Storm => Color32::from_rgb(193, 142, 255),
        Sky::Snow => Color32::from_rgb(229, 250, 255),
        Sky::Downpour => Color32::from_rgb(48, 103, 232),
        Sky::TropicalCyclone => Color32::from_rgb(255, 98, 86),
        Sky::TemperateCyclone => Color32::from_rgb(255, 164, 74),
    }
}

fn description(c: Conditions) -> String {
    if c.regime.cyclone.eye {
        "热带气旋 · 风眼".to_owned()
    } else if let Some(stage) = c.regime.cyclone.stage {
        format!("热带气旋 · {}", stage.name())
    } else if c.sky() == Sky::Clear {
        "晴空".to_owned()
    } else {
        format!("{} · {}", c.label(), c.regime.dominant().name())
    }
}

fn text(p: &Painter, at: Pos2, align: Align2, value: impl ToString, size: f32, tint: Color32) {
    p.text(
        at,
        align,
        value.to_string(),
        FontId::proportional(size),
        tint,
    );
}

#[derive(Default)]
pub(crate) struct Tablet {
    forecast: Option<Forecast>,
    day: usize,
    timeline: chart::Timeline,
}

impl Tablet {
    pub fn close(&mut self) {
        self.forecast = None;
        self.day = 0;
        self.timeline = Default::default();
    }

    pub fn show(&mut self, ctx: &egui::Context, game: &GameSession, map: &mut MapView) -> bool {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_black_alpha(136)))
            .show(ctx, |ui| {
                let (screen, s, close) = tablet::frame(ui, game, item::WEATHER_FORECASTER, 680.);
                let at = |x, y| screen.min + vec2(x, y) * s;
                let right = screen.right() - 20. * s;
                let (h, m) = game.local_time();
                text(
                    ui.painter(),
                    pos2(right - 108. * s, at(0., 30.).y),
                    Align2::RIGHT_CENTER,
                    format!("地方时  {h:02}:{m:02}"),
                    15. * s,
                    MINT,
                );
                let air = game.current_body.config.atmosphere;
                if !air.has_atmosphere || !air.has_clouds || air.cloud_cover <= 0. {
                    let msg = if !air.has_atmosphere {
                        "该天体没有大气，暂无天气预报"
                    } else {
                        "当地没有云层，未来 30 天无降水"
                    };
                    text(
                        ui.painter(),
                        screen.center(),
                        Align2::CENTER_CENTER,
                        msg,
                        20. * s,
                        TEXT,
                    );
                    return close;
                }
                for (i, (layer, title)) in [
                    (Layer::Forecast, "30 天预报"),
                    (Layer::Satellite, "卫星云图"),
                    (Layer::Radar, "雨雪雷达"),
                ]
                .into_iter()
                .enumerate()
                {
                    let origin = pos2(right - (490. - 92. * i as f32) * s, at(0., 30.).y);
                    if button(ui, origin, 86., title, layer == map.layer, s) && layer != map.layer {
                        map.layer = layer;
                        if layer == Layer::Forecast {
                            self.timeline = Default::default();
                        }
                    }
                }
                if map.layer != Layer::Forecast {
                    let area = Rect::from_min_max(at(20., 60.), screen.max - vec2(20., 15.) * s);
                    self.timeline.show(ui, game, map, &mut self.day, area, s);
                    return close;
                }
                if !self.forecast.as_ref().is_some_and(|f| f.current(game)) {
                    self.forecast = Some(Forecast::new(game));
                }
                let f = self.forecast.as_ref().unwrap();
                let panel = Rect::from_min_max(at(20., 60.), pos2(right, at(0., 154.).y));
                current(ui.painter(), f, game.weather_mode, panel, s);

                let grid =
                    Rect::from_min_max(at(20., 362.), pos2(right, screen.bottom() - 49. * s));
                month(ui, grid, f, &mut self.day, s);
                let plot = Rect::from_min_max(at(20., 166.), pos2(right, at(0., 311.).y));
                detail(ui, plot, f, self.day, s);
                let legend = pos2(grid.left(), screen.bottom() - 24. * s);
                for (i, sky) in SKY.into_iter().enumerate() {
                    let pos = legend + vec2(i as f32 * 76. * s, 0.);
                    ui.painter().rect_filled(
                        Rect::from_center_size(pos + vec2(5. * s, 0.), vec2(10., 10.) * s),
                        2.,
                        color(sky),
                    );
                    label(
                        ui.painter(),
                        pos + vec2(15. * s, 0.),
                        sky.label(),
                        13. * s,
                        MUTED,
                    );
                }
                text(
                    ui.painter(),
                    pos2(right, legend.y),
                    Align2::RIGHT_CENTER,
                    "每格 24 小时",
                    13. * s,
                    MUTED,
                );
                close
            })
            .inner
    }
}

fn current(p: &Painter, f: &Forecast, mode: WeatherMode, area: Rect, s: f32) {
    let c = f.samples[0];
    let at = |x, y| area.left_center() + vec2(x, y) * s;
    p.rect_filled(area, 10., Color32::from_rgb(24, 54, 78));
    draw_weather(
        p,
        c.sky(),
        f.start_minute / 60,
        Rect::from_center_size(at(55., 0.), vec2(80., 80.) * s),
    );
    label(p, at(110., -13.), c.label(), 27. * s, TEXT);
    let cloud = if let Some(stage) = c.regime.cyclone.stage {
        stage.name()
    } else if c.sky() == Sky::Clear {
        "无云"
    } else {
        c.regime.dominant().name()
    };
    label(
        p,
        at(110., 19.),
        format!("{cloud}   ·   风速 {:.1} 格/秒", c.wind.length()),
        14. * s,
        MUTED,
    );
    let next = f.samples.iter().position(|v| v.sky() != c.sky());
    let change = if let Some(i) = next {
        format!("{} 左右转为{}", f.local_date(i), f.samples[i].label())
    } else {
        "预计维持当前天气".to_owned()
    };
    let wet = c.sky().wet();
    let precipitation = match f.precipitation_change() {
        Some(i) => {
            let event = if wet {
                "降水结束"
            } else if f.samples[i].sky() == Sky::Rain {
                "开始降雨"
            } else {
                f.samples[i].label()
            };
            format!("{} 左右{event}", f.local_date(i))
        }
        None if wet => "未来 30 天持续降水".to_owned(),
        None => "未来 30 天无降水".to_owned(),
    };
    for (frac, title, value) in [
        (
            0.36,
            if mode == WeatherMode::Auto {
                "下一次变化"
            } else {
                "手动天气已锁定"
            },
            change,
        ),
        (
            0.66,
            if wet { "降水预报" } else { "下次降水" },
            precipitation,
        ),
    ] {
        let pos = area.left_center() + vec2(area.width() * frac, 0.);
        p.vline(
            pos.x,
            area.shrink(20. * s).y_range(),
            Stroke::new(1_f32, Color32::from_rgb(55, 85, 108)),
        );
        label(p, pos + vec2(25., -15.) * s, title, 14. * s, MINT);
        label(p, pos + vec2(25., 14.) * s, value, 17. * s, TEXT);
    }
}

// Merge adjacent samples so a clear day costs one rectangle.
fn strip(p: &Painter, rect: Rect, samples: &[Conditions]) {
    let mut x = rect.left();
    for (i, v) in samples.iter().enumerate() {
        if i + 1 == samples.len() || samples[i + 1].sky() != v.sky() {
            let end = rect.left() + rect.width() * (i + 1) as f32 / samples.len() as f32;
            p.rect_filled(
                Rect::from_min_max(pos2(x, rect.top()), pos2(end, rect.bottom())),
                0.,
                color(v.sky()),
            );
            x = end;
        }
    }
}

fn month(ui: &mut Ui, grid: Rect, f: &Forecast, day: &mut usize, s: f32) {
    let top = grid.left_top() - vec2(0., 25. * s);
    label(ui.painter(), top, "未来 30 天", 18. * s, TEXT);
    label(
        ui.painter(),
        top + vec2(119. * s, 0.),
        "点击日期查看分时预报   ·   优先显示气旋和强降水",
        13. * s,
        MUTED,
    );
    if button(
        ui,
        pos2(grid.right() - 102. * s, top.y),
        102.,
        "回到现在",
        false,
        s,
    ) {
        *day = 0;
    }
    let gap = 6. * s;
    let size = vec2(
        (grid.width() - gap * 9.) / 10.,
        (grid.height() - gap * 2.) / 3.,
    );
    for i in 0..DAYS {
        let col = (i % 10) as f32;
        let row = (i / 10) as f32;
        let rect = Rect::from_min_size(
            grid.min + vec2(col * (size.x + gap), row * (size.y + gap)),
            size,
        );
        let response = ui
            .interact(
                rect,
                ui.id().with(("forecast-day", i)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            *day = i;
        }
        let selected = *day == i;
        let p = ui.painter();
        let fill = if selected {
            Color32::from_rgb(24, 76, 87)
        } else if response.hovered() {
            Color32::from_rgb(38, 66, 89)
        } else {
            PANEL
        };
        p.rect_filled(rect, 6., fill);
        if selected {
            p.rect_stroke(rect, 6., Stroke::new(1.6 * s, MINT), StrokeKind::Inside);
        }
        let title = rect.center_top() + vec2(0., 14. * s);
        text(
            p,
            title,
            Align2::CENTER_CENTER,
            format!("第 {} 天", i + 1),
            13. * s,
            if selected { MINT } else { MUTED },
        );
        let sky = f.summary[i];
        let name = if sky == Sky::Rain {
            "降雨"
        } else {
            sky.label()
        };
        let center = rect.center() + vec2(if name.chars().count() > 3 { -7. } else { 0. }, 5.) * s;
        draw_weather(
            p,
            sky,
            12,
            Rect::from_center_size(center - vec2(19. * s, 0.), vec2(32., 32.) * s),
        );
        label(p, center - vec2(2. * s, 0.), name, 13. * s, TEXT);
        let bar = Rect::from_min_max(
            rect.left_bottom() + vec2(8., -12.) * s,
            rect.right_bottom() - vec2(8., 7.) * s,
        );
        strip(p, bar, f.day(i));
    }
}

fn detail(ui: &Ui, plot: Rect, f: &Forecast, day: usize, s: f32) {
    let p = ui.painter();
    let base = day * PER_DAY;
    let title = plot.min + vec2(0., 16. * s);
    label(p, title, format!("第 {} 天", day + 1), 18. * s, MINT);
    let period = if day == 0 {
        "未来 24 小时".to_owned()
    } else {
        format!("{} 至 {} 天后", day, day + 1)
    };
    let minutes = f.day(day).iter().filter(|v| v.sky().wet()).count() * MINUTES;
    let wet = match (minutes / 60, minutes % 60) {
        (0, 0) => "无降水".to_owned(),
        (0, m) => format!("降水约 {m} 分钟"),
        (h, 0) => format!("降水约 {h} 小时"),
        (h, m) => format!("降水约 {h} 小时 {m} 分"),
    };
    label(
        p,
        title + vec2(85. * s, 0.),
        format!("{period}  ·  {wet}"),
        14. * s,
        MUTED,
    );
    let bar = Rect::from_min_max(
        plot.left_bottom() - vec2(0., 16. * s),
        plot.right_bottom() - vec2(0., 4. * s),
    );
    let cursor = ui
        .ctx()
        .pointer_hover_pos()
        .filter(|pos| plot.contains(*pos) && pos.y > title.y + 16. * s);
    let info = if let Some(pos) = cursor {
        let fraction = ((pos.x - plot.left()) / plot.width()).clamp(0., 1.);
        let i = base
            + if pos.y >= bar.top() - 4. * s {
                (fraction * PER_DAY as f32).round() as usize
            } else {
                ((fraction * 8.) as usize).min(7) * 3 * PER_HOUR
            };
        let c = f.samples[i];
        format!(
            "{}  ·  {}  ·  风速 {:.1} 格/秒",
            f.local_date(i),
            description(c),
            c.wind.length()
        )
    } else {
        "悬停查看云型和风速  ·  色带精度 10 分钟".to_owned()
    };
    text(
        p,
        pos2(plot.right(), title.y),
        Align2::RIGHT_CENTER,
        info,
        14. * s,
        if cursor.is_some() { TEXT } else { MUTED },
    );
    for i in 0..8 {
        let index = base + i * 3 * PER_HOUR;
        let c = f.samples[index];
        let x = plot.left() + plot.width() * (i as f32 + 0.5) / 8.;
        let at = |y| pos2(x, plot.top() + y * s);
        let hour = (f.start_minute / 60 + i * 3) % 24;
        text(
            p,
            at(46.),
            Align2::CENTER_CENTER,
            f.clock(index),
            13. * s,
            MUTED,
        );
        draw_weather(
            p,
            c.sky(),
            hour,
            Rect::from_center_size(at(79.), vec2(43., 43.) * s),
        );
        text(p, at(112.), Align2::CENTER_CENTER, c.label(), 14. * s, TEXT);
    }
    strip(p, bar, f.day(day));
    for i in 1..8 {
        p.vline(
            bar.left() + bar.width() * i as f32 / 8.,
            bar.y_range(),
            Stroke::new(2. * s, INK),
        );
    }
    if let Some(pos) = cursor.filter(|pos| pos.y >= bar.top() - 4. * s) {
        p.vline(
            pos.x,
            bar.expand(4. * s).y_range(),
            Stroke::new(4. * s, INK),
        );
        p.vline(
            pos.x,
            bar.expand(3. * s).y_range(),
            Stroke::new(2. * s, TEXT),
        );
    }
}
