//! Pause menu with persistent navigation and independent scrolling for each settings page.

use crate::state::{ActiveModal, GameSession, GameSettings, PauseTab, SceneMode, UiState};
use bevy::prelude::Window;
use bevy::window::{MonitorSelection, WindowMode};
use bevy_egui::egui;
use voxorb_core::player::GameMode;
use voxorb_core::terrain_common::CHUNK;
use voxorb_core::voyage::{GraphicsQuality, VoyageStore};

pub(crate) fn draw_pause_menu(
    ctx: &egui::Context,
    session: &mut GameSession,
    settings: &mut GameSettings,
    ui: &mut UiState,
    primary_win: Option<&mut Window>,
) {
    let width = (ctx.screen_rect().width() - 48.0).clamp(340.0, 416.0);
    let page_height = (ctx.screen_rect().height() - 208.0).clamp(90.0, 268.0);
    egui::Window::new("游戏菜单")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size([width, page_height + 124.0])
        .frame(egui::Frame::window(&ctx.style()).inner_margin(12))
        .show(ctx, |u| {
            u.spacing_mut().item_spacing.y = 6.0;
            u.horizontal(|u| {
                let tab_width =
                    (u.available_width() - 4.0 * u.spacing().item_spacing.x - 32.) / 5.0;
                for (tab, label) in [
                    (PauseTab::Game, "游戏"),
                    (PauseTab::Graphics, "画面"),
                    (PauseTab::Audio, "声音"),
                    (PauseTab::Map, "地图与传送"),
                    (PauseTab::Save, "存档"),
                ] {
                    let button = egui::Button::new(label).selected(ui.pause_tab == tab);
                    let width = if tab == PauseTab::Map {
                        tab_width + 32.
                    } else {
                        tab_width
                    };
                    if u.add_sized([width, 30.0], button).clicked() && ui.pause_tab != tab {
                        ui.pause_tab = tab;
                        ui.confirm_reset_surface = false;
                        ui.confirm_hostile_spawn = false;
                    }
                }
            });
            u.separator();
            egui::ScrollArea::vertical()
                .id_salt(ui.pause_tab)
                .auto_shrink([false, false])
                .max_height(page_height)
                .show(u, |u| {
                    u.spacing_mut().slider_width = u.available_width() * 0.42;
                    match ui.pause_tab {
                        PauseTab::Game => draw_game(u, session, settings, ui),
                        PauseTab::Graphics => draw_graphics(u, settings, primary_win),
                        PauseTab::Audio => draw_audio(u, session, settings),
                        PauseTab::Map => draw_map(u, session, settings, ui),
                        PauseTab::Save => draw_save(u, session, ui),
                    }
                });
            u.separator();
            let region = if session.scene == SceneMode::Space {
                "星际飞行"
            } else {
                session
                    .world
                    .terrain
                    .column_at(
                        session.player.x.floor() as i32,
                        session.player.z.floor() as i32,
                    )
                    .biome_name
            };
            u.vertical_centered(|u| {
                u.small(format!(
                    "{} · {} · {} · 星区种子 {}",
                    session.current_system.name,
                    session.current_body.name,
                    region,
                    session.galaxy.seed
                ));
            });
            u.horizontal(|u| {
                let button_width = (u.available_width() - u.spacing().item_spacing.x) * 0.5;
                if u.add_sized([button_width, 32.0], egui::Button::new("返回游戏 (Esc)"))
                    .clicked()
                {
                    ui.modal = ActiveModal::None;
                }
                if u.add_sized([button_width, 32.0], egui::Button::new("星际导航 (G)"))
                    .clicked()
                {
                    ui.star_map_selected_sys = session.current_system.id.clone();
                    ui.star_map_selected_body = Some(session.current_body.id.clone());
                    ui.modal = ActiveModal::StarMap;
                }
            });
        });
    if ui.confirm_hostile_spawn {
        draw_hostile_spawn_confirm(ctx, settings, ui);
    }
}

fn draw_audio(u: &mut egui::Ui, session: &mut GameSession, settings: &mut GameSettings) {
    let settings = &mut settings.0;
    let audio = &mut settings.audio;
    u.horizontal(|u| {
        if u.checkbox(&mut audio.muted, "静音").changed() {
            session.save_pending = true;
        }
        if u.checkbox(&mut settings.show_sound_captions, "声音字幕")
            .on_hover_text("在右下角显示声音来源。静音时也会显示。")
            .changed()
        {
            session.save_pending = true;
        }
        u.with_layout(egui::Layout::right_to_left(egui::Align::Center), |u| {
            if u.button("恢复默认音量").clicked() {
                *audio = Default::default();
                session.save_pending = true;
            }
        });
    });
    u.separator();
    u.spacing_mut().slider_width = u.available_width() * 0.58;
    for (label, volume) in [
        ("总音量", &mut audio.master),
        ("背景音乐", &mut audio.music),
        ("环境声", &mut audio.ambience),
        ("动作与界面", &mut audio.effects),
    ] {
        let slider = u.add(egui::Slider::new(volume, 0..=100).suffix("%").text(label));
        // Mix every frame, but avoid writing the world on each drag increment.
        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
            session.save_pending = true;
        }
    }
    u.separator();
    u.horizontal(|u| {
        let enabled = !audio.muted && audio.master > 0 && audio.effects > 0;
        if u.add_enabled(enabled, egui::Button::new("试听音效"))
            .clicked()
        {
            session.sounds.push(crate::audio::Cue::Craft);
        }
        u.weak("调整即时生效，随当前星区存档保存");
    });
}

fn draw_hostile_spawn_confirm(ctx: &egui::Context, settings: &mut GameSettings, ui: &mut UiState) {
    let frame = egui::Frame::popup(&ctx.style())
        .inner_margin(16)
        .corner_radius(10)
        .stroke(egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgb(68, 86, 108),
        ));
    let modal = egui::Modal::new(egui::Id::new("confirm_hostile_spawn"))
        .frame(frame)
        .show(ctx, |u| {
            u.set_width(300.);
            u.spacing_mut().item_spacing = egui::vec2(8., 7.);
            u.label(egui::RichText::new("开启敌对生物生成？").size(17.).strong());
            u.label("默认关闭。开启后夜晚会生成僵尸并主动攻击生存模式玩家。");
            u.add_space(2.);
            u.horizontal(|u| {
                let cancel = u
                    .add_sized([142., 32.], egui::Button::new("取消"))
                    .clicked();
                let confirm = u
                    .add_sized(
                        [142., 32.],
                        egui::Button::new(
                            egui::RichText::new("确认开启").color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgb(158, 71, 50)),
                    )
                    .clicked();
                (cancel, confirm)
            })
            .inner
        });
    let (cancel, confirm) = modal.inner;
    if cancel || modal.should_close() {
        ui.confirm_hostile_spawn = false;
        return;
    }
    if confirm || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        ui.confirm_hostile_spawn = false;
        settings.spawn_hostile = true;
        ui.status_toast = Some(("已开启敌对生物生成".to_string(), 2.0));
    }
}

fn draw_game(
    u: &mut egui::Ui,
    session: &mut GameSession,
    settings: &mut GameSettings,
    ui: &mut UiState,
) {
    let on_surface = session.scene == SceneMode::Surface;
    let (hour, minute) = session.local_time();
    u.horizontal(|u| {
        u.strong("地方时");
        if on_surface {
            u.colored_label(
                egui::Color32::from_rgb(155, 224, 240),
                format!("{hour:02}:{minute:02}"),
            );
            u.weak("切换时段会同步推进星区时钟");
        } else {
            u.weak("登陆地表后可调整");
        }
    });
    u.add_enabled_ui(on_surface, |u| {
        u.horizontal(|u| {
            let width = (u.available_width() - 3.0 * u.spacing().item_spacing.x) / 4.0;
            for (label, target) in [("早晨", 7), ("中午", 12), ("傍晚", 18), ("深夜", 0)] {
                let button = egui::Button::new(format!("{label} {target:02}:00"))
                    .selected(on_surface && (hour, minute) == (target, 0));
                if u.add_sized([width, 30.0], button).clicked() {
                    session.set_local_hour(target);
                }
            }
        });
    });
    weather_menu(u, session);
    u.separator();
    u.horizontal(|u| {
        u.strong("游戏模式 (F4)");
        for mode in [GameMode::Survival, GameMode::Creative, GameMode::Spectator] {
            let button = egui::Button::new(mode.label()).selected(session.player.mode == mode);
            if u.add_sized([64.0, 24.0], button).clicked() {
                session.player.set_mode(mode);
                ui.status_toast = Some((format!("模式已切换：{}", mode.label()), 1.8));
            }
        }
    });
    u.horizontal(|u| {
        if u.checkbox(&mut settings.auto_jump, "自动跳跃")
            .on_hover_text("步行或奔跑时自动跳上前方一格高的台阶。蹲下和卧倒时暂停自动跳跃。")
            .changed()
        {
            session.save_pending = true;
        }
        u.weak("双击 W 奔跑或加速游泳 · Shift 蹲下 · Ctrl 卧倒");
    });
    u.horizontal(|u| {
        if u.checkbox(&mut settings.keep_inventory, "死亡不掉落")
            .on_hover_text("生存模式阵亡后保留快捷栏、背包和已穿戴的护甲。")
            .changed()
        {
            session.save_pending = true;
        }
        u.checkbox(&mut settings.spawn_passive, "中立生物生成");
        let mut hostile = settings.spawn_hostile;
        if u.checkbox(&mut hostile, "敌对生物生成")
            .on_hover_text("默认关闭。开启前需要确认；开启后夜晚会生成僵尸并主动攻击生存模式玩家。")
            .changed()
        {
            if hostile {
                ui.confirm_hostile_spawn = true;
            } else {
                settings.spawn_hostile = false;
                ui.confirm_hostile_spawn = false;
            }
        }
    });
    u.separator();
    u.horizontal(|u| {
        u.strong("视角 (F5)");
        if u.button(session.perspective.label()).clicked() {
            session.perspective = session.perspective.next();
        }
    });
    u.add(
        egui::Slider::new(&mut settings.fov_deg, 50.0..=110.0)
            .step_by(1.0)
            .suffix("°")
            .text("视野 FOV"),
    );
    let mut sen_pct = ((settings.mouse_sensitivity / 0.0022) * 100.0).round() as i32;
    if u.add(
        egui::Slider::new(&mut sen_pct, 30..=200)
            .step_by(5.0)
            .suffix("%")
            .text("鼠标灵敏度"),
    )
    .changed()
    {
        settings.mouse_sensitivity = (sen_pct as f32 / 100.0) * 0.0022;
    }
    u.add_space(4.0);
    u.small(
        "WASD 移动 · 空格 跳跃/上浮 · 左键 挖掘 · 右键 放置/使用\n\
         E 物品栏 · Q 丢 1 个 · G 星图 · Z 大地图 · M 小地图 · N 推进半个太阳日 · F3 调试",
    );
}

fn weather_menu(u: &mut egui::Ui, session: &mut GameSession) {
    use crate::weather::{CloudKind, WeatherMode};
    let air = session.current_body.config.atmosphere;
    let available = air.has_atmosphere && air.has_clouds && air.cloud_cover > 0.;
    u.horizontal(|u| {
        u.strong("天气");
        if !available {
            u.weak("此天体没有云层和降水");
        }
        u.add_enabled_ui(
            available || session.weather_mode != WeatherMode::Auto,
            |u| {
                let mode = &mut session.weather_mode;
                egui::ComboBox::from_id_salt("weather_mode")
                    .width(109.)
                    .height(325.)
                    .selected_text(mode.label())
                    .show_ui(u, |u| {
                        u.selectable_value(mode, WeatherMode::Auto, "自动天气");
                        u.selectable_value(mode, WeatherMode::Clear, "晴空");
                        u.selectable_value(mode, WeatherMode::Snow, "降雪 · 雨层云");
                        u.separator();
                        for kind in CloudKind::ALL {
                            u.selectable_value(
                                mode,
                                WeatherMode::Cloud(kind),
                                format!("{}　{}", kind.name(), kind.description()),
                            );
                        }
                    })
                    .response
                    .on_hover_text("手动选择只在本次运行生效，地面积雪会保存在存档中。选择自动天气可恢复自然变化。");
                if available {
                    match mode {
                        WeatherMode::Cloud(kind) => {
                            u.weak(kind.description());
                        }
                        WeatherMode::Auto => {
                            u.weak("随时间、地区和气候变化");
                        }
                        WeatherMode::Snow => {
                            u.weak("积雪会随世界保存");
                        }
                        WeatherMode::Clear => {
                            u.weak("本次运行有效");
                        }
                    }
                }
            },
        );
    });
}

fn draw_graphics(u: &mut egui::Ui, settings: &mut GameSettings, primary_win: Option<&mut Window>) {
    u.horizontal(|u| {
        u.strong("画质");
        for (level, label) in [
            (GraphicsQuality::Low, "低 · 流畅"),
            (GraphicsQuality::Medium, "中 · 均衡"),
            (GraphicsQuality::High, "高 · 精细"),
        ] {
            if u.selectable_label(settings.quality == level, label)
                .clicked()
            {
                settings.apply_quality(level);
            }
        }
    });
    let clouds = crate::clouds::quality(settings.quality);
    u.weak(format!(
        "体积云随画质调整，近景分辨率 {}%，每条视线最多采样 {} 次。",
        clouds.resolution_percent, clouds.steps
    ));
    u.add(
        egui::Slider::new(&mut settings.distant_distance, 12..=64)
            .step_by(4.0)
            .suffix(" 区块")
            .text("远景距离"),
    );
    u.add(
        egui::Slider::new(&mut settings.render_distance, 2..=12)
            .suffix(" 区块")
            .text("完整区块距离"),
    );
    u.weak(format!(
        "远景约 {} 格。想看得更远，优先调整远景距离。",
        settings.distant_distance * CHUNK
    ));
    u.add(
        egui::Slider::new(&mut settings.render_scale, 50..=100)
            .step_by(5.0)
            .suffix("%")
            .text("3D 渲染比例"),
    )
    .on_hover_text("降低比例可减轻显卡负担，菜单和文字仍按窗口分辨率显示。");
    u.horizontal(|u| {
        u.label("帧率上限");
        for (fps, label) in [(0, "默认"), (30, "30"), (45, "45"), (60, "60")] {
            u.selectable_value(&mut settings.max_fps, fps, label);
        }
    });
    u.horizontal(|u| {
        u.checkbox(&mut settings.sun_shadows, "太阳投影")
            .on_hover_text("控制方块投影和随风移动的云影。关闭后仍能看到体积云。");
        u.checkbox(&mut settings.smooth_lighting, "平滑光照");
        u.checkbox(&mut settings.dynamic_lights, "动态光源")
            .on_hover_text("手持或掉落的火把、岩浆桶和发光方块会照亮周围。已放置的光源始终有效。");
    });
    u.separator();
    let mut bright_pct = (settings.brightness * 100.0).round() as i32;
    if u.add(
        egui::Slider::new(&mut bright_pct, 40..=160)
            .step_by(5.0)
            .suffix("%")
            .text("画面亮度"),
    )
    .changed()
    {
        settings.brightness = bright_pct as f32 / 100.0;
    }
    u.horizontal(|u| {
        if let Some(win) = primary_win {
            let mut fullscreen = !matches!(win.mode, WindowMode::Windowed);
            if u.checkbox(&mut fullscreen, "全屏显示").changed() {
                win.mode = if fullscreen {
                    WindowMode::BorderlessFullscreen(MonitorSelection::Current)
                } else {
                    WindowMode::Windowed
                };
            }
        }
        u.checkbox(&mut settings.show_f3, "调试信息 (F3)");
    });
}

fn draw_map(
    u: &mut egui::Ui,
    session: &mut GameSession,
    settings: &mut GameSettings,
    ui: &mut UiState,
) {
    let in_space = session.scene == SceneMode::Space;
    // Available grouped biomes for two-level teleportation on current planet
    let region_groups = session.world.available_regions();
    if !region_groups.is_empty() {
        if ui.selected_biome_group >= region_groups.len() {
            ui.selected_biome_group = 0;
        }
        let cur_labels = region_groups[ui.selected_biome_group].labels;
        if !cur_labels.is_empty() && !cur_labels.iter().any(|&r| r == ui.selected_biome_teleport) {
            ui.selected_biome_teleport = cur_labels[0].to_string();
        }
    }
    u.strong("地貌传送");
    u.add_enabled_ui(!in_space && !region_groups.is_empty(), |u| {
        if u.checkbox(
            &mut settings.avoid_visited_regions,
            "跳过本星球已去过的区域",
        )
        .on_hover_text(
            "仍然传送到所选地貌。探索或传送去过的区域都会跳过，全部去过后自动开始新一轮。",
        )
        .changed()
        {
            session.save_pending = true;
        }
        if region_groups.len() > 1 {
            u.horizontal(|u| {
                u.label("地貌分类");
                for (idx, grp) in region_groups.iter().enumerate() {
                    if u.selectable_label(ui.selected_biome_group == idx, grp.group)
                        .clicked()
                    {
                        ui.selected_biome_group = idx;
                        if let Some(&first) = grp.labels.first() {
                            ui.selected_biome_teleport = first.to_string();
                        }
                    }
                }
            });
            u.add_space(4.0);
        }
        let active_labels: &[&str] = region_groups
            .get(ui.selected_biome_group)
            .map(|g| g.labels)
            .unwrap_or(&[]);
        u.horizontal(|u| {
            u.label("目标地貌");
            egui::ComboBox::from_id_salt("biome_teleport_combo")
                .width(205.0)
                .selected_text(&ui.selected_biome_teleport)
                .show_ui(u, |u| {
                    for &r in active_labels {
                        u.selectable_value(&mut ui.selected_biome_teleport, r.to_string(), r);
                    }
                });
            if u.button("传送").clicked() {
                let target = ui.selected_biome_teleport.clone();
                if let Some(landing) = session.world.teleport_to_region(
                    session.player.x,
                    session.player.z,
                    &target,
                    settings.avoid_visited_regions,
                ) {
                    let (lx, ly, lz) = landing.position;
                    session.player.x = lx;
                    session.player.y = ly;
                    session.player.z = lz;
                    session.player.vx = 0.0;
                    session.player.vy = 0.0;
                    session.player.vz = 0.0;
                    session.player.air = session.player.air_max;
                    session.player.eye_in_water = false;
                    session.player.eye_in_lava = false;
                    session.player.mounted_boat = None;
                    session.save_pending = true;
                    ui.modal = ActiveModal::None;
                    let round = if landing.new_round {
                        "新一轮 · "
                    } else {
                        ""
                    };
                    ui.status_toast = Some((
                        format!("{round}已传送至 {target}（距离 {} 格）", landing.distance),
                        2.5,
                    ));
                } else {
                    ui.status_toast = Some((format!("当前星球未找到其他「{target}」地貌"), 2.2));
                }
            }
        });
    });
    u.separator();
    u.strong("小地图");
    u.horizontal(|u| {
        u.add_enabled(
            !in_space,
            egui::Checkbox::new(&mut settings.show_minimap, "显示小地图 (M)"),
        );
        u.checkbox(&mut settings.show_map_markers, "生物/掉落物标记");
    });
    u.horizontal(|u| {
        u.label("小地图缩放");
        for zoom in 1..=3 {
            u.selectable_value(&mut settings.minimap_zoom, zoom, format!("{zoom}×"));
        }
        u.checkbox(&mut settings.show_minimap_coords, "显示坐标");
    });
    let mut size = settings.minimap_size as i32;
    if u.add(
        egui::Slider::new(
            &mut size,
            voxorb_core::voyage::MINIMAP_SIZE_MIN as i32
                ..=voxorb_core::voyage::MINIMAP_SIZE_MAX as i32,
        )
        .step_by(4.0)
        .suffix(" px")
        .text("小地图尺寸"),
    )
    .changed()
    {
        settings.minimap_size = size as u16;
    }
}

fn draw_save(u: &mut egui::Ui, session: &mut GameSession, ui: &mut UiState) {
    let in_space = session.scene == SceneMode::Space;
    u.strong("当前存档");
    let file_name = session
        .save_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    u.add(egui::Label::new(file_name.as_ref()).truncate())
        .on_hover_text(session.save_path.display().to_string());
    if u.add_sized([u.available_width(), 28.0], egui::Button::new("立即保存"))
        .clicked()
    {
        session.manual_save = true;
        ui.confirm_reset_surface = false;
    }
    u.separator();
    draw_surface_history(u, session, ui);
    u.separator();
    u.strong("重置地表");
    u.label("会清除本星球的地表改动和探索记录，保留背包和其他星球进度。");
    let reset_text = if ui.confirm_reset_surface {
        "再点一次清除本星球的地表改动"
    } else {
        "重置当前地表"
    };
    let reset_btn = egui::Button::new(reset_text).fill(egui::Color32::from_rgb(155, 62, 52));
    if u.add_enabled_ui(!in_space, |u| {
        u.add_sized([u.available_width(), 28.0], reset_btn)
    })
    .inner
    .clicked()
    {
        if !ui.confirm_reset_surface {
            ui.confirm_reset_surface = true;
        } else {
            ui.confirm_reset_surface = false;
            session.reset_current_surface();
            ui.modal = ActiveModal::None;
            ui.status_toast = Some(("已重置当前行星地表".to_string(), 2.0));
        }
    }
}

fn draw_surface_history(u: &mut egui::Ui, session: &mut GameSession, ui: &mut UiState) {
    u.strong("历史地表");
    let current = VoyageStore::surface_key(&session.current_system.id, &session.current_body.id);
    let mut archives = Vec::new();
    if let Some(gs) = session.store.galaxies.get(&session.galaxy.seed.to_string()) {
        for key in gs.surfaces.keys() {
            if session.scene == SceneMode::Surface && *key == current {
                continue;
            }
            let Some((system_id, body_id)) = key.split_once('/') else {
                continue;
            };
            let Some(system) = session.galaxy.get_system(system_id) else {
                continue;
            };
            if let Some(body) = system.find_body(body_id) {
                let label = format!(
                    "{} · {} ({})",
                    system.name,
                    body.name,
                    body.config.planet_type.label()
                );
                archives.push((key, label));
            }
        }
    }
    if archives.is_empty() {
        u.weak("暂无其他已保存的地表");
        return;
    }
    archives.sort_by(|a, b| a.1.cmp(&b.1));
    let selected = archives
        .iter()
        .find(|(key, _)| **key == ui.selected_archive_surface)
        .unwrap_or(&archives[0]);
    ui.selected_archive_surface.clone_from(selected.0);
    let enter = u
        .horizontal(|u| {
            egui::ComboBox::from_id_salt("archive_surface_combo")
                .width(u.available_width() - 76.0)
                .selected_text(&selected.1)
                .show_ui(u, |u| {
                    for (key, label) in &archives {
                        u.selectable_value(&mut ui.selected_archive_surface, (*key).clone(), label);
                    }
                });
            u.add_sized([64.0, 24.0], egui::Button::new("进入"))
                .clicked()
        })
        .inner;
    if enter {
        let Some((system_id, body_id)) = ui.selected_archive_surface.split_once('/') else {
            return;
        };
        let Some(system) = session.galaxy.get_system(system_id) else {
            return;
        };
        if let Some(body) = system.find_body(body_id).cloned() {
            ui.status_toast = Some((format!("已切换至历史地表：{}", body.name), 2.2));
            session.land_on_body(system, body);
            ui.modal = ActiveModal::None;
        }
    }
}
