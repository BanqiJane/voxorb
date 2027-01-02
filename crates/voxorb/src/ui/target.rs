//! Item under the crosshair, independent of the selected hotbar slot.
use super::equipment::GOLD;
use crate::{atlas::draw_icon, entity_render::drop_center, state::GameSession};
use bevy::math::{
    bounding::{BoundingSphere, RayCast3d},
    Dir3,
};
use bevy_egui::egui::{vec2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, Vec2};
use voxorb_core::{
    block_ids::item,
    blocks::display_name,
    player::{raycast_block, raycast_source, REACH},
};

pub(super) fn item_id(
    session: &GameSession,
    dir: [f32; 3],
    mob_distance: Option<f32>,
) -> Option<u16> {
    let eye = session.player.eye_pos();
    let ray = RayCast3d::new(eye, Dir3::new_unchecked(dir.into()), REACH);
    let drops = session.drops.drops.iter().filter_map(|drop| {
        // Cover the rotating sprite or cube at its current bobbing height.
        ray.sphere_intersection_at(&BoundingSphere::new(drop_center(drop), 0.2))
            .map(|d| (d, Some(drop.id)))
    });
    let boats = session.boats.iter().filter_map(|boat| {
        boat.hit_distance(eye, dir, REACH)
            .map(|d| (d, Some(item::BOAT)))
    });
    // Animals have their own captions and no item ID. Don't label the terrain behind them.
    let nearest = drops
        .chain(boats)
        .chain(mob_distance.map(|d| (d, None)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((distance, id)) = nearest {
        if session.ray_hit.is_none() || raycast_block(&session.world, eye, dir, distance).is_none()
        {
            return id;
        }
    }
    // Prefer the outlined block, including when looking through shallow water.
    let hit = session.ray_hit.or_else(|| {
        raycast_source(&session.world, eye, dir, REACH).filter(|h| (h.nx, h.ny, h.nz) != (0, 0, 0))
    })?;
    Some(hit.block_id.into())
}

pub(super) fn draw(p: &Painter, id: u16, screen: Rect, occupied: [Rect; 4]) -> Rect {
    let name = p.layout_no_wrap(
        display_name(id).into(),
        FontId::proportional(17.),
        Color32::WHITE,
    );
    let number = p.layout_no_wrap(format!("#{id}"), FontId::monospace(14.), GOLD);
    let size = vec2(48. + name.size().x + 12. + number.size().x + 14., 44.);
    let mut card = Rect::from_center_size(screen.center_top() + vec2(0., 12. + size.y * 0.5), size);
    // Keep the card centered even on narrow screens and with the debug panels open.
    for panel in occupied {
        if card.intersects(panel.expand(6.)) {
            card = card.translate(vec2(0., panel.bottom() + 6. - card.top()));
        }
    }
    p.rect(
        card,
        8.,
        Color32::from_rgba_unmultiplied(9, 16, 26, 225),
        Stroke::new(1.0_f32, Color32::from_white_alpha(54)),
        StrokeKind::Inside,
    );
    draw_icon(
        p,
        id,
        Rect::from_center_size(card.left_center() + vec2(23., 0.), Vec2::splat(34.)),
    );
    p.galley(
        card.left_center() + vec2(48., -name.size().y * 0.5),
        name,
        Color32::WHITE,
    );
    p.galley(
        card.right_center() - vec2(14. + number.size().x, number.size().y * 0.5),
        number,
        GOLD,
    );
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_tests::Scratch;
    use bevy_egui::egui;
    use voxorb_core::{block_ids::block, boats::Boat};

    #[test]
    fn nearest_visible_item_wins_and_preserves_extended_ids() {
        let file = Scratch::new("target-item");
        let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
        (game.player.x, game.player.y, game.player.z) = (8.5, 200., 10.5);
        let eye = game.player.eye_pos();
        let dir = [0., 0., -1.];
        let y = eye[1].floor() as i32;
        game.world.ensure_chunk(0, 0);
        assert_eq!(item_id(&game, dir, None), None);
        game.world.set_block(8, y, 7, block::WATER, 0);
        assert_eq!(item_id(&game, dir, None), Some(block::WATER.into()));
        game.world.set_block(8, y, 7, block::CHEST, 0);
        game.ray_hit = raycast_block(&game.world, eye, dir, REACH);
        game.drops
            .spawn_drop(8.5, eye[1] - 0.18, 6., item::SHEARS, 1);
        assert_eq!(item_id(&game, dir, None), Some(block::CHEST.into()));
        game.drops
            .spawn_drop(8.5, eye[1] - 0.18, 9., item::RAW_COPPER, 1);
        assert_eq!(item_id(&game, dir, None), Some(item::RAW_COPPER));
        assert_eq!(item_id(&game, dir, Some(1.)), None);
        game.drops.drops.clear();
        game.boats.push(Boat {
            x: 8.5,
            y: eye[1] - 0.25,
            z: 8.,
            yaw: 0.,
            speed: 0.,
            passenger: None,
        });
        assert_eq!(item_id(&game, dir, None), Some(item::BOAT));
    }

    #[test]
    fn card_centers_the_icon_name_and_id_and_clears_the_fps_panel() {
        let ctx = egui::Context::default();
        crate::atlas::load_icons(&ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 720.));
        let fps = Rect::from_center_size(egui::pos2(480., 27.), vec2(150., 30.));
        let mut card = Rect::NOTHING;
        let id = item::RAW_COPPER;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            card = draw(
                &p,
                id,
                screen,
                [fps, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING],
            );
        });
        assert_eq!(card.center().x, screen.center().x);
        assert!(card.top() > fps.bottom());
        let mut labels = Vec::new();
        let mut icon = false;
        for shape in output.shapes {
            match shape.shape {
                egui::Shape::Mesh(m) => icon = card.contains_rect(m.calc_bounds()),
                egui::Shape::Text(t) => labels.push(t.galley.text().to_owned()),
                _ => {}
            }
        }
        assert!(icon);
        assert_eq!(labels, [display_name(id), &format!("#{id}")]);
    }
}
