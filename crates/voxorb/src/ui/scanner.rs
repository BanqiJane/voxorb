//! Handheld terrain profiler. Coordinates follow the local surface chart.
mod section;

use super::tablet::{self, button, label, DEEP, GOLD, INK, MINT as CAVE, MUTED, ROCK, TEXT};
use crate::state::GameSession;
use bevy_egui::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui,
};
use section::{Scan, Section};
use voxorb_core::{block_ids::item, blocks::display_name};

const WATER: Color32 = Color32::from_rgb(46, 139, 221);
const LAVA: Color32 = Color32::from_rgb(255, 118, 41);
const AXES: [&str; 2] = ["X", "Z"];

#[derive(Clone, Copy, PartialEq, Eq)]
struct View {
    center: [i32; 2],
    axis: usize,
    span: i32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: [0; 2],
            axis: 1,
            span: 256,
        }
    }
}

impl View {
    fn position(self, col: i32) -> [i32; 2] {
        let mut pos = self.center;
        pos[self.axis] += col - self.span / 2;
        pos
    }
}

#[derive(Default)]
pub(super) struct Scanner {
    view: View,
    scan: Option<Scan>,
}

impl Scanner {
    pub fn close(&mut self) -> Option<bevy::prelude::Image> {
        // Release the temporary chunks. Only the last completed picture goes
        // on the small display in the player's hand.
        self.scan.take()?.into_display()
    }

    pub fn show(&mut self, ctx: &egui::Context, game: &GameSession) -> bool {
        let player = &game.player;
        let here = [player.x.floor() as i32, player.z.floor() as i32];
        let mut close = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_black_alpha(136)))
            .show(ctx, |ui| {
                let (screen, s, closed) = tablet::frame(ui, game, item::TERRAIN_SCANNER, 560.);
                close = closed;
                let p = ui.painter().clone();
                let right = screen.right_top() + vec2(-20., 30.) * s;
                let reset = button(
                    ui,
                    right - vec2(204. * s, 0.),
                    108.,
                    "回到当前位置",
                    false,
                    s,
                );
                if self.scan.is_none() || reset {
                    self.view.center = here;
                    self.scan = Some(Scan::default());
                }
                let controls = Rect::from_min_size(
                    screen.min + vec2(0., 59. * s),
                    vec2(screen.width(), 53. * s),
                );
                self.view.controls(ui, controls, s);

                let plot = Rect::from_min_max(
                    screen.min + vec2(61., 134.) * s,
                    screen.max - vec2(33., 83.) * s,
                );
                let status = pos2(screen.left() + 21. * s, screen.bottom() - 24. * s);
                legend(&p, status, s);
                if let Some(scan) = self
                    .scan
                    .as_mut()
                    .unwrap()
                    .read(ctx, &game.world, self.view)
                {
                    scan.draw(ui, plot, here, player.y.floor() as i32, s);
                } else {
                    p.text(
                        plot.center(),
                        Align2::CENTER_CENTER,
                        "正在扫描地层…",
                        FontId::proportional(16. * s),
                        CAVE,
                    );
                    ctx.request_repaint();
                }
            });
        close
    }
}

impl View {
    fn controls(&mut self, ui: &mut Ui, bar: Rect, s: f32) {
        ui.painter()
            .rect_filled(bar, 0., Color32::from_rgb(21, 36, 51));
        let origin = bar.left_center() + vec2(20. * s, 0.);
        let at = |x| origin + vec2(x * s, 0.);
        label(ui.painter(), at(0.), "横轴", 14. * s, MUTED);
        for (axis, name) in ["X 东西", "Z 南北"].into_iter().enumerate() {
            if button(
                ui,
                at(40. + axis as f32 * 68.),
                63.,
                name,
                self.axis == axis,
                s,
            ) {
                self.axis = axis;
            }
        }
        label(ui.painter(), at(199.), "跨度", 14. * s, MUTED);
        for (i, width) in [64, 128, 256, 512].into_iter().enumerate() {
            if button(
                ui,
                at(238. + i as f32 * 53.),
                48.,
                &width.to_string(),
                self.span == width,
                s,
            ) {
                self.span = width;
            }
        }
        let field = |at, width| Rect::from_min_size(at - vec2(0., 15. * s), vec2(width, 30.) * s);
        ui.put(
            field(at(453.), 67.),
            egui::DragValue::new(&mut self.span)
                .range(16..=512)
                .suffix(" 格"),
        )
        .on_hover_text("拖动或单击输入横轴格数，范围 16–512");
        let right = bar.right_center() - vec2(20. * s, 0.);
        for (axis, offset, title, step) in [
            (self.axis, 414., "中心", self.span / 4),
            (1 - self.axis, 200., "切片", 1),
        ] {
            let base = right - vec2(offset * s, 0.);
            label(
                ui.painter(),
                base,
                format!("{title} {}", AXES[axis]),
                14. * s,
                MUTED,
            );
            let value = &mut self.center[axis];
            if button(ui, base + vec2(54., 0.) * s, 28., "−", false, s) {
                *value -= step;
            }
            ui.put(
                field(base + vec2(86., 0.) * s, 82.),
                egui::DragValue::new(value).range(-10_000_000..=10_000_000),
            )
            .on_hover_text("拖动调整或单击输入坐标");
            if button(ui, base + vec2(172., 0.) * s, 28., "+", false, s) {
                *value += step;
            }
        }
    }
}

fn legend(p: &Painter, start: Pos2, s: f32) {
    let entries = [
        ("洞穴", CAVE),
        ("岩石", ROCK),
        ("深板岩", DEEP),
        ("水", WATER),
        ("岩浆", LAVA),
        ("玩家", GOLD),
    ];
    let mut at = start;
    for (name, color) in entries {
        p.rect_filled(
            Rect::from_center_size(at + vec2(6. * s, 0.), vec2(12., 12.) * s),
            2.,
            color,
        );
        label(p, at + vec2(19. * s, 0.), name, 13. * s, MUTED);
        at.x += (38. + name.chars().count() as f32 * 14.) * s;
    }
}

impl Section {
    fn draw(&self, ui: &Ui, plot: Rect, here: [i32; 2], y: i32, s: f32) {
        let p = ui.painter();
        p.image(
            self.texture.id(),
            plot,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        let font = FontId::monospace(13. * s);
        let view = self.view;
        let axis = view.axis;
        let first = view.position(0)[axis];
        let step = vec2(
            plot.width() / view.span as f32,
            plot.height() / self.height as f32,
        );
        let point = |col: i32, level: i32| {
            plot.left_bottom() + vec2((col as f32 + 0.5) * step.x, -(level as f32 + 0.5) * step.y)
        };
        let tick = Stroke::new(1_f32, ROCK);
        let dy = if self.height > 192 { 40 } else { 20 };
        for h in (0..self.height as i32).step_by(dy) {
            let pt = pos2(plot.left(), point(0, h).y);
            p.line_segment([pt, pt - vec2(6., 0.) * s], tick);
            p.text(
                pt - vec2(12., 0.) * s,
                Align2::RIGHT_CENTER,
                h,
                font.clone(),
                MUTED,
            );
        }
        label(p, plot.left_top() - vec2(42., 4.) * s, "Y", 14. * s, CAVE);
        for i in 0..=8 {
            let col = ((view.span * i) / 8).min(view.span - 1);
            let pt = pos2(point(col, 0).x, plot.bottom());
            p.line_segment([pt, pt + vec2(0., 6.) * s], tick);
            p.text(
                pt + vec2(0., 20.) * s,
                Align2::CENTER_CENTER,
                first + col,
                font.clone(),
                MUTED,
            );
        }
        label(
            p,
            plot.left_bottom() + vec2(-42., 20.) * s,
            AXES[axis],
            14. * s,
            CAVE,
        );
        let player = point(here[axis] - first, y);
        if here[1 - axis] == view.center[1 - axis] && plot.contains(player) {
            p.circle_filled(player, 7. * s, INK);
            p.circle_filled(player, 5. * s, GOLD);
            p.circle_stroke(player, 11. * s, Stroke::new(1.5_f32, GOLD));
        }
        let readout =
            if let Some(mouse) = ui.ctx().pointer_hover_pos().filter(|pt| plot.contains(*pt)) {
                let col = (((mouse.x - plot.left()) / step.x) as i32).min(view.span - 1);
                let h = (((plot.bottom() - mouse.y) / step.y) as i32).min(self.height as i32 - 1);
                let [x, z] = view.position(col);
                let pt = point(col, h);
                let cross = Stroke::new(1_f32, Color32::from_black_alpha(145));
                p.vline(pt.x, plot.y_range(), cross);
                p.hline(plot.x_range(), pt.y, cross);
                p.rect_stroke(
                    Rect::from_center_size(pt, step),
                    0.,
                    Stroke::new(2_f32, GOLD),
                    StrokeKind::Outside,
                );
                let id = self.blocks[(h * view.span + col) as usize];
                format!(
                    "X {x}     Y {h}     Z {z}       {}",
                    display_name(id.into())
                )
            } else {
                format!(
                    "{}  {} 至 {}    ·    悬停查看方块与坐标",
                    AXES[axis],
                    first,
                    first + view.span - 1
                )
            };
        p.text(
            plot.right_bottom() + vec2(10., 59.) * s,
            Align2::RIGHT_CENTER,
            readout,
            FontId::proportional(14. * s),
            TEXT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tablet_buttons_change_width_axis_center_and_slice() {
        let ctx = egui::Context::default();
        let mut view = View::default();
        let mut click = |x| {
            let pos = pos2(x, 50.);
            for pressed in [false, true, false] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 100.))),
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        view.controls(ui, Rect::from_min_max(pos2(0., 25.), pos2(1080., 75.)), 1.);
                    });
                });
            }
        };
        click(86.); // X
        click(440.); // 512
        click(830.); // move right by a quarter
        click(927.); // previous Z slice
        assert_eq!(view.span, 512);
        assert_eq!(view.position(0), [-128, -1]);
        assert_eq!(view.position(511), [383, -1]);
    }
}
