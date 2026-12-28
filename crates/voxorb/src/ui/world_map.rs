//! Full-screen surface map opened with Z. It shares the north-up chart
//! projection of the weather maps but renders terrain albedo only.
use super::tablet::{self, button, label, INK, MINT, MUTED, TEXT};
use crate::state::GameSession;
use crate::weather::maps::{terrain_chart_image, Chart, ASPECT};
use bevy::math::Vec2 as BVec2;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use bevy_egui::egui::{
    self, pos2, vec2, Align2, Color32, FontId, ImageData, Pos2, Rect, Stroke, TextureHandle,
    TextureOptions,
};
use std::sync::Arc;
use voxorb_core::mobs::mob_spec;

const IMAGE_W: usize = 321;
const IMAGE_H: usize = 201;
const RANGES: [f32; 3] = [512.0, 2048.0, 8192.0];
const RANGE_LABELS: [&str; 3] = ["近地", "区域", "广域"];

#[derive(Default)]
pub(super) struct WorldMap {
    zoom: usize,
    texture: Option<TextureHandle>,
    chart: Option<Chart>,
    task: Option<Task<egui::ColorImage>>,
}

impl WorldMap {
    pub fn close(&mut self) {
        self.task = None;
        self.chart = None;
        self.texture = None;
    }

    fn span(zoom: usize, size: i32) -> f32 {
        RANGES[zoom.min(RANGES.len() - 1)]
            .min(size as f32 * 0.45)
            .max(64.0)
    }

    fn prepare(&mut self, ctx: &egui::Context, game: &GameSession) {
        let size = game.current_body.size_blocks;
        let player = &game.player;
        let chart = Chart::new(
            game.current_body.seed,
            size,
            BVec2::new(player.x, player.z),
            Self::span(self.zoom, size),
        );
        if !self.chart.is_some_and(|c| c.covers(chart)) {
            self.texture = None;
            self.chart = Some(chart);
            let terrain = game.world.terrain.clone();
            self.task = Some(
                AsyncComputeTaskPool::get()
                    .spawn(async move { terrain_chart_image(chart, &terrain, IMAGE_W, IMAGE_H) }),
            );
        }
        if let Some(task) = &mut self.task {
            if let Some(image) = block_on(poll_once(task)) {
                self.texture = Some(ctx.load_texture(
                    "world-map-terrain",
                    ImageData::Color(Arc::new(image)),
                    TextureOptions::LINEAR,
                ));
                self.task = None;
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, game: &GameSession, show_markers: bool) -> bool {
        let mut close = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_black_alpha(136)))
            .show(ctx, |ui| {
                let (screen, s, closed) =
                    tablet::panel(ui, game, "地表大地图", 620., vec2(1180., 760.));
                close = closed;
                let top = pos2(screen.right() - 20. * s, screen.top() + 30. * s);
                let range_left = top.x - 310. * s;
                for (i, title) in RANGE_LABELS.into_iter().enumerate() {
                    if button(
                        ui,
                        pos2(range_left + i as f32 * 73. * s, top.y),
                        68.,
                        title,
                        self.zoom == i,
                        s,
                    ) && self.zoom != i
                    {
                        self.zoom = i;
                        self.close();
                    }
                }
                if close {
                    return;
                }
                self.prepare(ctx, game);

                let area = Rect::from_min_max(
                    screen.min + vec2(20., 64.) * s,
                    screen.max - vec2(20., 16.) * s,
                );
                let footer_h = 30. * s;
                let map_area =
                    Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - footer_h));
                let width = (map_area.height() * ASPECT).min(map_area.width());
                let plot = Rect::from_center_size(map_area.center(), vec2(width, width / ASPECT));
                let span = Self::span(self.zoom, game.current_body.size_blocks);
                let [px, py, pz] =
                    [game.player.x, game.player.y, game.player.z].map(|v| v.floor() as i32);

                let p = ui.painter().with_clip_rect(plot);
                p.rect_filled(plot, 0., INK);
                let hover_at = if let Some(texture) = &self.texture {
                    p.image(
                        texture.id(),
                        plot,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    let grid = Stroke::new(1_f32, Color32::from_white_alpha(24));
                    for i in 1..8 {
                        p.vline(
                            plot.left() + plot.width() * i as f32 / 8.,
                            plot.y_range(),
                            grid,
                        );
                    }
                    for i in 1..5 {
                        p.hline(
                            plot.x_range(),
                            plot.top() + plot.height() * i as f32 / 5.,
                            grid,
                        );
                    }
                    let center = plot.center();
                    let scale = plot.width() / span;
                    if show_markers {
                        for mob in &game.mobs.mobs {
                            let at = center
                                + vec2(
                                    (mob.x - game.player.x) * scale,
                                    (mob.z - game.player.z) * scale,
                                );
                            if plot.contains(at) {
                                let spec = mob_spec(mob.kind);
                                let color = if spec.hostile {
                                    Color32::RED
                                } else {
                                    Color32::from_rgb(spec.color[0], spec.color[1], spec.color[2])
                                };
                                p.circle_filled(
                                    at,
                                    if spec.hostile { 4. * s } else { 3. * s },
                                    color,
                                );
                            }
                        }
                        for drop in &game.drops.drops {
                            let at = center
                                + vec2(
                                    (drop.x - game.player.x) * scale,
                                    (drop.z - game.player.z) * scale,
                                );
                            if plot.contains(at) {
                                p.circle_filled(at, 2.5 * s, Color32::from_rgb(95, 225, 255));
                            }
                        }
                    }
                    let fx = -game.player.yaw.sin() * 13. * s;
                    let fz = -game.player.yaw.cos() * 13. * s;
                    p.circle_filled(center, 6. * s, Color32::from_black_alpha(160));
                    p.circle_filled(center, 3.5 * s, Color32::WHITE);
                    p.line_segment(
                        [center, center + vec2(fx, fz)],
                        Stroke::new(2.5 * s, Color32::YELLOW),
                    );
                    let hint = plot.min + vec2(12., 12.) * s;
                    p.rect_filled(
                        Rect::from_min_size(hint, vec2(146., 28.) * s),
                        5.,
                        Color32::from_black_alpha(165),
                    );
                    label(
                        &p,
                        hint + vec2(11., 14.) * s,
                        "地表地图   ↑ 北",
                        14. * s,
                        TEXT,
                    );
                    let hover = ctx
                        .pointer_hover_pos()
                        .filter(|at| plot.contains(*at) && at.distance(center) > 9. * s);
                    let hover_pos = hover.and_then(|at| {
                        let uv = BVec2::new(
                            (at.x - plot.left()) / plot.width(),
                            (at.y - plot.top()) / plot.height(),
                        );
                        let chart = self.chart?;
                        let n = chart.normal(chart.basis(), uv);
                        Some((at, chart.position(n, uv)))
                    });
                    if let Some((at, _)) = hover_pos {
                        p.circle_stroke(at, 7. * s, Stroke::new(3. * s, Color32::BLACK));
                        p.circle_stroke(at, 7. * s, Stroke::new(1.5 * s, TEXT));
                    }
                    hover_pos
                } else {
                    p.text(
                        plot.center(),
                        Align2::CENTER_CENTER,
                        "正在测绘地表…",
                        FontId::proportional(17. * s),
                        MINT,
                    );
                    ctx.request_repaint();
                    None
                };

                let p = ui.painter();
                let footer_y = area.bottom() - 12. * s;
                label(
                    p,
                    pos2(plot.left(), footer_y),
                    format!("图幅宽度  {span:.0} 格"),
                    13. * s,
                    MUTED,
                );
                let (status, tint) = if let Some((_, pos)) = hover_at {
                    let column = game.world.terrain.column_at(pos.x, pos.y);
                    (
                        format!(
                            "光标位置  X {}  Y {}  Z {}  ·  {}",
                            pos.x, column.height, pos.y, column.biome_name
                        ),
                        MINT,
                    )
                } else {
                    (format!("人物位置  X {px}  Y {py}  Z {pz}"), MUTED)
                };
                p.text(
                    pos2(plot.right(), footer_y),
                    Align2::RIGHT_CENTER,
                    status,
                    FontId::proportional(13. * s),
                    tint,
                );
            });
        close
    }
}
