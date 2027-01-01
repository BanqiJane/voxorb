//! Slot gestures shared by the backpack, workbench and containers.
use super::{draw_icon, draw_item_badge};
use crate::state::{ActiveModal, GameSession, SceneMode, UiState};
use bevy_egui::egui::{self, PointerButton};
use voxorb_core::{
    blocks::{display_name, item_def, ItemStack},
    container::{click_slot, quick_move_to_containers, quick_move_to_inventory},
    crafting::CraftGrid,
    player::GameMode,
    world::BlockPos,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    Bag(usize),
    Armor(usize),
    Craft(usize),
    Chest(BlockPos, usize),
    Cursor,
}

impl Slot {
    fn get<'a>(
        self,
        game: &'a mut GameSession,
        ui: &'a mut UiState,
    ) -> Option<&'a mut Option<ItemStack>> {
        match self {
            Self::Bag(i) => game.player.inventory.slots.get_mut(i),
            Self::Armor(i) => game.player.inventory.armor.get_mut(i),
            Self::Craft(i) => ui.craft_grid.get_mut(i),
            Self::Chest(pos, i) => game.world.containers.get_mut(&pos)?.slots.get_mut(i),
            Self::Cursor => Some(&mut ui.held_cursor),
        }
    }

    fn accepts(self, stack: &Option<ItemStack>) -> bool {
        let Self::Armor(index) = self else {
            return true;
        };
        stack.as_ref().is_none_or(|s| {
            item_def(s.id)
                .and_then(|d| d.armor_slot)
                .is_some_and(|slot| slot as usize == index)
        })
    }

    fn quick_move(self, game: &mut GameSession, ui: &mut UiState) {
        let inv = &mut game.player.inventory;
        match self {
            Self::Bag(i) => {
                let ActiveModal::Container {
                    primary, partner, ..
                } = ui.modal
                else {
                    return inv.quick_move(i);
                };
                let chests = &mut game.world.containers;
                let slot = &mut inv.slots[i];
                if let Some(other) = partner {
                    if let [Some(a), Some(b)] = chests.get_disjoint_mut([&primary, &other]) {
                        quick_move_to_containers(slot, &mut [a, b]);
                    }
                } else if let Some(chest) = chests.get_mut(&primary) {
                    quick_move_to_containers(slot, &mut [chest]);
                }
            }
            Self::Armor(i) => inv.unequip(i),
            Self::Craft(i) => quick_move_to_inventory(&mut ui.craft_grid[i], inv),
            Self::Chest(pos, i) => {
                if let Some(chest) = game.world.containers.get_mut(&pos) {
                    quick_move_to_inventory(&mut chest.slots[i], inv);
                }
            }
            Self::Cursor => {}
        }
    }

    // Also handles conventional clicks by treating the cursor as the source.
    fn move_to(self, target: Self, right: bool, game: &mut GameSession, ui: &mut UiState) {
        if self == target {
            return;
        }
        let Some(source) = self.get(game, ui) else {
            return;
        };
        let mut moving = source.take();
        if let Some(slot) = target.get(game, ui) {
            if target.accepts(&moving) && self.accepts(slot) {
                click_slot(slot, &mut moving, right);
            }
        }
        *self.get(game, ui).unwrap() = moving;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Toss,
    Split,
}

pub(crate) struct StackDialog {
    source: Slot,
    stack: ItemStack,
    action: Action,
    amount: u32,
}

impl StackDialog {
    fn open(source: Slot, action: Action, game: &mut GameSession, ui: &mut UiState) {
        let Some(stack) = source.get(game, ui).and_then(|s| s.clone()) else {
            return;
        };
        let amount = match action {
            Action::Split if stack.count < 2 || ui.held_cursor.is_some() => return,
            Action::Split => stack.count.div_ceil(2),
            Action::Toss => 1,
        };
        ui.stack_dialog = Some(Self {
            source,
            stack,
            action,
            amount,
        });
    }

    fn confirm(self, game: &mut GameSession, ui: &mut UiState) {
        if game.scene != SceneMode::Surface || game.player.mode == GameMode::Spectator {
            return;
        }
        if self.action == Action::Split
            && (ui.held_cursor.is_some() || self.amount >= self.stack.count)
        {
            return;
        }
        let Some(slot) = self.source.get(game, ui) else {
            return;
        };
        // Simulation and automatic pickups continue while the dialog is visible.
        if slot.as_ref() != Some(&self.stack) {
            ui.status_toast = Some(("物品已变化，请重新选择".into(), 2.0));
            return;
        }
        if let Some(stack) = ItemStack::take_from(slot, self.amount) {
            match self.action {
                Action::Split => ui.held_cursor = Some(stack),
                Action::Toss => game.drops.toss(&game.player, stack),
            }
        }
    }

    fn show(mut self, ctx: &egui::Context, game: &mut GameSession, ui: &mut UiState) {
        let split = self.action == Action::Split;
        let verb = if split { "拆分" } else { "丢弃" };
        let total = self.stack.count;
        let max = total - u32::from(split);
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(10)
            .stroke(egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgb(68, 86, 108),
            ));
        let modal = egui::Modal::new(egui::Id::new("stack_quantity"))
            .frame(frame)
            .show(ctx, |u| {
                u.set_width(288.);
                u.spacing_mut().item_spacing = egui::vec2(8., 7.);
                u.horizontal(|u| {
                    let (icon, _) =
                        u.allocate_exact_size(egui::Vec2::splat(40.), egui::Sense::hover());
                    draw_icon(u.painter(), self.stack.id, icon);
                    u.vertical(|u| {
                        u.label(
                            egui::RichText::new(format!("{verb}{}", display_name(self.stack.id)))
                                .size(17.)
                                .strong(),
                        );
                        u.small(format!("共 {total} 个"));
                    });
                });
                u.separator();
                if max > 1 {
                    u.spacing_mut().slider_width = 232.;
                    u.add(egui::Slider::new(&mut self.amount, 1..=max));
                    u.horizontal(|u| {
                        for (label, value) in [
                            ("1 个", 1),
                            ("一半", total.div_ceil(2)),
                            (if split { "留 1 个" } else { "全部" }, max),
                        ] {
                            if u.add_sized([90., 25.], egui::Button::new(label)).clicked() {
                                self.amount = value;
                            }
                        }
                    });
                }
                u.label(format!(
                    "{verb} {} 个，原处剩余 {} 个",
                    self.amount,
                    total - self.amount
                ));
                u.add_space(2.);
                u.horizontal(|u| {
                    let cancel = u
                        .add_sized([140., 32.], egui::Button::new("取消"))
                        .clicked();
                    let color = if split {
                        egui::Color32::from_rgb(30, 105, 137)
                    } else {
                        egui::Color32::from_rgb(158, 71, 50)
                    };
                    let confirm = u
                        .add_sized(
                            [140., 32.],
                            egui::Button::new(
                                egui::RichText::new(format!("确认{verb}"))
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(color),
                        )
                        .clicked();
                    (cancel, confirm)
                })
                .inner
            });
        let (cancel, confirm) = modal.inner;
        if cancel || modal.should_close() {
            return;
        }
        if confirm || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.confirm(game, ui);
        } else {
            ui.stack_dialog = Some(self);
        }
    }
}

pub(crate) struct CraftDrag {
    last: egui::Pos2,
    visited: [bool; 9],
}

impl CraftDrag {
    fn fill_to(
        &mut self,
        pos: egui::Pos2,
        cells: &[Option<egui::Rect>; 9],
        grid: &mut CraftGrid,
        held: &mut Option<ItemStack>,
    ) {
        let from = std::mem::replace(&mut self.last, pos);
        let delta = pos - from;
        let bounds = egui::Rect::from_two_pos(from, pos);
        // A fast stroke can cross multiple cells between two pointer events.
        // Follow the stroke order even when there are too few items for all cells.
        let mut hits = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            let Some(rect) = cell else { continue };
            if !self.visited[index]
                && rect.intersects(bounds)
                && (from == pos || rect.intersects_ray(from, delta.normalized()))
            {
                hits.push(((rect.center() - from).dot(delta), index));
            }
        }
        hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, index) in hits {
            // An empty-handed right click would take half the target stack.
            if held.is_none() {
                break;
            }
            self.visited[index] = true;
            click_slot(&mut grid[index], held, true);
        }
    }
}

// Collect responses before resolving a drag so slot order does not matter.
#[derive(Default)]
pub(super) struct Slots {
    drag: Option<Slot>,
    target: Option<Slot>,
    click: Option<(Slot, bool)>,
    craft_cells: [Option<egui::Rect>; 9],
}

impl Slots {
    pub(super) fn draw(
        &mut self,
        u: &mut egui::Ui,
        game: &mut GameSession,
        ui: &mut UiState,
        src: Slot,
        size: f32,
    ) -> egui::Response {
        let selected = matches!(ui.modal, ActiveModal::Inventory { .. })
            && src == Slot::Bag(game.player.selected_slot);
        let stack = src.get(game, ui).and_then(|s| s.as_ref());
        let resp = draw_item_badge(u, stack, selected, size);
        if stack.is_some()
            && (resp.dragged_by(PointerButton::Primary)
                || resp.drag_stopped_by(PointerButton::Primary))
        {
            self.drag = Some(src);
        }
        if resp.contains_pointer() {
            self.target = Some(src);
        }
        if resp.clicked() || resp.secondary_clicked() {
            self.click = Some((src, resp.secondary_clicked()));
        }
        resp
    }

    pub(super) fn draw_craft_grid(
        &mut self,
        u: &mut egui::Ui,
        game: &mut GameSession,
        ui: &mut UiState,
        grid_n: usize,
        size: f32,
    ) {
        u.vertical(|u| {
            for row in 0..grid_n {
                u.horizontal(|u| {
                    for col in 0..grid_n {
                        let index = row * 3 + col;
                        let resp = self.draw(u, game, ui, Slot::Craft(index), size);
                        self.craft_cells[index] = Some(resp.interact_rect);
                    }
                });
            }
        });
    }

    fn fill_craft_grid(&self, input: &egui::InputState, ui: &mut UiState) -> bool {
        let mut handled = false;
        for event in &input.events {
            let (pos, release) = match *event {
                egui::Event::PointerButton {
                    button: PointerButton::Secondary,
                    pos,
                    pressed,
                    ..
                } => {
                    if pressed {
                        ui.craft_drag = ui.held_cursor.is_some().then_some(CraftDrag {
                            last: pos,
                            visited: [false; 9],
                        });
                    }
                    (pos, !pressed)
                }
                egui::Event::PointerMoved(pos) => (pos, false),
                egui::Event::PointerGone | egui::Event::WindowFocused(false) => {
                    ui.craft_drag = None;
                    continue;
                }
                _ => continue,
            };
            if let Some(drag) = &mut ui.craft_drag {
                drag.fill_to(
                    pos,
                    &self.craft_cells,
                    &mut ui.craft_grid,
                    &mut ui.held_cursor,
                );
                handled |= drag.visited.contains(&true);
            }
            if release {
                ui.craft_drag = None;
            }
        }
        handled
    }

    pub(super) fn finish(
        self,
        ctx: &egui::Context,
        rect: egui::Rect,
        game: &mut GameSession,
        ui: &mut UiState,
    ) {
        if let Some(dialog) = ui.stack_dialog.take() {
            ui.craft_drag = None;
            dialog.show(ctx, game, ui);
            return;
        }
        if matches!(ui.modal, ActiveModal::Inventory { .. })
            && ctx.input(|input| self.fill_craft_grid(input, ui))
        {
            // The press already placed one item. Do not click again on release.
            return;
        }
        let held = ui.held_cursor.is_some();
        let src = if held { Some(Slot::Cursor) } else { self.drag };
        let q = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Q,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })
        });
        if q && !ui.editing_search
            && !ctx.wants_keyboard_input()
            && self.drag.is_none()
            && game.scene == SceneMode::Surface
            && game.player.mode != GameMode::Spectator
        {
            if let Some(slot) = src.or(self.target).and_then(|s| s.get(game, ui)) {
                if let Some(stack) = ItemStack::take_from(slot, 1) {
                    game.drops.toss(&game.player, stack);
                }
            }
            return;
        }

        if let Some(source) = src {
            let released = ctx.input(|i| i.pointer.primary_released());
            if released
                && ctx
                    .pointer_interact_pos()
                    .is_some_and(|pos| !rect.contains(pos))
            {
                StackDialog::open(source, Action::Toss, game, ui);
                return;
            }
            if source != Slot::Cursor {
                if released {
                    if let Some(target) = self.target {
                        source.move_to(target, false, game, ui);
                    }
                } else if let Some(stack) = source.get(game, ui).and_then(|s| s.as_ref()) {
                    draw_cursor(ctx, stack);
                }
                return;
            }
        }
        if let Some((slot, right)) = self.click {
            if !held && ctx.input(|i| i.modifiers.shift) {
                if right {
                    StackDialog::open(slot, Action::Split, game, ui);
                } else {
                    slot.quick_move(game, ui);
                }
            } else {
                Slot::Cursor.move_to(slot, right, game, ui);
            }
        }
    }
}

pub(super) fn draw_cursor(ctx: &egui::Context, h: &ItemStack) {
    let Some(pos) = ctx.pointer_hover_pos() else {
        return;
    };
    let p = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("cursor_item"),
    ));
    let r = egui::Rect::from_center_size(pos + egui::vec2(10.0, 10.0), egui::vec2(32.0, 32.0));
    draw_icon(&p, h.id, r);
    if h.count > 1 {
        p.text(
            r.right_bottom(),
            egui::Align2::RIGHT_BOTTOM,
            h.count.to_string(),
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_tests::Scratch;
    use egui::{
        pos2, Event, Modifiers,
        PointerButton::{Primary, Secondary},
    };
    use voxorb_core::{block_ids::block, crafting::Station};

    fn right(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn craft_frame(
        ctx: &egui::Context,
        game: &mut GameSession,
        ui: &mut UiState,
        events: Vec<Event>,
    ) -> [egui::Pos2; 9] {
        let ActiveModal::Inventory { station } = ui.modal else {
            unreachable!()
        };
        let mut centers = [egui::Pos2::ZERO; 9];
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let mut slots = Slots::default();
            egui::CentralPanel::default().show(ctx, |u| {
                slots.draw_craft_grid(u, game, ui, station.grid_size(), 38.);
            });
            centers = slots
                .craft_cells
                .map(|r| r.map_or(egui::Pos2::ZERO, |r| r.center()));
            slots.finish(ctx, egui::Rect::EVERYTHING, game, ui);
        });
        centers
    }

    #[test]
    fn right_drag_places_one_per_visible_input_until_release() {
        let file = Scratch::new("craft-drag");
        let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
        let stack = |n| Some(ItemStack::new(block::PLANKS.into(), n, None));
        let perimeter = &[0, 1, 2, 3, 5, 6, 7, 8][..];
        for (station, corners, expected) in [
            (Station::Pocket, [1, 4, 3], &[0, 1, 3, 4][..]),
            (Station::Workbench, [2, 8, 6], perimeter),
            (Station::Cutter, [2, 8, 6], perimeter),
            (Station::Mill, [0, 0, 0], &[0][..]),
        ] {
            let ctx = egui::Context::default();
            let mut ui = UiState {
                modal: ActiveModal::Inventory { station },
                held_cursor: stack(12),
                ..Default::default()
            };
            let mut frame = |ui: &mut UiState, events| craft_frame(&ctx, &mut game, ui, events);
            let cells = frame(&mut ui, vec![]);
            frame(&mut ui, vec![right(cells[0], true)]);
            assert_eq!(ui.craft_grid[0], stack(1));
            frame(&mut ui, vec![Event::PointerMoved(cells[0])]);
            frame(
                &mut ui,
                corners.map(|i| Event::PointerMoved(cells[i])).into(),
            );
            frame(&mut ui, vec![right(cells[0], false)]);
            assert_eq!(ui.held_cursor, stack(12 - expected.len() as u32));
            for (index, cell) in ui.craft_grid.iter().enumerate() {
                assert_eq!(
                    *cell,
                    if expected.contains(&index) {
                        stack(1)
                    } else {
                        None
                    }
                );
            }
            frame(&mut ui, vec![right(cells[0], true), right(cells[0], false)]);
            assert_eq!(ui.craft_grid[0], stack(2));
            assert!(ui.craft_drag.is_none());
        }
    }

    #[test]
    fn fast_right_drag_skips_blocked_slots_and_runs_out_in_pointer_order() {
        let file = Scratch::new("craft-drag-order");
        let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
        let ctx = egui::Context::default();
        let stack = |n| Some(ItemStack::new(block::STONE.into(), n, None));
        let mut ui = UiState {
            modal: ActiveModal::Inventory {
                station: Station::Workbench,
            },
            held_cursor: stack(4),
            ..Default::default()
        };
        let dirt = Some(ItemStack::new(block::DIRT.into(), 2, None));
        ui.craft_grid[0] = stack(64);
        ui.craft_grid[1] = dirt.clone();
        ui.craft_grid[2] = stack(63);
        ui.craft_grid[6] = stack(5);
        let mut frame = |ui: &mut UiState, events| craft_frame(&ctx, &mut game, ui, events);
        let cells = frame(&mut ui, vec![]);
        frame(
            &mut ui,
            vec![right(cells[0], true), Event::PointerMoved(cells[2])],
        );
        assert_eq!(ui.held_cursor, stack(3));
        assert_eq!(ui.craft_grid[..3], [stack(64), dirt, stack(64)]);
        frame(
            &mut ui,
            vec![Event::PointerMoved(cells[8]), right(cells[6], false)],
        );
        assert_eq!(ui.held_cursor, None);
        assert_eq!(ui.craft_grid[5..], [stack(1), stack(5), stack(1), stack(1)]);
        frame(&mut ui, vec![right(cells[6], true)]);
        frame(&mut ui, vec![right(cells[6], false)]);
        assert_eq!(ui.held_cursor, stack(3));
        assert_eq!(ui.craft_grid[6], stack(2));
    }

    #[test]
    fn drag_split_cancel_and_confirm_conserve_the_stack() {
        let file = Scratch::new("stack-dialog");
        let (mut game, _) = GameSession::bootstrap(&file.options()).unwrap();
        let mut ui = UiState {
            modal: ActiveModal::Inventory {
                station: voxorb_core::crafting::Station::Pocket,
            },
            ..Default::default()
        };
        let stack = |n| Some(ItemStack::new(block::ACACIA_LOG as u16, n, None));
        game.player.inventory.slots[0] = stack(17);
        let ctx = egui::Context::default();
        let inside = pos2(25., 25.);
        let outside = pos2(170., 30.);
        let frame = |game: &mut GameSession, ui: &mut UiState, pos, button, shift| {
            let modifiers = Modifiers {
                shift,
                ..Default::default()
            };
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some((button, pressed)) = button {
                events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                });
            }
            let input = egui::RawInput {
                events,
                modifiers,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let mut slots = Slots::default();
                let mut rect = egui::Rect::NOTHING;
                egui::CentralPanel::default().show(ctx, |u| {
                    rect = slots.draw(u, game, ui, Slot::Bag(0), 40.).rect;
                });
                slots.finish(ctx, rect, game, ui);
            });
        };
        frame(&mut game, &mut ui, inside, None, false);
        frame(&mut game, &mut ui, inside, Some((Primary, true)), false);
        frame(&mut game, &mut ui, outside, None, false);
        frame(&mut game, &mut ui, outside, Some((Primary, false)), false);
        let mut dialog = ui.stack_dialog.take().unwrap();
        assert!(dialog.action == Action::Toss);
        assert_eq!(game.player.inventory.slots[0], stack(17));
        assert!(game.drops.drops.is_empty());
        dialog.amount = 6;
        dialog.confirm(&mut game, &mut ui);
        assert_eq!(game.player.inventory.slots[0], stack(11));
        assert_eq!(game.drops.drops[0].count, 6);

        frame(&mut game, &mut ui, inside, Some((Secondary, true)), true);
        frame(&mut game, &mut ui, inside, Some((Secondary, false)), true);
        let mut dialog = ui.stack_dialog.take().unwrap();
        assert!(dialog.action == Action::Split);
        dialog.amount = 4;
        dialog.confirm(&mut game, &mut ui);
        assert_eq!(game.player.inventory.slots[0], stack(7));
        assert_eq!(ui.held_cursor, stack(4));
        Slot::Cursor.move_to(Slot::Craft(0), true, &mut game, &mut ui);
        assert_eq!(ui.craft_grid[0], stack(1));
        assert_eq!(ui.held_cursor, stack(3));
        StackDialog::open(Slot::Cursor, Action::Toss, &mut game, &mut ui);
        frame(&mut game, &mut ui, outside, None, false);
        let escape = Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let _ = ctx.run(
            egui::RawInput {
                events: vec![escape],
                ..Default::default()
            },
            |ctx| {
                Slots::default().finish(ctx, egui::Rect::EVERYTHING, &mut game, &mut ui);
            },
        );
        assert!(ui.stack_dialog.is_none());
        assert_eq!(ui.held_cursor, stack(3));
        assert_eq!(game.drops.drops.len(), 1);
        Slot::Cursor.move_to(Slot::Bag(0), false, &mut game, &mut ui);
        Slot::Cursor.move_to(Slot::Bag(0), true, &mut game, &mut ui);
        assert_eq!(ui.held_cursor, stack(5));
        assert_eq!(game.player.inventory.slots[0], stack(5));
    }
}
