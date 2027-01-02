//! Shared slot artwork for the HUD, inventory, crafting grid and containers.
use crate::atlas::draw_icon;
use bevy_egui::egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use voxorb_core::{
    blocks::{display_name, item_def, tool_durability, ItemStack, ToolKind, TOOL_SPEED},
    player::{GameMode, PlayerState},
};

pub(super) const GOLD: Color32 = Color32::from_rgb(255, 205, 112);
const MUTED: Color32 = Color32::from_rgb(164, 185, 205);
const INK: Color32 = Color32::from_rgb(10, 17, 27);
const MINT: Color32 = Color32::from_rgb(91, 225, 185);
const CORAL: Color32 = Color32::from_rgb(255, 104, 89);

fn condition(st: &ItemStack) -> Option<(u32, u32, Color32)> {
    let max = tool_durability(st.id);
    if max == 0 {
        return None;
    }
    let left = st.dur.unwrap_or(max).min(max);
    let color = if left * 5 <= max {
        CORAL
    } else if left * 2 <= max {
        GOLD
    } else {
        MINT
    };
    Some((left, max, color))
}

fn meter(p: &Painter, track: Rect, fraction: f32, color: Color32) {
    p.rect_filled(track.expand(1.), 2., INK);
    p.rect_filled(track, 1., Color32::from_rgb(62, 74, 88));
    let width = track.width() * fraction.clamp(0., 1.);
    if width > 0. {
        p.rect_filled(
            Rect::from_min_size(track.min, vec2(width.max(1.), track.height())),
            1.,
            color,
        );
    }
}

fn paint_slot(
    p: &Painter,
    rect: Rect,
    stack: Option<&ItemStack>,
    selected: bool,
    hover: bool,
    key: Option<usize>,
) {
    let (bg, rim) = if selected {
        (Color32::from_rgb(75, 57, 38), GOLD)
    } else if hover {
        (Color32::from_rgb(42, 63, 80), MUTED)
    } else if stack.is_some() {
        (
            Color32::from_rgb(32, 46, 62),
            Color32::from_rgb(66, 84, 104),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(17, 26, 39, 197),
            Color32::from_rgb(47, 61, 77),
        )
    };
    p.rect(
        rect,
        6.,
        bg,
        Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, rim),
        StrokeKind::Inside,
    );
    if selected {
        p.rect_filled(
            Rect::from_center_size(rect.center_top() + vec2(0., 1.5), vec2(15., 3.)),
            1.,
            GOLD,
        );
    }
    if let Some(n) = key {
        p.text(
            rect.min + vec2(5., 2.),
            Align2::LEFT_TOP,
            n.to_string(),
            FontId::monospace(11.),
            if selected { GOLD } else { MUTED },
        );
    }
    if let Some(st) = stack {
        let durability = condition(st);
        let inset = if key.is_some() { 7. } else { 4. };
        let mut icon = rect.shrink(inset);
        if durability.is_some() {
            icon = icon.translate(vec2(0., -1.5));
        }
        if key.is_some() {
            icon = icon.translate(vec2(1.5, 0.));
        } else if st.count > 1 {
            // Keep the front corner of stacked blocks clear of the count badge.
            icon = icon.translate(vec2(-1., -2.));
        }
        draw_icon(p, st.id, icon);
        if st.count > 1 {
            let font = FontId::monospace(if rect.width() < 40. { 11. } else { 12. });
            let number = p.layout_no_wrap(st.count.to_string(), font, Color32::WHITE);
            let corner = rect.right_bottom() - vec2(3., 2.);
            let pos = corner - number.size();
            p.rect_filled(
                Rect::from_min_max(pos - vec2(2., 0.), corner + vec2(2., 0.)),
                3.,
                Color32::from_black_alpha(190),
            );
            p.galley(pos, number, Color32::WHITE);
        }
        if let Some((left, max, color)) = durability {
            let track = Rect::from_center_size(
                rect.center_bottom() - vec2(0., 5.),
                vec2(rect.width() - 14., 2.5),
            );
            meter(p, track, left as f32 / max as f32, color);
        }
    }
}

pub(super) fn draw_item_badge(
    u: &mut Ui,
    stack: Option<&ItemStack>,
    selected: bool,
    size: f32,
) -> Response {
    let (rect, resp) = u.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    paint_slot(u.painter(), rect, stack, selected, resp.hovered(), None);
    if let Some(st) = stack {
        item_tooltip(&resp, st);
    }
    resp
}

pub(super) fn tool_row_label(u: &mut Ui, id: u16) {
    let (label, color) = match crate::atlas::tool_index(id).unwrap() / 5 {
        _ if voxorb_core::mobs::FishSpecies::from_bucket(id).is_some() => ("鱼桶", MINT),
        0 => ("燧石", Color32::from_rgb(159, 193, 203)),
        1 => ("石制", Color32::from_rgb(186, 184, 209)),
        2 => ("铁制", Color32::from_rgb(192, 219, 245)),
        3 => ("钻石", Color32::from_rgb(71, 231, 226)),
        4 => ("桶", MUTED),
        _ => ("其他", Color32::from_rgb(99, 220, 204)),
    };
    let (rect, _) = u.allocate_exact_size(vec2(26., 53.), Sense::hover());
    u.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.),
        color,
    );
}

pub(super) fn catalog_tile(u: &mut Ui, st: &ItemStack, equipped: bool) -> Response {
    let (rect, resp) = u.allocate_exact_size(Vec2::splat(53.), Sense::click());
    paint_slot(u.painter(), rect, None, equipped, resp.hovered(), None);
    draw_icon(u.painter(), st.id, rect.shrink(6.));
    item_tooltip(&resp, st);
    resp
}

pub(super) fn inline_icon(u: &mut Ui, id: u16, size: f32) {
    let (rect, resp) = u.allocate_exact_size(Vec2::splat(size), Sense::hover());
    draw_icon(u.painter(), id, rect);
    if hovering_item(&resp) {
        show_name(&resp, id);
    }
}

fn hovering_item(resp: &Response) -> bool {
    // Follow the hovered slot immediately without changing the delay for other UI.
    resp.hovered() && !resp.ctx.input(|i| i.pointer.any_down())
}

fn show_name(resp: &Response, id: u16) {
    resp.show_tooltip_ui(|u| {
        u.colored_label(GOLD, display_name(id));
    });
}

fn item_tooltip(resp: &Response, st: &ItemStack) {
    if !hovering_item(resp) {
        return;
    }
    if crate::atlas::tool_index(st.id).is_some() {
        resp.show_tooltip_ui(|u| describe_tool(u, st));
    } else {
        show_name(resp, st.id);
    }
}

fn describe_tool(u: &mut Ui, st: &ItemStack) {
    u.horizontal(|u| {
        u.colored_label(GOLD, display_name(st.id));
        u.weak(format!("#{}", st.id));
    });
    if let Some((left, max, color)) = condition(st) {
        u.colored_label(color, format!("耐久  {left} / {max}"));
    }
    if let Some(action) = tool_action(st.id) {
        u.label(action);
    }
    if st.fish_age_ms.is_some() {
        u.label("幼鱼 · 放回水中后继续生长");
    }
}

fn tool_action(id: u16) -> Option<String> {
    let def = item_def(id)?;
    let action = match def.tool {
        Some(ToolKind::Pickaxe) => "采石",
        Some(ToolKind::Axe) => "伐木",
        Some(ToolKind::Shovel) => "完整采集沙砾 · 掘土",
        Some(ToolKind::Sword) => return Some(format!("攻击力  {}", def.damage)),
        Some(ToolKind::Shears) => return Some("对准羊右键剪毛".into()),
        Some(ToolKind::Hoe) => return Some("右键翻耕土地".into()),
        None if id == voxorb_core::block_ids::item::TERRAIN_SCANNER => {
            return Some("右键查看地形剖面".into())
        }
        None if id == voxorb_core::block_ids::item::WEATHER_FORECASTER => {
            return Some("右键查看当地未来 30 天的天气".into())
        }
        None if voxorb_core::mobs::FishSpecies::from_bucket(id).is_some() => {
            return Some("对准水源右键放鱼".into())
        }
        None if id == voxorb_core::block_ids::item::IRON_BUCKET_WATER => {
            return Some("对准鱼右键捕捉，潜行右键倒水".into())
        }
        None if def.bucket_liquid.is_some() => return Some("右键倾倒".into()),
        None if def.can_hold_lava => return Some("可盛水或岩浆".into()),
        None if def.bucket => return Some("可盛水".into()),
        None => return None,
    };
    Some(format!("{action}速度  ×{}", TOOL_SPEED[def.tier as usize]))
}

pub(super) fn equipped_tool(u: &mut Ui, player: &PlayerState) {
    let Some(st) = &player.inventory.slots[player.selected_slot] else {
        return;
    };
    let Some(action) = tool_action(st.id) else {
        return;
    };
    u.add_space(6.);
    let (r, _) = u.allocate_exact_size(vec2(374., 44.), Sense::hover());
    let p = u.painter();
    p.rect_filled(r, 6., INK);
    draw_icon(
        p,
        st.id,
        Rect::from_center_size(r.left_center() + vec2(24., 0.), Vec2::splat(32.)),
    );
    p.text(
        r.left_center() + vec2(50., 0.),
        Align2::LEFT_CENTER,
        display_name(st.id),
        FontId::proportional(15.),
        GOLD,
    );
    p.text(
        r.left_center() + vec2(138., 0.),
        Align2::LEFT_CENTER,
        action,
        FontId::proportional(13.),
        MUTED,
    );
    if let Some((left, max, color)) = condition(st) {
        p.text(
            r.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            format!("耐久  {left} / {max}"),
            FontId::proportional(13.),
            color,
        );
    }
}

fn draw_air(p: &Painter, row: Rect, air: f32, max: f32) {
    let units = (air / max.max(0.01)).clamp(0., 1.) * 10.;
    let low = units <= 2.;
    let pulse = (p.ctx().input(|i| i.time) * 6.).sin() as f32;
    let edge = if low {
        Color32::from_rgb(255, (144. + 46. * pulse) as u8, 119)
    } else {
        Color32::from_rgb(141, 238, 255)
    };
    let fill = if low {
        Color32::from_rgb(207, 71, 64)
    } else {
        Color32::from_rgb(42, 164, 219)
    };
    for i in 0..10 {
        let center = row.right_center() - vec2(15. + (9 - i) as f32 * 16., 0.);
        let remaining = (units - i as f32).clamp(0., 1.);
        p.circle(
            center,
            6.,
            Color32::from_rgb(15, 39, 59),
            Stroke::new(
                1_f32,
                if low {
                    edge
                } else {
                    Color32::from_rgb(79, 118, 141)
                },
            ),
        );
        if remaining > 0. {
            // Shrink the active bubble continuously, keeping the empty socket visible.
            let r = 2. + 4. * remaining.sqrt();
            p.circle(center, r, fill, Stroke::new(1.2_f32, edge));
            p.circle_filled(center + vec2(-0.31, -0.34) * r, r * 0.23, Color32::WHITE);
            p.circle_filled(center + vec2(0.36, 0.35) * r, r * 0.14, edge);
        }
    }
}

pub(super) fn draw_hotbar(p: &Painter, player: &PlayerState, screen: Rect) {
    // Leave the right-hand grip clear on 4:3 displays.
    let size = (screen.width() * 0.044).clamp(30., 52.).floor();
    let width = size * 9. + 32.;
    let origin = screen.center_bottom() - vec2(width * 0.5, size + 20.);
    let dock = Rect::from_min_size(origin, vec2(width, size)).expand(6.);
    p.rect_filled(
        dock.translate(vec2(0., 3.)),
        10.,
        Color32::from_black_alpha(80),
    );
    p.rect(
        dock,
        10.,
        Color32::from_rgba_unmultiplied(9, 16, 26, 225),
        Stroke::new(1.0_f32, Color32::from_white_alpha(54)),
        StrokeKind::Inside,
    );
    let slots = &player.inventory.slots;
    for (i, st) in slots.iter().take(9).enumerate() {
        let r = Rect::from_min_size(origin + vec2((size + 4.) * i as f32, 0.), Vec2::splat(size));
        paint_slot(
            p,
            r,
            st.as_ref(),
            i == player.selected_slot,
            false,
            (size >= 40.).then_some(i + 1),
        );
    }
    let mut center = dock.center_top() - vec2(0., 20.);
    if player.mode == GameMode::Survival {
        let hearts: String = (0..10)
            .map(|i| if i * 2 < player.hp { '♥' } else { '♡' })
            .collect();
        let defense = player.inventory.total_defense();
        let show_air = player.eye_in_water || player.air < player.air_max;
        let row = Rect::from_center_size(center, vec2(dock.width(), 24.));
        p.rect_filled(row, 5., Color32::from_black_alpha(175));
        p.text(
            row.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            hearts,
            FontId::proportional(16.),
            CORAL,
        );
        let mut air_row = row;
        if defense > 0 {
            p.text(
                row.right_center() - vec2(8., 0.),
                Align2::RIGHT_CENTER,
                format!("护甲 {defense}"),
                FontId::proportional(13.),
                Color32::LIGHT_BLUE,
            );
        }
        center.y -= 29.;
        if show_air {
            if defense > 0 || row.width() < 335. {
                air_row = Rect::from_center_size(center, vec2(174., 23.));
                p.rect_filled(air_row, 8., Color32::from_black_alpha(175));
                center.y -= 29.;
            }
            draw_air(p, air_row, player.air, player.air_max);
        }
    }
    if let Some(st) = &slots[player.selected_slot] {
        let name = p.layout_no_wrap(
            display_name(st.id).into(),
            FontId::proportional(15.),
            Color32::WHITE,
        );
        let dur = condition(st).map(|(left, max, color)| {
            p.layout_no_wrap(format!("{left} / {max}"), FontId::monospace(13.), color)
        });
        let label_width = name.size().x + dur.as_ref().map_or(0., |g| g.size().x + 20.);
        let rect = Rect::from_center_size(center, vec2(label_width + 28., 28.));
        p.rect_filled(rect, 7., Color32::from_rgba_unmultiplied(9, 16, 26, 222));
        let name_pos = rect.left_center() + vec2(14., -name.size().y * 0.5);
        let separator = name_pos.x + name.size().x + 10.;
        p.galley(name_pos, name, Color32::WHITE);
        if let Some(dur) = dur {
            p.vline(
                separator,
                center.y - 6. ..=center.y + 6.,
                Stroke::new(1.0_f32, Color32::from_white_alpha(85)),
            );
            p.galley(
                pos2(separator + 10., center.y - dur.size().y * 0.5),
                dur,
                MINT,
            );
        }
    }
    if player.mining_progress > 0.01 {
        meter(
            p,
            Rect::from_center_size(screen.center() + vec2(0., 22.), vec2(78., 4.)),
            player.mining_progress,
            GOLD,
        );
    }
}

#[test]
fn hover_follows_the_occupied_slot_without_waiting_for_the_default_delay() {
    use bevy_egui::egui;
    use voxorb_core::block_ids::{block, item};

    let ctx = egui::Context::default();
    let stone = ItemStack::new(block::STONE.into(), 1, None);
    let pick = ItemStack::new(item::IRON_PICKAXE, 1, Some(17));
    let frame = |x| {
        let output = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::PointerMoved(pos2(x, 24.))],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |u| {
                    u.horizontal(|u| {
                        for stack in [Some(&stone), Some(&pick), None] {
                            draw_item_badge(u, stack, false, 40.);
                        }
                    });
                });
            },
        );
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Allow egui a sizing pass for each new popup, keeping the pointer moving.
    frame(24.);
    frame(25.);
    assert_eq!(frame(26.), [display_name(stone.id)]);
    frame(72.);
    let tool = frame(73.);
    assert!(tool.iter().any(|t| t == display_name(pick.id)));
    assert!(tool.iter().any(|t| t.contains("耐久  17 /")));
    assert!(!tool.iter().any(|t| t == display_name(stone.id)));
    assert!(frame(120.).is_empty());
}
