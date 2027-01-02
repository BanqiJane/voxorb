//! Complete egui HUD & modals: Hotbar, Hearts/Oxygen, Minimap, F3 Debug, Inventory + 2x2/3x3 Crafting +
//! Recipe Book + Item Library, Containers (27/54 slots), Sign Editor, 3D Star Map, and Esc Pause/Settings.

mod captions;
mod equipment;
pub(crate) mod forecast;
mod pause;
mod scanner;
mod stacks;
mod tablet;
mod target;
pub(crate) mod wardrobe;
pub(crate) use wardrobe::{DressingRoom, TryPose};
mod world_map;
use equipment::draw_item_badge;
pub(crate) use stacks::{CraftDrag, StackDialog};
use stacks::{Slot, Slots};

pub(crate) use pause::draw_pause_menu;

use crate::atlas::draw_icon;
use crate::input_sim::return_craft_and_cursor;
use crate::star_map_ui::{draw_space_hud, draw_star_map_modal};
use crate::state::{ActiveModal, GameSession, GameSettings, SceneMode, UiState};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{egui, EguiContexts};
use voxorb_core::blocks::{display_color, display_name, ItemStack};
use voxorb_core::catalog;
use voxorb_core::crafting::{
    all_recipes, match_at, near_furnace, take_at, RecipeKind, Station, RECIPE_CATEGORIES,
};
use voxorb_core::mobs::mob_spec;
use voxorb_core::player::{GameMode, Stance};
use voxorb_core::terrain_common::CHUNK;
use voxorb_core::voyage::{MINIMAP_SIZE_MAX, MINIMAP_SIZE_MIN};

pub struct GameUiPlugin;

#[derive(Default)]
struct FrameStats {
    elapsed: f32,
    frames: u32,
    ms: f32,
}

impl FrameStats {
    fn record(&mut self, dt: f32) {
        self.elapsed += dt;
        self.frames += 1;
        if self.elapsed >= 0.5 {
            self.ms = 1000.0 * self.elapsed / self.frames as f32;
            self.elapsed = 0.0;
            self.frames = 0;
        }
    }
}

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::entity_render::PreviewPlugin)
            .add_systems(Startup, configure_cjk_fonts)
            .add_systems(
                Update,
                render_game_ui
                    .after(crate::input_sim::step_simulation_and_interactions)
                    .before(crate::SceneSync),
            );
    }
}

/// Loads Windows CJK system font (Microsoft YaHei / SimHei) so Chinese UI renders crisply.
fn configure_cjk_fonts(mut contexts: EguiContexts) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttf",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "cjk".to_owned());
            break;
        }
    }
    let ctx = contexts.ctx_mut();
    ctx.set_fonts(fonts);
    ctx.style_mut(|style| {
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        style.visuals.widgets.noninteractive.fg_stroke.color =
            egui::Color32::from_rgb(210, 219, 227);
        style.visuals.widgets.inactive.fg_stroke.color = egui::Color32::from_rgb(225, 233, 242);
        style.visuals.window_fill = egui::Color32::from_rgb(22, 29, 39);
        style.visuals.panel_fill = style.visuals.window_fill;
    });
    crate::atlas::load_icons(ctx);
}

fn render_game_ui(
    (mut contexts, mut images): (EguiContexts, ResMut<Assets<Image>>),
    mut session: ResMut<GameSession>,
    mut settings: ResMut<GameSettings>,
    (mut ui, mut chart): (ResMut<UiState>, ResMut<crate::weather::maps::MapView>),
    mut win_q: Query<&mut Window, With<PrimaryWindow>>,
    (time, sounds): (Res<Time<Real>>, Res<crate::audio::Captions>),
    mut local: Local<(
        FrameStats,
        scanner::Scanner,
        forecast::Tablet,
        world_map::WorldMap,
    )>,
) {
    let (stats, scanner, forecast, world_map) = &mut *local;
    stats.record(time.delta_secs());
    let Some(ctx) = contexts.try_ctx_mut() else {
        return;
    };
    ui.editing_search = false;

    // HUD when playing
    let mut toast_top = 48.0;
    if ui.modal == ActiveModal::None {
        if let Some(card) = draw_hud(ctx, &mut session, &settings, stats.ms) {
            toast_top = card.bottom() + 6.0;
        }
        if settings.show_sound_captions {
            captions::draw(ctx, &session, &sounds);
        }
        if win_q
            .get_single()
            .is_ok_and(|win| win.cursor_options.grab_mode == bevy::window::CursorGrabMode::None)
        {
            egui::Area::new(egui::Id::new("grab_hint"))
                .anchor(egui::Align2::CENTER_BOTTOM,[0.0,-155.0])
                .interactable(false)
                .show(ctx,|u|{
                    egui::Frame::NONE.fill(egui::Color32::from_black_alpha(175))
                        .inner_margin(8).corner_radius(6)
                        .show(u,|u|{
                            let hint=if session.scene==SceneMode::Space || session.player.mode==GameMode::Spectator {
                                "单击控制视角   ·   WASD 移动   ·   G 星际导航   ·   Esc 暂停"
                            } else {
                                "单击控制视角   ·   WASD 移动   ·   E 背包   ·   C 装扮   ·   G 星际导航   ·   Esc 暂停"
                            };
                            u.colored_label(egui::Color32::WHITE,hint);
                        });
                });
        }
    }

    // Active modal
    let modal = ui.modal.clone();
    if modal != ActiveModal::WeatherForecast {
        forecast.close();
        if chart.layer != crate::weather::maps::Layer::Forecast {
            *chart = default();
        }
    }
    if modal != ActiveModal::TerrainScanner {
        if let Some(image) = scanner.close() {
            ui.scanner_display = Some((session.world.terrain.seed, images.add(image)));
        }
    }
    if modal != ActiveModal::Pause {
        ui.confirm_reset_surface = false;
        ui.confirm_hostile_spawn = false;
    }
    if modal != ActiveModal::SurfaceMap {
        world_map.close();
    }
    match modal {
        ActiveModal::None => {}
        ActiveModal::Wardrobe => wardrobe::show(ctx, &mut session, &mut ui),
        ActiveModal::BoatPassenger => draw_boat_passenger(ctx, &mut session, &mut ui),
        ActiveModal::Pause => {
            let mut primary_win = win_q.get_single_mut().ok();
            draw_pause_menu(
                ctx,
                &mut session,
                &mut settings,
                &mut ui,
                primary_win.as_deref_mut(),
            );
        }
        ActiveModal::Inventory { station } => {
            draw_inventory_modal(ctx, &mut session, &mut ui, station)
        }
        ActiveModal::Container {
            primary,
            partner,
            title,
        } => draw_container_modal(ctx, &mut session, &mut ui, primary, partner, &title),
        ActiveModal::Sign { pos } => draw_sign_modal(ctx, &mut session, &mut ui, pos),
        ActiveModal::StarMap => draw_star_map_modal(ctx, &mut session, &mut ui),
        ActiveModal::SurfaceMap => {
            if world_map.show(ctx, &mut session, &mut ui, settings.show_map_markers) {
                ui.modal = ActiveModal::None;
            }
        }
        ActiveModal::WeatherForecast => {
            if forecast.show(ctx, &session, &mut chart) {
                ui.modal = ActiveModal::None;
            }
        }
        ActiveModal::TerrainScanner => {
            if scanner.show(ctx, &session) {
                ui.modal = ActiveModal::None;
            }
            ui.editing_search = ctx.wants_keyboard_input();
        }
    }

    if ui.stack_dialog.is_none() {
        if let Some(h) = &ui.held_cursor {
            stacks::draw_cursor(ctx, h);
        }
    }
    if let Some((msg, _)) = &ui.status_toast {
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::CENTER_TOP, [0.0, toast_top])
            .show(ctx, |u| {
                egui::Frame::popup(u.style())
                    .fill(egui::Color32::from_rgba_unmultiplied(15, 20, 30, 210))
                    .show(u, |u| {
                        u.colored_label(egui::Color32::from_rgb(245, 232, 170), msg);
                    });
            });
    }
}

fn draw_boat_passenger(ctx: &egui::Context, game: &mut GameSession, ui: &mut UiState) {
    use voxorb_core::boats::{Passenger, BOARDING_RANGE};
    let Some(boat) = game.player.mounted_boat.and_then(|i| game.boats.get_mut(i)) else {
        ui.modal = ActiveModal::None;
        return;
    };
    let mut open = true;
    let anchor = if ctx.screen_rect().width() >= 1000. {
        (egui::Align2::LEFT_CENTER, [24., 0.])
    } else {
        (egui::Align2::CENTER_CENTER, [0., 0.])
    };
    egui::Window::new("橡木船 · 后座")
        .anchor(anchor.0, anchor.1)
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |u| {
            u.set_width(280.);
            u.spacing_mut().item_spacing.y = 8.;
            let button = |u: &mut egui::Ui, text: &str| {
                u.add_sized([u.available_width(), 32.], egui::Button::new(text))
                    .clicked()
            };
            if let Some(p) = boat.passenger {
                u.label(format!("同行乘客　{}", p.name()));
                u.separator();
                let label = if p == Passenger::Companion {
                    "与阿澜道别"
                } else {
                    "让动物下船"
                };
                if button(u, label) {
                    if boat.disembark(&game.world, &mut game.mobs) {
                        ui.status_toast = Some((format!("{}已离船", p.name()), 2.));
                        ui.modal = ActiveModal::None;
                    } else {
                        ui.status_toast = Some(("船边没有落脚处，请换个位置".into(), 2.));
                    }
                }
            } else {
                u.label("后座可以搭载一名船伴或一只动物。");
                if button(u, "邀请船伴阿澜") && boat.invite() {
                    ui.status_toast = Some(("阿澜已上船".into(), 2.));
                    ui.modal = ActiveModal::None;
                }
                u.separator();
                u.label(format!("附近的动物 · {BOARDING_RANGE} 格内"));
                let mut animals: Vec<_> = game
                    .mobs
                    .mobs
                    .iter()
                    .filter_map(|m| {
                        boat.boarding_distance(&game.world, m)
                            .map(|d| (d, m.id, m.spec().name))
                    })
                    .collect();
                animals.sort_by(|a, b| a.0.total_cmp(&b.0));
                if animals.is_empty() {
                    u.weak("靠近岸边的动物后，可以在这里让它上船。");
                }
                egui::ScrollArea::vertical().max_height(200.).show(u, |u| {
                    for (d, id, name) in animals {
                        if button(u, &format!("带{name}上船　·　{d:.1} 格"))
                            && boat.board_animal(&game.world, &mut game.mobs, id)
                        {
                            ui.status_toast = Some((format!("{name}已上船"), 2.));
                            ui.modal = ActiveModal::None;
                        }
                    }
                });
            }
            u.add_space(6.);
            u.weak("按 P 或 Esc 返回");
        });
    if !open {
        ui.modal = ActiveModal::None;
    }
}

fn growth_caption(session: &GameSession) -> Option<String> {
    use voxorb_core::block_ids::{
        block, is_flower_block, is_grass_like_block, is_leaves_block, item,
    };
    use voxorb_core::growth::{TreeStage, ROOTED_DIRT_PERCENT};

    let hit = session
        .ray_hit
        .filter(|_| session.scene == SceneMode::Surface)?;
    let holding_bone_meal = session.player.inventory.slots[session.player.selected_slot]
        .as_ref()
        .is_some_and(|stack| stack.id == item::BONE_MEAL);
    if holding_bone_meal {
        let hint = match hit.block_id {
            block::ROOTED_DIRT => {
                return Some(format!(
                    "缠根泥土  ·  长出树苗的概率 {ROOTED_DIRT_PERCENT}%"
                ))
            }
            id if is_grass_like_block(id) => Some("在 4×4 范围内催生杂草和花朵"),
            id if is_flower_block(id) => Some("在 4×4 范围内催生同种花朵"),
            id if is_leaves_block(id) => Some("对连接树木的树叶使用骨粉可长出新叶"),
            id @ (block::TALL_GRASS | block::WATER_GRASS) => {
                let stacked = [-1, 1]
                    .into_iter()
                    .any(|dy| session.world.get_block_raw(hit.bx, hit.by + dy, hit.bz) == id);
                Some(if stacked {
                    "已长至两格高"
                } else {
                    "可催长至两格高"
                })
            }
            block::KELP => Some("在顶端的水源中长出一节海带"),
            block::WATER_HYACINTH => Some("在邻近水面催生水浮莲"),
            block::LOTUS_ROOT | block::LOTUS_LEAF | block::LOTUS_FLOWER => {
                Some("催生莲叶、开花或繁殖新莲藕")
            }
            _ => None,
        };
        if let Some(hint) = hint {
            return Some(hint.into());
        }
    }
    let pos = (hit.bx, hit.by, hit.bz);
    let phase = session.world.tree_stage(pos)?;
    let stage = match phase {
        TreeStage::Sapling => "树苗",
        TreeStage::Young => "幼树",
        TreeStage::Branching => "分枝期",
        TreeStage::Tall => "巨树生长期",
        TreeStage::Mature => "成树",
        TreeStage::Giant => "巨树",
    };
    let caption = match session.world.tree_growth(pos) {
        None => format!("{stage}  ·  已长成"),
        Some(tree) if !tree.stage.grows_naturally() => {
            if holding_bone_meal {
                format!(
                    "{stage}  ·  骨粉催长为巨树的成功率 {}%",
                    tree.stage.bone_meal_percent()
                )
            } else {
                format!("{stage}  ·  仅可用骨粉催长为巨树")
            }
        }
        Some(tree) if tree.is_wild() => {
            if holding_bone_meal {
                format!(
                    "野生{stage}  ·  骨粉成功率 {}%",
                    tree.stage.bone_meal_percent()
                )
            } else {
                format!("野生{stage}  ·  随机生长")
            }
        }
        Some(tree) if tree.seconds_left == 0 => {
            format!("{stage}  ·  等待生长，需合适的土壤和空间")
        }
        Some(tree) => {
            let remaining = format!("下次生长 {} 秒", tree.seconds_left);
            if holding_bone_meal {
                format!(
                    "{stage}  ·  {remaining}  ·  骨粉成功率 {}%",
                    tree.stage.bone_meal_percent()
                )
            } else {
                format!("{stage}  ·  {remaining}")
            }
        }
    };
    Some(caption)
}

fn draw_hud(
    ctx: &egui::Context,
    session: &mut GameSession,
    settings: &GameSettings,
    frame_ms: f32,
) -> Option<egui::Rect> {
    let fps = if settings.show_f3 && frame_ms > 0.0 {
        egui::Area::new(egui::Id::new("fps"))
            .anchor(egui::Align2::CENTER_TOP, [0.0, 12.0])
            .show(ctx, |u| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_black_alpha(170))
                    .inner_margin(6)
                    .corner_radius(4)
                    .show(u, |u| {
                        u.monospace(format!(
                            "{:.1} FPS  |  {:.1} ms",
                            1000.0 / frame_ms,
                            frame_ms
                        ));
                    });
            })
            .response
            .rect
    } else {
        egui::Rect::NOTHING
    };
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("hud_p"),
    ));

    // Crosshair (hidden in spectator on surface)
    if session.scene == SceneMode::Space || session.player.mode != GameMode::Spectator {
        let c = screen.center();
        let stroke = egui::Stroke::new(
            1.8_f32,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 220),
        );
        painter.line_segment(
            [c + egui::vec2(-8.0, 0.0), c + egui::vec2(8.0, 0.0)],
            stroke,
        );
        painter.line_segment(
            [c + egui::vec2(0.0, -8.0), c + egui::vec2(0.0, 8.0)],
            stroke,
        );
    }

    if let Some(caption) = growth_caption(session) {
        let text = painter.layout_no_wrap(
            caption,
            egui::FontId::proportional(14.),
            egui::Color32::WHITE,
        );
        let rect = egui::Rect::from_center_size(screen.center() + egui::vec2(0., 38.), text.size());
        painter.rect_filled(
            rect.expand2(egui::vec2(9., 4.)),
            5.,
            egui::Color32::from_black_alpha(160),
        );
        painter.galley(rect.min, text, egui::Color32::WHITE);
    }

    if session.scene == SceneMode::Space || session.player.eye_y() >= 240. {
        draw_space_hud(ctx, session, settings);
        if settings.show_f3 {
            egui::Area::new(egui::Id::new("f3_panel"))
                .anchor(egui::Align2::LEFT_TOP, [14.0, 86.0])
                .show(ctx, |u| {
                    egui::Frame::NONE
                        .fill(egui::Color32::from_rgba_unmultiplied(0, 0, 0, 170))
                        .inner_margin(8.0)
                        .corner_radius(4.0)
                        .show(u, |u| {
                            u.monospace(format!(
                                "Space XYZ: {:.0}, {:.0}, {:.0} | Clock: {:.1}s",
                                session.space.pos.x,
                                session.space.pos.y,
                                session.space.pos.z,
                                session.simulation_seconds
                            ));
                        });
                });
        }
        return None;
    }

    let mut target_id = None;
    if session.player.mode != GameMode::Spectator {
        let p = &session.player;
        let look = voxorb_core::perspective::look_vector(p.yaw as f64, p.pitch as f64);
        let dir = [look.x as f32, look.y as f32, look.z as f32];
        let mob_hit = session.mobs.raycast_distance(p.eye_pos(), dir, 7.);
        target_id = target::item_id(session, dir, mob_hit.map(|(_, distance)| distance));
        if let Some((i, distance)) = mob_hit {
            let mob = &session.mobs.mobs[i];
            let kind = mob.kind;
            let held = p.inventory.slots[p.selected_slot].as_ref().map(|s| s.id);
            let can_feed = distance < voxorb_core::player::REACH
                && kind.food().is_some_and(|food| held == Some(food.into()));
            let breeding = mob.breeding;
            if (can_feed
                || breeding.ready > 0.
                || breeding.cooldown > 0.
                || mob.is_juvenile()
                || kind.is_aquatic()
                || kind == voxorb_core::mobs::MobKind::Sheep)
                && voxorb_core::player::raycast_solid(&session.world, p.eye_pos(), dir, distance)
                    .is_none()
            {
                let name = if breeding.needs_space() {
                    let need = if kind.is_aquatic() {
                        "水域"
                    } else {
                        "空地"
                    };
                    format!("{} · 等待可供幼体出生的{need}", mob.spec().name)
                } else if breeding.paired() {
                    format!("{} · 繁殖中", mob.spec().name)
                } else if breeding.ready > 0. {
                    format!(
                        "{} · 饱腹 {:.0} 秒 · 等待同伴 {:.0} 秒",
                        mob.spec().name,
                        breeding.cooldown.ceil(),
                        breeding.ready.ceil()
                    )
                } else if breeding.cooldown > 0.
                    && !(kind == voxorb_core::mobs::MobKind::Sheep
                        && held == Some(voxorb_core::block_ids::item::SHEARS))
                {
                    format!(
                        "{} · 饱腹 · {:.0} 秒后可再喂食",
                        mob.spec().name,
                        breeding.cooldown.ceil()
                    )
                } else if can_feed {
                    if mob.is_juvenile() {
                        format!("{} · 幼体 · 右键喂食，有机会长大", mob.spec().name)
                    } else {
                        format!("{} · 右键喂食，寻找繁殖同伴", mob.spec().name)
                    }
                } else if mob.is_juvenile() {
                    format!("{} · 幼体", mob.spec().name)
                } else if let Some(ready) = mob.wool_ready_at {
                    let day = voxorb_core::orbits::solar_day_period(
                        &session.current_system,
                        &session.current_body,
                    );
                    let remaining = (ready - session.simulation_seconds) / day;
                    format!("羊 · 距羊毛长回还有 {:.2} 天", remaining.max(0.01))
                } else if kind == voxorb_core::mobs::MobKind::Sheep {
                    "羊 · 手持剪刀右键剪毛".to_string()
                } else {
                    mob_spec(kind).name.to_string()
                };
                let label = painter.layout_no_wrap(
                    name,
                    egui::FontId::proportional(14.),
                    egui::Color32::WHITE,
                );
                let rect = egui::Rect::from_center_size(
                    screen.center() - egui::vec2(0., 32.),
                    label.size(),
                );
                painter.rect_filled(
                    rect.expand2(egui::vec2(9., 4.)),
                    6.,
                    egui::Color32::from_black_alpha(165),
                );
                painter.galley(rect.min, label, egui::Color32::WHITE);
            }
        }
    }

    // Hurt flash vignette
    if session.player.hurt_flash > 0.02 {
        painter.rect_filled(
            screen,
            0.0,
            egui::Color32::from_rgba_unmultiplied(
                220,
                25,
                25,
                (session.player.hurt_flash * 95.0) as u8,
            ),
        );
    }

    // Top-left status bar (planet + eclipse + biome)
    let status = egui::Area::new(egui::Id::new("top_hud"))
        .anchor(egui::Align2::LEFT_TOP, [12.0, 10.0])
        .show(ctx, |u| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgba_unmultiplied(10, 14, 22, 165))
                .inner_margin(8.0)
                .corner_radius(6.0)
                .show(u, |u| {
                    {
                        let col = session.world.terrain.column_at(
                            session.player.x.floor() as i32,
                            session.player.z.floor() as i32,
                        );
                        let (hour, min) = session.local_time();
                        u.colored_label(
                            egui::Color32::from_rgb(180, 235, 195),
                            format!(
                                "{} · {} [{}] | {} | 地方时 {:02}:{:02}",
                                session.current_system.name,
                                session.current_body.name,
                                session.current_body.config.planet_type.label(),
                                col.biome_name,
                                hour,
                                min
                            ),
                        );
                        if session.current_body.config.atmosphere.has_clouds {
                            let weather = session.weather;
                            let mut text = weather.label().to_owned();
                            if weather.regime.cyclone.active() {
                                if let Some(stage) = weather.regime.cyclone.stage {
                                    text.push_str(" · ");
                                    text.push_str(stage.name());
                                }
                                if weather.snow && weather.precipitation > 0.04 {
                                    text.push_str(" · 降雪");
                                } else if weather.precipitation >= 0.8 {
                                    text.push_str(" · 暴雨");
                                }
                                text.push_str(&format!(
                                    " · 风速 {:.1} 格/秒",
                                    weather.wind.length()
                                ));
                            } else if weather.regime.enabled && weather.regime.moisture >= 0.025 {
                                text.push_str(" · ");
                                text.push_str(weather.regime.dominant().name());
                            }
                            if session.weather_mode != crate::weather::WeatherMode::Auto {
                                text.push_str(" · 手动");
                            }
                            u.colored_label(egui::Color32::from_rgb(170, 215, 247), text);
                        }
                        if let Some(ec) = session.eclipse_label {
                            u.colored_label(
                                egui::Color32::from_rgb(255, 188, 92),
                                format!(
                                    "☀ 天象：{} ({:.1}%)",
                                    ec,
                                    session.eclipse_coverage * 100.0
                                ),
                            );
                        }
                        let eye_y = session.player.eye_y() as f32;
                        let (bottom, top) = col.water_bounds();
                        if col.water_body().is_some()
                            && (bottom as f32..=top as f32 + 8.).contains(&eye_y)
                        {
                            let mut depth = format!("水深 {} 格", col.under_water_depth);
                            if session.player.eye_in_water {
                                depth.push_str(&format!("　下潜 {:.1} 格", col.dive_depth(eye_y)));
                            }
                            u.colored_label(egui::Color32::from_rgb(127, 220, 255), depth);
                        }
                        use voxorb_core::player::SwimMode;
                        let player = &session.player;
                        let stance = match (player.swim_mode(), player.stance) {
                            (Some(SwimMode::Surface), _) if player.sprinting => {
                                Some("加速游泳　Shift 下潜")
                            }
                            (Some(SwimMode::Dive), _) if player.sprinting => {
                                Some("加速潜泳　空格上浮")
                            }
                            (Some(SwimMode::Surface), _) => {
                                Some("水面游泳　双击 W 加速　Shift 下潜")
                            }
                            (Some(SwimMode::Dive), _) => Some("潜水　双击 W 加速　空格上浮"),
                            (_, Stance::Standing) => None,
                            (_, Stance::Crouching) => Some("蹲下"),
                            (_, Stance::Prone) if player.wants_prone() => Some("卧倒　Ctrl 起身"),
                            (_, Stance::Prone) => Some("卧倒　离开低处后起身"),
                        };
                        if let Some(text) = stance {
                            u.colored_label(egui::Color32::from_rgb(250, 217, 152), text);
                        }
                        if let Some(boat) = session
                            .player
                            .mounted_boat
                            .and_then(|i| session.boats.get(i))
                        {
                            let seat = boat.passenger.map_or("空座", |p| p.name());
                            u.colored_label(
                                egui::Color32::from_rgb(250, 217, 152),
                                format!("橡木船 · 后座 {seat}　P 管理乘客　Shift 下船"),
                            );
                        }
                        if session.player.in_shuttle() {
                            u.colored_label(
                                egui::Color32::from_rgb(120, 220, 255),
                                format!(
                                    "起降舱高度 Y={:.0} / 340（长按空格升空，F 自动降落）",
                                    session.player.y
                                ),
                            );
                        }
                    }
                    if let Some(wp) = &session.waypoint {
                        u.colored_label(
                            egui::Color32::from_rgb(110, 255, 175),
                            format!("航点: {} / {}", wp.system_id, wp.planet_id),
                        );
                    }
                });
        })
        .response
        .rect;

    // F3 Debug Panel
    let debug = if settings.show_f3 {
        egui::Area::new(egui::Id::new("f3_panel"))
            .anchor(egui::Align2::LEFT_TOP, [12.0, 96.0])
            .show(ctx, |u| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(0, 0, 0, 170))
                    .inner_margin(8.0)
                    .corner_radius(4.0)
                    .show(u, |u| {
                        u.monospace(format!(
                            "XYZ: {:.1}, {:.1}, {:.1} | Mode: {} | Persp: {}",
                            session.player.x,
                            session.player.y,
                            session.player.z,
                            session.player.mode.label(),
                            session.perspective.label()
                        ));
                        u.monospace(format!(
                            "Chunks: {} | Mobs: {} | Drops: {} | Boats: {}",
                            session.world.chunks.len(),
                            session.mobs.mobs.len(),
                            session.drops.drops.len(),
                            session.boats.len()
                        ));
                        u.monospace(format!(
                            "Seed: {} | Size: {} | SunY: {:.2} | Clock: {:.1}s",
                            session.galaxy.seed,
                            session.current_body.size_blocks,
                            session.sun_dir.y,
                            session.simulation_seconds
                        ));
                    });
            })
            .response
            .rect
    } else {
        egui::Rect::NOTHING
    };

    // Minimap (top-right, surface mode)
    let minimap = if settings.show_minimap && session.scene == SceneMode::Surface {
        draw_minimap(
            ctx,
            session,
            settings.minimap_zoom,
            settings.minimap_size as f32,
            settings.show_minimap_coords,
            settings.show_map_markers,
        )
    } else {
        egui::Rect::NOTHING
    };

    if session.scene == SceneMode::Surface && session.player.mode != GameMode::Spectator {
        equipment::draw_hotbar(&painter, &session.player, screen);
    }
    target_id.map(|id| target::draw(&painter, id, screen, [fps, status, minimap, debug]))
}

fn draw_minimap(
    ctx: &egui::Context,
    session: &GameSession,
    zoom: u8,
    minimap_size: f32,
    show_coords: bool,
    show_markers: bool,
) -> egui::Rect {
    let map_px = minimap_size.clamp(MINIMAP_SIZE_MIN as f32, MINIMAP_SIZE_MAX as f32);
    let scale = map_px / 132.0;
    let step = match zoom {
        1 => 4,
        3 => 1,
        _ => 2,
    };
    let [px, py, pz] =
        [session.player.x, session.player.y, session.player.z].map(|v| v.floor() as i32);
    let coords = show_coords.then(|| format!("X {px}  Y {py}  Z {pz}"));
    let content_w = coords
        .as_ref()
        .map(|text| (text.chars().count() as f32 * 6.6 + 6.0).max(map_px))
        .unwrap_or(map_px);
    egui::Area::new(egui::Id::new("minimap"))
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0])
        .show(ctx, |u| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgba_unmultiplied(12, 16, 24, 210))
                .stroke(egui::Stroke::new(
                    1.5_f32,
                    egui::Color32::from_rgb(90, 110, 140),
                ))
                .inner_margin(4.0)
                .corner_radius(4.0)
                .show(u, |u| {
                    let (outer, _) =
                        u.allocate_exact_size(egui::vec2(content_w, map_px), egui::Sense::hover());
                    let rect =
                        egui::Rect::from_center_size(outer.center(), egui::vec2(map_px, map_px));
                    let p = u.painter().with_clip_rect(rect);
                    let cells = ((map_px / 4.0).round() as i32).max(17) | 1;
                    let half = cells / 2;
                    let cell_px = map_px / cells as f32;
                    let px0 = session.player.x.floor() as i32;
                    let pz0 = session.player.z.floor() as i32;

                    for gz in 0..cells {
                        for gx in 0..cells {
                            let wx = px0 + (gx - half) * step;
                            let wz = pz0 + (gz - half) * step;
                            let (wx, wz) = session.world.canonical_xz(wx, wz);
                            let cx = wx.div_euclid(CHUNK);
                            let cz = wz.div_euclid(CHUNK);
                            let lx = wx.rem_euclid(CHUNK) as usize;
                            let lz = wz.rem_euclid(CHUNK) as usize;
                            let col_rgb = if let Some(cols) =
                                session.world.map_columns.get(&(cx, cz))
                            {
                                let packed = cols[lz * 16 + lx];
                                let bid = (packed & 0xff) as u8;
                                let h = (packed >> 8) as f32;
                                let c = display_color(bid as u16);
                                let shade = (0.65 + ((h - 90.0) / 140.0) * 0.45).clamp(0.45, 1.2);
                                egui::Color32::from_rgb(
                                    (c[0] as f32 * shade).min(255.0) as u8,
                                    (c[1] as f32 * shade).min(255.0) as u8,
                                    (c[2] as f32 * shade).min(255.0) as u8,
                                )
                            } else {
                                egui::Color32::from_rgb(20, 26, 36)
                            };
                            let r = egui::Rect::from_min_size(
                                rect.min + egui::vec2(gx as f32 * cell_px, gz as f32 * cell_px),
                                egui::vec2(cell_px + 0.5, cell_px + 0.5),
                            );
                            p.rect_filled(r, 0.0, col_rgb);
                        }
                    }

                    // Mob & drop markers
                    let center = rect.center();
                    let world_scale = cell_px / step as f32;
                    if show_markers {
                        for m in &session.mobs.mobs {
                            let dx = (m.x - session.player.x) * world_scale;
                            let dz = (m.z - session.player.z) * world_scale;
                            if dx.abs() < map_px * 0.48 && dz.abs() < map_px * 0.48 {
                                let sp = mob_spec(m.kind);
                                let mc = if sp.hostile {
                                    egui::Color32::RED
                                } else {
                                    egui::Color32::from_rgb(sp.color[0], sp.color[1], sp.color[2])
                                };
                                p.circle_filled(
                                    center + egui::vec2(dx, dz),
                                    if sp.hostile { 3.0 } else { 2.0 } * scale,
                                    mc,
                                );
                            }
                        }
                        for d in &session.drops.drops {
                            let dx = (d.x - session.player.x) * world_scale;
                            let dz = (d.z - session.player.z) * world_scale;
                            if dx.abs() < map_px * 0.48 && dz.abs() < map_px * 0.48 {
                                p.circle_filled(
                                    center + egui::vec2(dx, dz),
                                    1.6 * scale,
                                    egui::Color32::from_rgb(95, 225, 255),
                                );
                            }
                        }
                    }

                    // Player direction arrow & North indicator
                    let fx = -session.player.yaw.sin() * 7.0 * scale;
                    let fz = -session.player.yaw.cos() * 7.0 * scale;
                    p.circle_filled(center, 3.0 * scale, egui::Color32::WHITE);
                    p.line_segment(
                        [center, center + egui::vec2(fx, fz)],
                        egui::Stroke::new(2.0_f32, egui::Color32::YELLOW),
                    );
                    p.text(
                        rect.center_top() + egui::vec2(0.0, 6.0 * scale),
                        egui::Align2::CENTER_TOP,
                        "N",
                        egui::FontId::proportional(11.0 * scale),
                        egui::Color32::WHITE,
                    );
                    if let Some(coords) = &coords {
                        let (line, _) = u
                            .allocate_exact_size(egui::vec2(content_w, 15.0), egui::Sense::hover());
                        u.painter().text(
                            line.center(),
                            egui::Align2::CENTER_CENTER,
                            coords,
                            egui::FontId::monospace(11.0),
                            egui::Color32::from_rgb(200, 220, 240),
                        );
                    }
                });
        })
        .response
        .rect
}

fn draw_inventory_modal(
    ctx: &egui::Context,
    session: &mut GameSession,
    ui: &mut UiState,
    station: Station,
) {
    let pocket = station == Station::Pocket;
    let title = match station {
        Station::Pocket => "物品栏 (2×2 合成)",
        Station::Workbench => "工作台 (3×3 合成)",
        Station::Cutter => "切割机 · 木材与石材",
        Station::Mill => "作物碾磨机 · 麦种与树苗",
    };
    let grid_n = station.grid_size();
    let shift = ctx.input(|i| i.modifiers.shift);
    let player = &session.player;
    let furnace = near_furnace(&session.world, player.x, player.y, player.z);
    let mut close_now = false;
    let mut dress = false;
    let slot_sz = 38.0_f32;
    let left_w = 396.0_f32;
    let right_w = 322.0_f32;
    let win_w = left_w + right_w + 26.0;
    let win_h = 466.0_f32;
    let mut slots = Slots::default();
    let window = egui::Window::new(title)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size([win_w, win_h])
        .show(ctx, |u| {
            if ui.stack_dialog.is_some() {
                u.disable();
            }
            u.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            u.horizontal_top(|u| {
                // Left column: fixed-width Armor + Crafting + 27-slot Bag + 9-slot Hotbar
                u.allocate_ui_with_layout(
                    egui::vec2(left_w, win_h - 14.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |u| {
                        u.set_max_width(left_w);
                        u.horizontal_top(|u| {
                            if pocket {
                                // Armor slots column
                                u.allocate_ui_with_layout(
                                    egui::vec2(96.0, 174.0),
                                    egui::Layout::top_down(egui::Align::LEFT),
                                    |u| {
                                        let def = session.player.inventory.total_defense();
                                        u.small(format!("盔甲槽 (护甲 {def})"));
                                        let labels = ["头盔", "胸甲", "护腿", "靴子"];
                                        for (i, label) in labels.iter().enumerate() {
                                            u.horizontal(|u| {
                                                let resp = slots.draw(
                                                    u,
                                                    session,
                                                    ui,
                                                    Slot::Armor(i),
                                                    34.0,
                                                );
                                                if session.player.inventory.armor[i].is_none() {
                                                    resp.on_hover_text(*label);
                                                }
                                                u.small(*label);
                                            });
                                        }
                                    },
                                );
                                u.add_space(10.0);
                            }

                            // Crafting grid + output arrow + output slot
                            u.vertical(|u| {
                                if station == Station::Mill {
                                    u.label("放入杂草、蕨或树叶，点击右侧图标碾磨。");
                                    u.small("每次消耗一份原料，成功后产物进入背包。");
                                    u.small(
                                        "成功率见配方。按住 Shift 可连续碾磨背包中的同种原料。",
                                    );
                                } else if station == Station::Cutter {
                                    u.small("3×3 切割台 · 按住右键划过，每格放 1 个 · 点配方自动摆放");
                                } else {
                                    u.small(format!("{grid_n}×{grid_n} 合成栏 · 按住右键划过，每格放 1 个"));
                                }
                                u.horizontal(|u| {
                                    slots.draw_craft_grid(u, session, ui, grid_n, slot_sz);
                                    u.add_space(8.0);
                                    u.label(egui::RichText::new("➡").size(20.0));
                                    u.add_space(8.0);
                                    let matched = match_at(&ui.craft_grid, station);
                                    let out_stack = matched
                                        .map(|r| ItemStack::new(r.output_id, r.output_count, None));
                                    let resp = draw_item_badge(
                                        u,
                                        out_stack.as_ref(),
                                        matched.is_some(),
                                        44.0,
                                    );
                                    if let Some(recipe) = matched {
                                        let name = display_name(recipe.output_id);
                                        if matches!(recipe.kind, RecipeKind::SplitLog) {
                                            resp.clone().on_hover_text("每根原木产出 4 块木板，消耗斧头 1 点耐久。Shift 批量加工同种原木，斧头损坏时停止。");
                                        } else if let Some(chance) = recipe.mill_chance() {
                                            resp.clone().on_hover_text(format!(
                                                "成功率 {chance}%（Shift 批量碾磨）"
                                            ));
                                        } else {
                                            resp.clone().on_hover_text(format!(
                                                "每次合成 {} 个（左键取出，Shift 批量合成）",
                                                recipe.output_count
                                            ));
                                        }
                                        if resp.clicked() {
                                            let result = take_at(
                                                &mut session.player.inventory,
                                                &mut ui.craft_grid,
                                                station,
                                                &mut ui.held_cursor,
                                                shift,
                                                session.sim_ms,
                                            );
                                            if matches!(result, Ok(count) if count > 0) {
                                                session.sounds.push(crate::audio::Cue::Craft);
                                            }
                                            match result {
                                                Err(reason) => {
                                                    ui.status_toast = Some((reason.into(), 2.0))
                                                }
                                                Ok(count) if station == Station::Mill => {
                                                    let msg = if count == 0 {
                                                        "本次碾磨未获得种子".into()
                                                    } else {
                                                        format!("碾磨获得 {name} ×{count}")
                                                    };
                                                    ui.status_toast = Some((msg, 1.8));
                                                }
                                                Ok(count) if shift => {
                                                    ui.status_toast = Some((
                                                        format!(
                                                            "已合成 {} ×{count}",
                                                            display_name(recipe.output_id)
                                                        ),
                                                        2.0,
                                                    ))
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                });
                                if pocket {
                                    u.small("斧头 + 原木 → 4 块木板，每次消耗 1 点耐久");
                                }
                            });
                        });

                        u.add_space(6.0);
                        u.small("左键拿放 · 右键取半或放 1 个 · Shift + 左键快速移动或批量合成");
                        u.small("Shift + 右键按数量拆分 · Q 丢 1 个 · 拖到窗口外选择丢弃数量");
                        for row in [1, 2, 3, 0] {
                            if row == 0 {
                                u.add_space(8.0);
                            }
                            u.horizontal(|u| {
                                for col in 0..9 {
                                    let idx = row * 9 + col;
                                    slots.draw(u, session, ui, Slot::Bag(idx), slot_sz);
                                }
                            });
                        }
                        equipment::equipped_tool(u, &session.player);
                    },
                );

                // Vertical divider line drawn cleanly without expanding layout
                let (div_rect, _) =
                    u.allocate_exact_size(egui::vec2(6.0, win_h - 14.0), egui::Sense::hover());
                u.painter().line_segment(
                    [div_rect.center_top(), div_rect.center_bottom()],
                    egui::Stroke::new(1.0_f32, egui::Color32::from_gray(75)),
                );

                // Right column: fixed-width Recipe Book / Item Library
                u.allocate_ui_with_layout(
                    egui::vec2(right_w, win_h - 14.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |u| {
                        u.set_max_width(right_w);
                        u.horizontal(|u| {
                            if pocket && u.button("装扮 C").clicked() {
                                dress = true;
                            }
                            if u.selectable_label(!ui.show_item_library, "📖 配方书")
                                .clicked()
                            {
                                ui.show_item_library = false;
                            }
                            if u.selectable_label(ui.show_item_library, "📦 物品库")
                                .clicked()
                            {
                                ui.show_item_library = true;
                            }
                            u.with_layout(egui::Layout::right_to_left(egui::Align::Center), |u| {
                                if u.button("× 关闭").clicked() {
                                    close_now = true;
                                }
                            });
                        });

                        if ui.show_item_library {
                            draw_catalog(u, session, ui);
                        } else {
                            draw_recipe_book(u, session, ui, station, furnace, shift);
                        }
                    },
                );
            });
        });

    if dress {
        return_craft_and_cursor(session, ui);
        ui.open_wardrobe(session);
    } else if close_now {
        return_craft_and_cursor(session, ui);
        ui.modal = ActiveModal::None;
    } else if let Some(window) = window {
        slots.finish(ctx, window.response.rect, session, ui);
    }
}

fn draw_catalog(u: &mut egui::Ui, session: &mut GameSession, ui: &mut UiState) {
    u.horizontal(|u| {
        let edit = u.add(
            egui::TextEdit::singleline(&mut ui.library_search)
                .desired_width(210.0)
                .hint_text("按名称、别名或 ID 搜索"),
        );
        ui.editing_search = edit.has_focus();
        if !ui.library_search.is_empty() && u.button("×").clicked() {
            ui.library_search.clear();
        }
    });
    u.horizontal_wrapped(|u| {
        for (i, &cat) in catalog::CATEGORIES.iter().enumerate() {
            u.selectable_value(&mut ui.library_category, i, cat);
        }
    });
    let mut ids = catalog::search(ui.library_category, &ui.library_search);
    let creative = session.player.mode == GameMode::Creative;
    u.small(format!(
        "共 {} 项 · {}",
        ids.len(),
        if creative {
            "点击领取一组"
        } else {
            "点击查看配方"
        }
    ));
    egui::ScrollArea::vertical()
        .id_salt(("library", ui.library_category, &ui.library_search))
        .max_height(290.0)
        .auto_shrink([false, false])
        .show(u, |u| {
            if ui.library_category == 2 {
                // Only reorder the unfiltered grid. Keep exact matches first when searching.
                let grouped = ui.library_search.trim().is_empty();
                if grouped {
                    // Place shears with the instruments so the last fish row stays uniform.
                    ids.sort_by_key(|&id| {
                        if id == voxorb_core::block_ids::item::SHEARS {
                            Some(26)
                        } else {
                            crate::atlas::tool_index(id)
                        }
                    });
                }
                let equipped = session.player.inventory.slots[session.player.selected_slot]
                    .as_ref()
                    .map(|stack| stack.id);
                egui::Grid::new("tool_library")
                    .min_col_width(0.)
                    .spacing([4., 4.])
                    .show(u, |u| {
                        let mut column = 0;
                        for &id in &ids {
                            if grouped && id == voxorb_core::block_ids::item::FISH_BUCKET_FIRST {
                                u.end_row();
                                column = 0;
                            }
                            if grouped && column == 0 {
                                equipment::tool_row_label(u, id);
                            }
                            let st = ItemStack::new(id, 1, None);
                            if equipment::catalog_tile(u, &st, equipped == Some(id)).clicked() {
                                select_catalog_item(session, ui, id);
                            }
                            column += 1;
                            if column == 5 {
                                u.end_row();
                                column = 0;
                            }
                        }
                    });
            } else {
                for id in ids {
                    u.horizontal(|u| {
                        equipment::inline_icon(u, id, 28.);
                        if u.button(format!("{}  #{id}", display_name(id))).clicked() {
                            select_catalog_item(session, ui, id);
                        }
                    });
                }
            }
        });
}

fn select_catalog_item(session: &mut GameSession, ui: &mut UiState, id: u16) {
    let name = display_name(id);
    if session.player.mode == GameMode::Creative {
        let n = voxorb_core::blocks::max_stack_size(id);
        let got = n - session.player.inventory.add(id, n, None);
        let msg = if got > 0 {
            format!("已获得 {name} ×{got}")
        } else {
            "物品栏已满".into()
        };
        ui.status_toast = Some((msg, 1.6));
    } else if all_recipes().iter().any(|r| r.output_id == id) {
        ui.recipe_category = 0;
        ui.recipe_filter = Some(id);
        ui.show_item_library = false;
    } else {
        ui.status_toast = Some((format!("{name} 暂无合成配方"), 1.6));
    }
}

fn draw_recipe_book(
    u: &mut egui::Ui,
    session: &mut GameSession,
    ui: &mut UiState,
    station: Station,
    furnace: bool,
    shift: bool,
) {
    let machine = matches!(station, Station::Cutter | Station::Mill);
    if !machine {
        u.horizontal_wrapped(|u| {
            for (i, &cat) in RECIPE_CATEGORIES.iter().enumerate() {
                if u.selectable_label(ui.recipe_category == i, cat).clicked() {
                    ui.recipe_category = i;
                    ui.recipe_filter = None;
                }
            }
        });
    } else {
        u.small(format!("{}配方 · 点击放入材料", station.name()));
    }
    if let Some(id) = ui.recipe_filter {
        if u.button(format!("仅显示 {}  ×", display_name(id)))
            .clicked()
        {
            ui.recipe_filter = None;
        }
    }
    let cat = RECIPE_CATEGORIES[ui.recipe_category];
    if cat == "染色" {
        u.label("手持染色剂右键点击玻璃或水泥可换色。水泥遇水或淋雨会凝固成同色混凝土。");
    }
    egui::ScrollArea::vertical()
        .id_salt((
            "recipe_book",
            station.name(),
            ui.recipe_category,
            ui.recipe_filter,
        ))
        .max_height(if machine { 384.0 } else { 310.0 })
        .auto_shrink([false, false])
        .show(u, |u| {
            let inv = &mut session.player.inventory;
            let mut rows = Vec::new();
            for recipe in all_recipes() {
                if (machine && !recipe.fits(station) && ui.recipe_filter.is_none())
                    || (!machine && ui.recipe_category != 0 && !recipe.categories.contains(&cat))
                    || ui.recipe_filter.is_some_and(|id| recipe.output_id != id)
                {
                    continue;
                }
                let ready = recipe.available(inv, &ui.craft_grid, station, furnace);
                rows.push((recipe, ready));
            }
            if machine {
                rows.sort_by_key(|(_, ready)| ready.is_err());
            }
            for (recipe, ready) in rows {
                let inputs = recipe.ingredients_for(inv, &ui.craft_grid);
                let ingredients = inputs
                    .iter()
                    .map(|&(id, n)| format!("{}×{n}", display_name(id)))
                    .collect::<Vec<_>>()
                    .join(" + ");
                let name = display_name(recipe.output_id);
                let tag = if recipe.is_smelt() {
                    "熔炼 · "
                } else if !recipe.fits(station) {
                    match recipe.station {
                        Station::Mill => "碾磨 · ",
                        Station::Cutter => "切割 · ",
                        Station::Workbench => "工作台 · ",
                        Station::Pocket => "随身 · ",
                    }
                } else {
                    ""
                };
                let action = if recipe.is_smelt() {
                    "点击熔炼，Shift 批量熔炼。也可用一桶岩浆作燃料。"
                } else if station == Station::Mill {
                    "点击放入原料，随后点击产物图标碾磨"
                } else {
                    "点击放入合成栏"
                };
                let split = matches!(recipe.kind, RecipeKind::SplitLog);
                let tip = if split {
                    format!(
                        "任意斧头 + 任意原木 ×1\n每次取出消耗 1 点耐久\n{}",
                        ready.err().unwrap_or(action)
                    )
                } else {
                    format!("{ingredients}\n{}", ready.err().unwrap_or(action))
                };
                u.horizontal(|u| {
                    equipment::inline_icon(u, recipe.output_id, 24.);
                    let label = if split {
                        format!("斧劈 · {name} ×{}", recipe.output_count)
                    } else if let Some(chance) = recipe.mill_chance() {
                        format!("{tag}{name} · {chance}%")
                    } else {
                        format!("{tag}{name} ×{}", recipe.output_count)
                    };
                    let btn = u
                        .add_enabled(ready.is_ok(), egui::Button::new(label))
                        .on_disabled_hover_text(&tip)
                        .on_hover_text(&tip);
                    if machine || cat == "染色" || inputs.len() <= 2 {
                        u.label("←");
                        for &(id, n) in &inputs {
                            equipment::inline_icon(u, id, 22.);
                            if n > 1 {
                                u.small(format!("×{n}"));
                            }
                        }
                    }
                    if btn.clicked() {
                        let message = if ui.held_cursor.is_some() {
                            "请先放下手中的物品".into()
                        } else if recipe.is_smelt() {
                            recipe
                                .smelt(inv, furnace, shift)
                                .map(|n| format!("已熔炼 {name} ×{n}"))
                                .unwrap_or_else(String::from)
                        } else {
                            recipe
                                .fill_grid(inv, &mut ui.craft_grid, station)
                                .map(|_| "已放入合成栏".into())
                                .unwrap_or_else(String::from)
                        };
                        ui.status_toast = Some((message, 1.8));
                    }
                });
            }
        });
}

fn draw_container_modal(
    ctx: &egui::Context,
    session: &mut GameSession,
    ui: &mut UiState,
    primary: (i32, i32, i32),
    partner: Option<(i32, i32, i32)>,
    title: &str,
) {
    let mut close_now = false;
    let mut slots = Slots::default();
    let window = egui::Window::new(title)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .show(ctx, |u| {
            if ui.stack_dialog.is_some() {
                u.disable();
            }
            for key in std::iter::once(primary).chain(partner) {
                for row in 0..3 {
                    u.horizontal(|u| {
                        for col in 0..9 {
                            slots.draw(u, session, ui, Slot::Chest(key, row * 9 + col), 40.0);
                        }
                    });
                }
            }
            u.separator();
            u.label("玩家物品栏");
            for row in [1, 2, 3, 0] {
                u.horizontal(|u| {
                    for col in 0..9 {
                        slots.draw(u, session, ui, Slot::Bag(row * 9 + col), 40.0);
                    }
                });
            }
            u.small("右键取半或放 1 个 · Shift + 右键按数量拆分 · Q 丢 1 个 · 拖出窗口丢弃");
            if u.button("关闭").clicked() {
                close_now = true;
            }
        });

    if close_now {
        return_craft_and_cursor(session, ui);
        ui.modal = ActiveModal::None;
    } else if let Some(window) = window {
        slots.finish(ctx, window.response.rect, session, ui);
    }
}

fn draw_sign_modal(
    ctx: &egui::Context,
    session: &mut GameSession,
    ui: &mut UiState,
    pos: (i32, i32, i32),
) {
    egui::Window::new("编辑告示牌")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .show(ctx, |u| {
            for line in &mut ui.sign_lines {
                u.text_edit_singleline(line);
            }
            u.horizontal(|u| {
                if u.button("保存").clicked() {
                    session.world.signs.insert(pos, ui.sign_lines.clone());
                    ui.modal = ActiveModal::None;
                }
                if u.button("取消").clicked() {
                    ui.modal = ActiveModal::None;
                }
            });
        });
}
