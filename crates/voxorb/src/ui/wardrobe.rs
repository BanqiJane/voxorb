//! Wardrobe edits are staged. Only Apply changes the traveler or their saved outfits.
use super::{ActiveModal, GameSession, UiState};
use bevy_egui::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32 as Color, FontId, Layout, Rect, RichText,
    Sense, Stroke, Ui,
};
use voxorb_core::appearance::*;

const MINT: Color = Color::from_rgb(98, 224, 200);
const MUTED: Color = Color::from_rgb(158, 180, 196);
const WHITE: Color = Color::from_rgb(235, 245, 249);
const PANEL: Color = Color::from_rgb(19, 30, 43);
const TILE: Color = Color::from_rgb(36, 52, 69);
const EDGE: Color = Color::from_rgb(54, 75, 91);
const GOLD: Color = Color::from_rgb(255, 201, 109);
const COLORS: [u32; 10] = [
    0xfff3d8, 0xffbc49, 0xd96644, 0xee93a3, 0x8058a3, 0x365bab, 0x188c8b, 0x67854c, 0x84432b,
    0x293449,
];

#[derive(Default, Clone, Copy, PartialEq)]
pub(crate) enum TryPose {
    #[default]
    Idle,
    Run,
    Fly,
    Strike,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub(crate) enum Tab {
    Presets,
    Face,
    #[default]
    Clothes,
    Dye,
}

#[derive(Default)]
pub(crate) struct DressingRoom {
    pub texture: Option<egui::TextureId>,
    pub draft: Wardrobe,
    pub pose: TryPose,
    pub yaw: f32,
    pub close_up: bool,
    tab: Tab,
    keep_face: bool,
    overwrite: Option<usize>,
}

impl DressingRoom {
    pub fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.close_up = tab == Tab::Face;
        self.overwrite = None;
    }
}

impl UiState {
    pub fn open_wardrobe(&mut self, game: &GameSession) {
        self.dressing = DressingRoom {
            texture: self.dressing.texture,
            draft: game.player.wardrobe,
            yaw: 0.38,
            ..Default::default()
        };
        self.modal = ActiveModal::Wardrobe;
    }
}

pub(super) fn show(ctx: &egui::Context, game: &mut GameSession, state: &mut UiState) {
    let screen = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::background()).rect_filled(
        screen,
        0,
        Color::from_black_alpha(137),
    );
    let w = (screen.width() - 70.).clamp(510., 886.);
    let h = (screen.height() - 190.).clamp(206., 418.);
    let left = (w * 0.406).min(h * 0.90);
    let room = &mut state.dressing;
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new("旅行者衣橱")
        .id(egui::Id::new("wardrobe"))
        .anchor(Align2::CENTER_CENTER, [0., 0.])
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(20)
                .stroke(Stroke::new(1_f32, EDGE))
                .corner_radius(14),
        )
        .show(ctx, |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = vec2(7., 9.);
            ui.spacing_mut().button_padding = vec2(10., 6.);
            ui.horizontal(|ui| {
                let (logo, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
                let c = logo.center();
                for (x, y, b) in [
                    (0., 0., 12.),
                    (-8., 0., 5.),
                    (8., 0., 5.),
                    (0., -8., 5.),
                    (0., 8., 5.),
                ] {
                    ui.painter().rect_filled(
                        Rect::from_center_size(c + vec2(x, y), vec2(b, b)),
                        1,
                        GOLD,
                    );
                }
                ui.label(RichText::new("旅行者衣橱").size(23.).strong().color(WHITE));
                ui.add_space(14.);
                ui.colored_label(MUTED, "性别");
                for (gender, label) in [(Gender::Male, "男"), (Gender::Female, "女")] {
                    if chip(ui, label, room.draft.worn.gender == gender, 54., 30.) {
                        room.draft.worn.gender = gender;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(Button::new(RichText::new("×").size(19.).color(MUTED)).frame(false))
                        .on_hover_text("取消   Esc")
                        .clicked()
                    {
                        cancel = true;
                    }
                    if w >= 560. {
                        ui.label(RichText::new("装扮不影响护甲属性").size(13.).color(MUTED));
                    }
                });
            });
            ui.add_space(1.);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left, h), Layout::top_down(Align::Center), |ui| {
                    ui.set_width(left);
                    stage(ui, room, left, h - 41.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        ui.spacing_mut().button_padding.x = 4.;
                        let width = ((left - 17.) / 4.).floor();
                        for (pose, text) in [
                            (TryPose::Idle, "站立"),
                            (TryPose::Run, "跑步"),
                            (TryPose::Fly, "飞行"),
                            (TryPose::Strike, "挥击"),
                        ] {
                            if chip(ui, text, room.pose == pose, width, 31.) {
                                room.pose = pose;
                            }
                        }
                    });
                });
                ui.add_space(7.);
                let right = ui.available_width();
                ui.allocate_ui_with_layout(vec2(right, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(right);
                    ui.horizontal(|ui| {
                        let width = (right - 21.) / 4.;
                        for (tab, text) in [
                            (Tab::Presets, "套装"),
                            (Tab::Face, "面容"),
                            (Tab::Clothes, "服饰"),
                            (Tab::Dye, "染色"),
                        ] {
                            if chip(ui, text, room.tab == tab, width, 36.) {
                                room.select(tab);
                            }
                        }
                    });
                    ui.add_space(3.);
                    egui::ScrollArea::vertical()
                        .id_salt(("wardrobe_form", room.tab as u8))
                        .max_height(h - 60.)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width() - 6.);
                            match room.tab {
                                Tab::Presets => presets(ui, room),
                                Tab::Face => face(ui, &mut room.draft.worn),
                                Tab::Clothes => clothes(ui, &mut room.draft.worn),
                                Tab::Dye => dye(ui, &mut room.draft.worn),
                            }
                        });
                });
            });
            ui.add_space(2.);
            ui.separator();
            ui.horizontal(|ui| {
                if chip(ui, "还原穿着", false, 88., 34.) {
                    room.draft.worn = game.player.wardrobe.worn;
                }
                if w > 680. {
                    let changed = room.draft != game.player.wardrobe;
                    ui.colored_label(
                        if changed { GOLD } else { MUTED },
                        if changed {
                            "试穿中，确认后保存搭配"
                        } else {
                            "当前装扮"
                        },
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    apply = ui
                        .add_sized(
                            [124., 38.],
                            Button::new(RichText::new("确认并保存").color(PANEL).strong())
                                .fill(MINT)
                                .corner_radius(7),
                        )
                        .clicked();
                    cancel |= chip(ui, "取消", false, 78., 38.);
                });
            });
        });
    if apply {
        game.player.wardrobe = room.draft;
        game.save_pending = true;
        state.status_toast = Some(("装扮已更新".into(), 1.8));
    }
    if cancel || apply {
        state.modal = ActiveModal::None;
    }
}

fn chip(ui: &mut Ui, label: &str, active: bool, w: f32, h: f32) -> bool {
    let text = RichText::new(label)
        .size(14.)
        .color(if active { MINT } else { WHITE });
    let button = Button::new(text)
        .fill(if active {
            Color::from_rgb(24, 72, 77)
        } else {
            TILE
        })
        .stroke(Stroke::new(1_f32, if active { MINT } else { EDGE }))
        .corner_radius(6);
    ui.add_sized([w, h], button).clicked()
}

fn stage(ui: &mut Ui, room: &mut DressingRoom, width: f32, height: f32) {
    let (area, drag) = ui.allocate_exact_size(vec2(width, height), Sense::drag());
    if drag.dragged() {
        room.yaw += drag.drag_delta().x * 0.018;
    }
    drag.on_hover_cursor(egui::CursorIcon::Grab);
    let p = ui.painter_at(area);
    // A stepped coastal skyline and a projected plinth behind the transparent render.
    for i in 0..48 {
        let f = i as f32 / 48.;
        let y = area.top() + f * height;
        p.rect_filled(
            Rect::from_min_size(pos2(area.left(), y), vec2(width, height / 48. + 1.)),
            0,
            Color::from_rgb(
                25 + (34. * f) as u8,
                55 + (83. * f) as u8,
                79 + (68. * f) as u8,
            ),
        );
    }
    for i in 0..29 {
        let x = ((i * 137 + 31) % 311) as f32 / 311.;
        let y = ((i * 79 + 23) % 197) as f32 / 360.;
        let point = area.min + vec2(x * width, y * height);
        let len = if i % 6 == 0 { 3.5 } else { 1. };
        for d in [vec2(len, 0.), vec2(0., len)] {
            p.line_segment(
                [point - d, point + d],
                Stroke::new(1_f32, Color::from_white_alpha(130)),
            );
        }
    }
    for row in 0..2 {
        for i in 0..42 {
            let x = i as f32 / 42.;
            let y = (0.69
                + 0.12 * row as f32
                + 0.07 * (x * 11. + row as f32 * 3. - 1.).sin()
                + 0.035 * (x * 26.).sin())
            .min(0.9);
            let y = (y * 40.).round() / 40.;
            p.rect_filled(
                Rect::from_min_max(
                    area.min + vec2(x * width, height * y),
                    area.min + vec2((x + 0.025) * width, height),
                ),
                0,
                if row == 0 {
                    Color::from_rgb(43, 96, 112)
                } else {
                    Color::from_rgb(28, 65, 83)
                },
            );
        }
    }
    let ih = height.min(width / 0.8);
    let rect = Rect::from_center_size(area.center(), vec2(ih * 0.8, ih));
    if !room.close_up {
        for (dy, rx, ry, c) in [
            (6., 0.29, 0.049, 0x102d40),
            (0., 0.29, 0.049, 0x5dc3bb),
            (-1., 0.282, 0.044, 0x39778a),
            (0., 0.18, 0.031, 0x235066),
        ] {
            p.add(egui::Shape::ellipse_filled(
                pos2(area.center().x, rect.top() + ih * 0.931 + dy),
                vec2(ih * rx, ih * ry),
                color(c),
            ));
        }
    }
    if let Some(texture) = room.texture {
        p.image(
            texture,
            rect,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color::WHITE,
        );
    }
    p.text(
        area.min + vec2(13., 13.),
        Align2::LEFT_TOP,
        "拖动旋转",
        FontId::proportional(12.),
        WHITE,
    );
    let zoom = Rect::from_min_size(area.right_top() + vec2(-64., 9.), vec2(55., 26.));
    if ui
        .new_child(egui::UiBuilder::new().max_rect(zoom))
        .put(
            zoom,
            Button::new(if room.close_up { "全身" } else { "近看" })
                .fill(Color::from_black_alpha(85)),
        )
        .clicked()
    {
        room.close_up = !room.close_up;
    }
}

fn color(c: u32) -> Color {
    Color::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn choices<T: Copy + PartialEq>(ui: &mut Ui, label: &str, value: &mut T, items: &[(T, &str)]) {
    let options_width = ui.available_width() - 60.;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding.x = 4.;
        ui.add_sized(
            [52., 35.],
            egui::Label::new(RichText::new(label).color(MUTED)),
        );
        let w = ((options_width + 5.) / items.len() as f32 - 7.)
            .floor()
            .clamp(62., 102.);
        for &(v, name) in items {
            if chip(ui, name, *value == v, w, 35.) {
                *value = v;
            }
        }
    });
}

fn clothes(ui: &mut Ui, a: &mut Look) {
    ui.spacing_mut().item_spacing.y = 13.;
    choices(
        ui,
        "头饰",
        &mut a.hat,
        &[
            (Hat::None, "无"),
            (Hat::Goggles, "风镜"),
            (Hat::Cap, "鸭舌帽"),
            (Hat::Beanie, "绒帽"),
            (Hat::Straw, "草帽"),
        ],
    );
    choices(
        ui,
        "上衣",
        &mut a.top,
        &[
            (Top::Jacket, "猎装夹克"),
            (Top::Hoodie, "连帽衫"),
            (Top::Sailor, "海魂衫"),
            (Top::Suit, "航天服"),
            (Top::SailorUniform, "水手服"),
            (Top::Gakuran, "立领服"),
        ],
    );
    choices(
        ui,
        "下装",
        &mut a.bottom,
        &[
            (Bottom::Cargo, "工装裤"),
            (Bottom::Shorts, "短裤"),
            (Bottom::Skirt, "百褶裙"),
            (Bottom::Slacks, "直筒裤"),
        ],
    );
    choices(
        ui,
        "鞋子",
        &mut a.shoes,
        &[
            (Shoes::Boots, "长靴"),
            (Shoes::Trainers, "运动鞋"),
            (Shoes::HighTops, "高帮鞋"),
            (Shoes::Loafers, "乐福鞋"),
        ],
    );
    choices(
        ui,
        "配饰",
        &mut a.accessory,
        &[
            (Accessory::None, "无"),
            (Accessory::Pack, "背包"),
            (Accessory::Scarf, "围巾"),
            (Accessory::Cape, "披风"),
        ],
    );
    choices(
        ui,
        "手部",
        &mut a.gloves,
        &[(false, "露手"), (true, "手套")],
    );
    ui.separator();
    ui.colored_label(MUTED, "在「染色」里调整衣料、饰边和鞋子的颜色。");
}

fn palette(ui: &mut Ui, name: &str, value: &mut u32, colors: &[u32]) {
    let colors_width = ui.available_width() - 108.;
    ui.horizontal_wrapped(|ui| {
        ui.add_sized(
            [52., 35.],
            egui::Label::new(RichText::new(name).color(MUTED)),
        );
        let size = (colors_width / colors.len() as f32 - 7.).clamp(16., 26.);
        for &c in colors {
            let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::click());
            if r.clicked() {
                *value = c;
            }
            let p = ui.painter();
            p.circle_filled(rect.center(), size * 0.44, color(c));
            if r.hovered() || c == *value {
                p.circle_stroke(
                    rect.center(),
                    size * 0.53,
                    Stroke::new(2_f32, if c == *value { MINT } else { WHITE }),
                );
            }
        }
        let mut rgb = color(*value).to_array()[..3].try_into().unwrap();
        if ui
            .color_edit_button_srgb(&mut rgb)
            .on_hover_text("自定义颜色")
            .changed()
        {
            *value = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
        }
    });
}

fn face(ui: &mut Ui, a: &mut Look) {
    palette(
        ui,
        "肤色",
        &mut a.skin,
        &[
            0xffe1cd, 0xffc497, 0xefad7c, 0xcc865b, 0xab6a48, 0x814933, 0x5e352c, 0x402729,
        ],
    );
    choices(
        ui,
        "发型",
        &mut a.hair,
        &[
            (Hair::Crop, "短发"),
            (Hair::Bob, "齐肩"),
            (Hair::Ponytail, "马尾"),
            (Hair::Curls, "卷发"),
            (Hair::Shaved, "光头"),
        ],
    );
    palette(
        ui,
        "发色",
        &mut a.hair_color,
        &[
            0x221d25, 0x482b2a, 0x91472d, 0xefa857, 0xf4deac, 0xe0e2ed, 0x815397, 0xe394a6,
            0x329891,
        ],
    );
    choices(
        ui,
        "眼型",
        &mut a.eyes,
        &[
            (Eyes::Round, "圆眼"),
            (Eyes::Focused, "英气"),
            (Eyes::Smile, "笑眼"),
        ],
    );
    palette(
        ui,
        "瞳色",
        &mut a.eye_color,
        &[
            0x30202a, 0x754434, 0xb06933, 0x477555, 0x196d76, 0x3887d4, 0x8456ba, 0xcb6393,
        ],
    );
    choices(ui, "雀斑", &mut a.freckles, &[(false, "无"), (true, "有")]);
    ui.separator();
    ui.colored_label(MUTED, "点击色板右侧的方块可以自由调色。");
}

fn dye(ui: &mut Ui, a: &mut Look) {
    ui.spacing_mut().item_spacing.y = 17.;
    palette(ui, "上衣", &mut a.fabric, &COLORS);
    palette(ui, "饰边", &mut a.trim, &COLORS);
    palette(ui, "下装", &mut a.pants, &COLORS);
    palette(ui, "皮革", &mut a.leather, &COLORS);
    ui.separator();
    ui.colored_label(
        MUTED,
        "皮革颜色用于鞋子、手套和背包。点击色板右侧的方块自定义颜色。",
    );
}

pub(crate) fn styles() -> [(&'static str, Look); 6] {
    [
        ("林地行者", Look::default()),
        (
            "海岛假日",
            Look {
                skin: 0xab6a48,
                hair: Hair::Ponytail,
                hair_color: 0x241d25,
                eyes: Eyes::Smile,
                hat: Hat::Straw,
                top: Top::Sailor,
                bottom: Bottom::Shorts,
                shoes: Shoes::Trainers,
                accessory: Accessory::None,
                gloves: false,
                fabric: 0x3168a0,
                trim: 0xe45740,
                pants: 0xeaba6f,
                leather: 0xe45740,
                ..Default::default()
            },
        ),
        (
            "莓果冬日",
            Look {
                skin: 0xffe1cd,
                hair: Hair::Bob,
                hair_color: 0x632e47,
                hat: Hat::Beanie,
                top: Top::Hoodie,
                bottom: Bottom::Skirt,
                shoes: Shoes::HighTops,
                accessory: Accessory::Scarf,
                fabric: 0xb44061,
                trim: 0xffe7ab,
                pants: 0x59354c,
                leather: 0x613a46,
                ..Default::default()
            },
        ),
        (
            "远星信使",
            Look {
                skin: 0x814933,
                hair: Hair::Curls,
                hair_color: 0xd0dbed,
                eyes: Eyes::Focused,
                freckles: false,
                hat: Hat::None,
                top: Top::Suit,
                accessory: Accessory::Cape,
                fabric: 0x7785c6,
                trim: 0x45deed,
                pants: 0x303551,
                leather: 0x434d75,
                ..Default::default()
            },
        ),
        (
            "日系校服·水手",
            Look {
                hat: Hat::None,
                hair: Hair::Bob,
                hair_color: 0x322738,
                eye_color: 0x663f37,
                freckles: false,
                top: Top::SailorUniform,
                bottom: Bottom::Skirt,
                shoes: Shoes::Loafers,
                accessory: Accessory::None,
                gloves: false,
                fabric: 0xfff9ed,
                trim: 0xc62f48,
                pants: 0x23375b,
                leather: 0x55302d,
                ..Default::default()
            },
        ),
        (
            "日系校服·立领",
            Look {
                hat: Hat::None,
                hair: Hair::Crop,
                hair_color: 0x262334,
                eye_color: 0x364056,
                freckles: false,
                top: Top::Gakuran,
                bottom: Bottom::Slacks,
                shoes: Shoes::Loafers,
                accessory: Accessory::None,
                gloves: false,
                fabric: 0x242c40,
                trim: 0xffc259,
                pants: 0x242c40,
                leather: 0x36242a,
                ..Default::default()
            },
        ),
    ]
}

fn try_on(worn: &mut Look, look: Look, keep_face: bool) {
    *worn = if keep_face {
        Look {
            gender: worn.gender,
            skin: worn.skin,
            hair: worn.hair,
            hair_color: worn.hair_color,
            eyes: worn.eyes,
            eye_color: worn.eye_color,
            freckles: worn.freckles,
            ..look
        }
    } else {
        look
    };
}

fn presets(ui: &mut Ui, room: &mut DressingRoom) {
    let draft = &mut room.draft;
    let sets = styles();
    ui.horizontal(|ui| {
        ui.colored_label(MUTED, "整套试穿");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.checkbox(&mut room.keep_face, "保留性别、面容和发型");
        });
    });
    let width = (ui.available_width() - 7.) / 2.;
    for row in sets.chunks(2) {
        ui.horizontal(|ui| {
            for &(name, look) in row {
                let (rect, b) = ui.allocate_exact_size(vec2(width, 36.), Sense::click());
                ui.painter()
                    .rect_filled(rect, 6, if b.hovered() { EDGE } else { TILE });
                ui.painter().text(
                    rect.left_center() + vec2(14., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(14.),
                    WHITE,
                );
                if b.clicked() {
                    // Built-in sets are shared. Only a saved custom look has a chosen gender.
                    let preset = Look {
                        gender: draft.worn.gender,
                        ..look
                    };
                    try_on(&mut draft.worn, preset, room.keep_face);
                    room.overwrite = None;
                }
                if width > 180. {
                    for (i, c) in [look.pants, look.trim, look.fabric].into_iter().enumerate() {
                        ui.painter().circle_filled(
                            rect.right_center() - vec2(20. + i as f32 * 15., 0.),
                            6.5,
                            color(c),
                        );
                    }
                }
            }
        });
    }
    ui.add_space(3.);
    ui.separator();
    ui.colored_label(MUTED, "我的搭配");
    for (i, slot) in draft.outfits.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("搭配 {}", i + 1));
                if let Some(look) = slot {
                    for c in [look.fabric, look.trim, look.pants] {
                        let (r, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
                        ui.painter().circle_filled(r.center(), 7., color(c));
                    }
                    if chip(ui, "试穿", false, 55., 32.) {
                        try_on(&mut draft.worn, *look, room.keep_face);
                        room.overwrite = None;
                    }
                } else {
                    ui.colored_label(MUTED, "空");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let confirm = room.overwrite == Some(i);
                    if chip(
                        ui,
                        if confirm {
                            "确认覆盖"
                        } else {
                            "存入当前搭配"
                        },
                        confirm,
                        109.,
                        32.,
                    ) {
                        if slot.is_some() && !confirm {
                            room.overwrite = Some(i);
                        } else {
                            *slot = Some(draft.worn);
                            room.overwrite = None;
                        }
                    }
                });
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_tests::Scratch;
    #[test]
    fn wardrobe_clicks_stage_cancel_and_save() {
        let file = Scratch::new("wardrobe");
        let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
        let mut ui = UiState::default();
        let ctx = egui::Context::default();
        let click = |label: &str, game: &mut GameSession, ui: &mut UiState| {
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 720.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| show(ctx, game, ui),
                )
            };
            frame(vec![]);
            let pos = frame(vec![])
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().trim() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };
        ui.open_wardrobe(&game);
        click("女", &mut game, &mut ui);
        assert_eq!(
            ui.dressing.draft.worn,
            Look {
                gender: Gender::Female,
                ..Look::default()
            }
        );
        click("绒帽", &mut game, &mut ui);
        assert_eq!(ui.dressing.draft.worn.hat, Hat::Beanie);
        click("取消", &mut game, &mut ui);
        assert_eq!(game.player.wardrobe, Wardrobe::default());
        assert_eq!(ui.modal, ActiveModal::None);
        ui.open_wardrobe(&game);
        click("套装", &mut game, &mut ui);
        click("日系校服·立领", &mut game, &mut ui);
        assert_eq!(ui.dressing.draft.worn.top, Top::Gakuran);
        click("女", &mut game, &mut ui);
        click("日系校服·水手", &mut game, &mut ui);
        assert_eq!(ui.dressing.draft.worn.top, Top::SailorUniform);
        assert_eq!(ui.dressing.draft.worn.gender, Gender::Female);
        assert_eq!(ui.dressing.draft.worn.shoes, Shoes::Loafers);
        click("取消", &mut game, &mut ui);
        ui.open_wardrobe(&game);
        for label in [
            "女",
            "近看",
            "跑步",
            "套装",
            "海岛假日",
            "面容",
            "卷发",
            "服饰",
            "连帽衫",
            "套装",
            "存入当前搭配",
            "确认并保存",
        ] {
            click(label, &mut game, &mut ui);
        }
        assert_eq!(ui.modal, ActiveModal::None);
        assert!(ui.dressing.pose == TryPose::Run);
        assert!(game.save_pending);
        let saved = game.player.wardrobe;
        assert_eq!(saved.worn.gender, Gender::Female);
        assert_eq!(saved.worn.hat, Hat::Straw);
        assert_eq!(saved.worn.hair, Hair::Curls);
        assert_eq!(saved.worn.top, Top::Hoodie);
        assert_eq!(saved.outfits[0], Some(saved.worn));
        game.save(&settings, &ui).unwrap();
        let (loaded, _) = GameSession::bootstrap(&file.options()).unwrap();
        assert_eq!(loaded.player.wardrobe, saved);
        ui.open_wardrobe(&game);
        for label in ["套装", "保留性别、面容和发型", "远星信使"] {
            click(label, &mut game, &mut ui);
        }
        assert_eq!(ui.dressing.draft.worn.top, Top::Suit);
        assert_eq!(ui.dressing.draft.worn.hair, Hair::Curls);
        click("男", &mut game, &mut ui);
        click("试穿", &mut game, &mut ui);
        assert_eq!(ui.dressing.draft.worn.gender, Gender::Male);
        click("保留性别、面容和发型", &mut game, &mut ui);
        click("试穿", &mut game, &mut ui);
        assert_eq!(ui.dressing.draft.worn, saved.worn);
        click("男", &mut game, &mut ui);
        click("还原穿着", &mut game, &mut ui);
        assert_eq!(ui.dressing.draft.worn, saved.worn);
        assert_eq!(game.player.wardrobe, saved);
    }
}
