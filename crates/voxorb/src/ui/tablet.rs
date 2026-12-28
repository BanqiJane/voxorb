//! Shared casing, title bar and controls for the handheld instruments.
use crate::{atlas::draw_icon, state::GameSession};
use bevy_egui::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui,
};
use voxorb_core::blocks::display_name;

pub(super) const MINT: Color32 = Color32::from_rgb(155, 237, 224);
pub(super) const ROCK: Color32 = Color32::from_rgb(99, 119, 137);
pub(super) const DEEP: Color32 = Color32::from_rgb(61, 79, 104);
pub(super) const TEXT: Color32 = Color32::from_rgb(226, 241, 249);
pub(super) const MUTED: Color32 = Color32::from_rgb(165, 191, 208);
pub(super) const INK: Color32 = Color32::from_rgb(13, 25, 37);
pub(super) const GOLD: Color32 = Color32::from_rgb(255, 202, 89);

pub(super) fn frame(
    ui: &mut Ui,
    game: &GameSession,
    item: u16,
    min_height: f32,
) -> (Rect, f32, bool) {
    shell(
        ui,
        game,
        display_name(item),
        Some(item),
        min_height,
        vec2(1120., 730.),
    )
}

pub(super) fn panel(
    ui: &mut Ui,
    game: &GameSession,
    title: &str,
    min_height: f32,
    max_size: egui::Vec2,
) -> (Rect, f32, bool) {
    shell(ui, game, title, None, min_height, max_size)
}

fn shell(
    ui: &mut Ui,
    game: &GameSession,
    title: &str,
    item: Option<u16>,
    min_height: f32,
    max_size: egui::Vec2,
) -> (Rect, f32, bool) {
    let player = &game.player;
    let [x, y, z] = [player.x, player.y, player.z].map(|v| v.floor() as i32);
    let area = ui.max_rect();
    let size = (area.size() * 0.93).min(max_size);
    let s = (size.x / 1024.).min(size.y / min_height).min(1.);
    let body = Rect::from_center_size(area.center(), size);
    let screen = body.shrink(20. * s);
    let p = ui.painter();
    bezel(p, body, screen, s);
    let top = screen.min + vec2(20., 30.) * s;
    let title_at = if let Some(item) = item {
        draw_icon(
            p,
            item,
            Rect::from_center_size(top + vec2(18., 0.) * s, vec2(40., 40.) * s),
        );
        top + vec2(47., 0.) * s
    } else {
        top + vec2(4., 0.) * s
    };
    label(p, title_at, title, 21. * s, TEXT);
    label(
        p,
        top + vec2(183., 0.) * s,
        format!("{}    ·    X {x}    Y {y}    Z {z}", game.current_body.name),
        14. * s,
        MUTED,
    );
    let close = button(
        ui,
        pos2(screen.right() - 106. * s, top.y),
        86.,
        "关闭  Esc",
        false,
        s,
    );
    (screen, s, close)
}

fn bezel(p: &Painter, body: Rect, screen: Rect, s: f32) {
    let side = body.right_center();
    for (dy, h, col) in [(-81., 47., GOLD), (-20., 38., ROCK), (31., 38., ROCK)] {
        p.rect_filled(
            Rect::from_center_size(side + vec2(1., dy) * s, vec2(9., h) * s),
            3.,
            col,
        );
    }
    p.rect_filled(
        body.translate(vec2(0., 6. * s)),
        25.,
        Color32::from_black_alpha(160),
    );
    p.rect(
        body,
        24.,
        Color32::from_rgb(36, 52, 68),
        Stroke::new(2_f32, ROCK),
        StrokeKind::Inside,
    );
    p.rect_filled(body.shrink(5. * s), 20., Color32::from_rgb(7, 14, 23));
    p.rect(
        screen,
        9.,
        INK,
        Stroke::new(1_f32, DEEP),
        StrokeKind::Outside,
    );
    p.circle_filled(body.center_top() + vec2(0., 11. * s), 3. * s, DEEP);
    p.circle_filled(body.left_top() + vec2(34., 11.) * s, 2.5 * s, MINT);
    p.rect_filled(
        Rect::from_center_size(body.center_bottom() - vec2(0., 10. * s), vec2(83., 3.) * s),
        2.,
        ROCK,
    );
}

pub(super) fn label(p: &Painter, at: Pos2, text: impl ToString, size: f32, color: Color32) {
    p.text(
        at,
        Align2::LEFT_CENTER,
        text.to_string(),
        FontId::proportional(size),
        color,
    );
}

pub(super) fn button(
    ui: &mut Ui,
    at: Pos2,
    width: f32,
    text: &str,
    selected: bool,
    s: f32,
) -> bool {
    let rect = Rect::from_min_size(at - vec2(0., 15. * s), vec2(width, 30.) * s);
    let response = ui.interact(rect, ui.auto_id_with("tablet-button"), egui::Sense::click());
    ui.skip_ahead_auto_ids(1);
    let color = if selected {
        MINT
    } else if response.hovered() {
        DEEP
    } else {
        Color32::from_rgb(39, 57, 76)
    };
    let p = ui.painter();
    p.rect_filled(rect, 5., color);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(14. * s),
        if selected { INK } else { TEXT },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
