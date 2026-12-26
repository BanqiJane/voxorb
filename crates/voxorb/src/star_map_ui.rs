//! Star Map, Orbit Diagram, and Space Flight HUD:
//! - Infinite 3D Galactic Sector Map with pan/rotate/zoom, galactic plane grid, dashed routes, and label avoidance
//! - True-scale interactive 2D Star System Orbit Diagram with habitable zone annulus, moon resolution, zoom/pan/follow, and dynamic scale bar
//! - Space Flight HUD with 3D screen-projected waypoint bearing reticle / off-screen directional arrow

use crate::state::{ActiveModal, GameSession, GameSettings, SceneMode, UiState};
use bevy::prelude::*;
use bevy_egui::egui;
use std::ops::Sub;
use voxorb_core::eclipse::Vec3d;
use voxorb_core::galaxy::{CelestialBody, StarSystem};
use voxorb_core::orbit_diagram::{
    clamp_orbit_center, compute_body_diameters, compute_focus_view, compute_orbit_scale_bar,
    create_orbit_diagram_layout, is_moon_resolved, orbit_base_scale, world_to_screen,
    zoom_orbit_view_at, OrbitViewState, ORBIT_MIN_ZOOM,
};
use voxorb_core::orbits::{
    is_tidally_locked, orbit_angle, orbit_period, rotation_period, solar_day_period,
};
use voxorb_core::planets::{AtmosphereTier, PlanetType};
use voxorb_core::space_navigation::{
    space_planet_position, space_system_position, SPACE_UNITS_PER_LY,
};

fn planet_ui_color(ty: PlanetType) -> egui::Color32 {
    match ty {
        PlanetType::Life => egui::Color32::from_rgb(155, 218, 156),
        PlanetType::Mineral => egui::Color32::from_rgb(181, 190, 207),
        PlanetType::Ocean => egui::Color32::from_rgb(118, 186, 250),
        PlanetType::Desert => egui::Color32::from_rgb(228, 181, 120),
        PlanetType::Ice => egui::Color32::from_rgb(188, 236, 248),
        PlanetType::Scorched => egui::Color32::from_rgb(240, 122, 78),
    }
}

fn period_label(seconds: f64) -> String {
    let dur = seconds.round().max(0.0) as u64;
    let h = dur / 3600;
    let m = (dur % 3600) / 60;
    let s = dur % 60;
    if h > 0 {
        if m > 0 {
            format!("{h} 小时 {m} 分钟")
        } else {
            format!("{h} 小时")
        }
    } else if m > 0 {
        if s > 0 {
            format!("{m} 分钟 {s} 秒")
        } else {
            format!("{m} 分钟")
        }
    } else {
        format!("{dur} 秒")
    }
}

fn atmosphere_fact(body: &CelestialBody) -> String {
    let a = &body.config.atmosphere;
    if !a.has_atmosphere {
        return "无大气（真空）".to_string();
    }
    match a.tier {
        AtmosphereTier::Thin => format!("稀薄大气 · 密度 {:.2}", a.density),
        AtmosphereTier::Variable => {
            format!(
                "稀薄至厚实大气 · 厚度 {:.2}× · 密度 {:.2}",
                a.thickness, a.density
            )
        }
        AtmosphereTier::None => "无大气（真空）".to_string(),
        _ => "有大气与云层".to_string(),
    }
}

fn format_space_distance(dist_units: f64) -> String {
    if dist_units >= SPACE_UNITS_PER_LY * 0.5 {
        format!("{:.2} 光年", dist_units / SPACE_UNITS_PER_LY)
    } else {
        format!("{} 航行单位", dist_units.round() as i64)
    }
}

fn draw_dashed_line(
    p: &egui::Painter,
    a: egui::Pos2,
    b: egui::Pos2,
    dash: f32,
    gap: f32,
    stroke: egui::Stroke,
) {
    let diff = b - a;
    let len = diff.length();
    if len < 1.0 {
        return;
    }
    let dir = diff / len;
    let mut t = 0.0_f32;
    while t < len {
        let t1 = (t + dash).min(len);
        p.line_segment([a + dir * t, a + dir * t1], stroke);
        t += dash + gap;
    }
}

fn draw_dashed_circle(
    p: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    segments: usize,
    stroke: egui::Stroke,
) {
    if radius < 1.5 {
        return;
    }
    for i in (0..segments).step_by(2) {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        p.line_segment(
            [
                center + egui::vec2(a0.cos() * radius, a0.sin() * radius),
                center + egui::vec2(a1.cos() * radius, a1.sin() * radius),
            ],
            stroke,
        );
    }
}

// ============================================================
// Space Flight HUD + 3D Screen-Projected Waypoint Bearing Indicator
// ============================================================

pub fn draw_space_hud(ctx: &egui::Context, session: &mut GameSession, settings: &GameSettings) {
    let eye_y = session.player.y as f64 + voxorb_core::planet_frame::SURFACE_EYE;
    let high_atmo_surface = session.scene == SceneMode::Surface && eye_y >= 240.0;
    if session.scene != SceneMode::Space && !high_atmo_surface {
        return;
    }

    if high_atmo_surface {
        let loc = if session.current_body.config.atmosphere.has_atmosphere {
            format!("{} · 高层大气", session.current_body.name)
        } else {
            format!("{} · 近地轨道", session.current_body.name)
        };
        let alt = (session.player.y - voxorb_core::planet_frame::SURFACE_DATUM as f32)
            .max(0.0)
            .round() as i32;
        egui::Area::new(egui::Id::new("high_atmo_top_hud"))
            .anchor(egui::Align2::LEFT_TOP, [14.0, 12.0])
            .show(ctx, |u| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(8, 14, 26, 155))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(110, 175, 220, 85),
                    ))
                    .inner_margin(8.0)
                    .corner_radius(8.0)
                    .show(u, |u| {
                        u.horizontal(|u| {
                            u.colored_label(
                                egui::Color32::from_rgb(135, 224, 245),
                                egui::RichText::new(loc).strong().size(14.0),
                            );
                            u.separator();
                            u.colored_label(
                                egui::Color32::from_rgb(215, 234, 248),
                                format!("海拔 {alt} m · 空格继续升空入轨 · Shift/俯冲降落"),
                            );
                        });
                    });
            });
        return;
    }

    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("space_hud_bearing"),
    ));

    // Resolve active waypoint 3D world position and label
    let wp_info: Option<(String, Vec3d)> = session.waypoint.clone().and_then(|wp| {
        let sys = session.galaxy.get_system(&wp.system_id)?;
        if !wp.planet_id.is_empty() {
            if let Some(body) = sys.find_body(&wp.planet_id) {
                let pos = space_planet_position(&sys, body, session.simulation_seconds);
                return Some((format!("{} · {}", sys.name, body.name), pos));
            }
        }
        Some((sys.name.clone(), space_system_position(&sys)))
    });

    // Top-left Space Telemetry Card (matching web SpaceHUD)
    let loc_text = if session.space.in_local_system {
        format!("{} · 太空", session.current_system.name)
    } else {
        "星际空间".to_string()
    };
    let spd = session.space.speed;
    let speed_text = if spd < 10.0 {
        format!("{:.1} 航行单位/秒", spd)
    } else {
        format!("{} 航行单位/秒", spd.round() as i64)
    };

    egui::Area::new(egui::Id::new("space_top_hud"))
        .anchor(egui::Align2::LEFT_TOP, [14.0, 12.0])
        .show(ctx, |u| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgba_unmultiplied(8, 14, 26, 185))
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(110, 175, 220, 90),
                ))
                .inner_margin(10.0)
                .corner_radius(8.0)
                .show(u, |u| {
                    u.horizontal(|u| {
                        u.colored_label(
                            egui::Color32::from_rgb(130, 224, 245),
                            egui::RichText::new(loc_text).strong().size(15.0),
                        );
                        u.separator();
                        u.colored_label(egui::Color32::from_rgb(220, 236, 250), speed_text);
                    });
                    if let Some(rate) = session.space.observation_rate {
                        let system = &session.current_system;
                        let body = &session.current_body;
                        u.colored_label(egui::Color32::from_rgb(155,185,210),
                            format!("{} · 自转 {:.0} 秒 · 公转 {:.0} 秒 · T 观测 {}× · 移动恢复自由飞行",
                                body.name, rotation_period(system,body), orbit_period(system,body), rate));
                    } else if let Some(warn) = &session.space.warning {
                        u.colored_label(egui::Color32::from_rgb(255, 130, 95), format!("⚠ {warn}"));
                    } else {
                        u.colored_label(
                            egui::Color32::from_rgb(155, 185, 210),
                            format!(
                                "最近天体: {} ({}) · 飞近行星进入大气层 · R 加速 · G 星际导航",
                                session.space.nearest_body_name,
                                format_space_distance(session.space.nearest_clearance)
                            ),
                        );
                    }
                });
        });

    // Top-right Target Waypoint Card + 3D Screen-Projected Bearing Reticle
    if let Some((target_label, target_pos)) = wp_info {
        let dist_units = target_pos.sub(session.space.pos).length();
        let dist_text = format_space_distance(dist_units);

        egui::Area::new(egui::Id::new("space_target_card"))
            .anchor(egui::Align2::RIGHT_TOP, [-14.0, 12.0])
            .show(ctx, |u| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 30, 190))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(248, 203, 126, 130),
                    ))
                    .inner_margin(10.0)
                    .corner_radius(8.0)
                    .show(u, |u| {
                        u.colored_label(
                            egui::Color32::from_rgb(248, 203, 126),
                            egui::RichText::new(format!("航点：{target_label}")).strong(),
                        );
                        u.colored_label(
                            egui::Color32::from_rgb(220, 235, 245),
                            format!("距离：{dist_text}"),
                        );
                    });
            });

        // Project waypoint into camera space (exact port of SpaceFlight::bearing)
        let rel = target_pos.sub(session.space.pos);
        let rel_f = Vec3::new(rel.x as f32, rel.y as f32, rel.z as f32);
        let cam_rot = Quat::from_euler(
            EulerRot::YXZ,
            session.space.yaw as f32,
            session.space.pitch as f32,
            0.0,
        );
        let view = cam_rot.inverse() * rel_f;
        let aspect = (screen.width() / screen.height().max(1.0)).max(0.1);
        let half_tan = (settings.fov_deg.to_radians() * 0.5).tan().max(1e-4);
        let depth = (view.z.abs() * half_tan).max(1e-5);
        let mut bx = view.x / (depth * aspect);
        let mut by = view.y / depth;
        let behind = view.z >= 0.0;
        if behind && (bx.abs() + by.abs()) < 0.05 {
            by = -1.0;
        }
        let extent = bx.abs().max(by.abs());
        let offscreen = behind || extent >= 0.94;
        if offscreen && extent > 1e-5 {
            bx /= extent;
            by /= extent;
        }

        let px = screen.center().x + bx * screen.width() * 0.44;
        let py = screen.center().y - by * screen.height() * 0.42;
        let pos = egui::pos2(px, py);
        let accent = egui::Color32::from_rgb(248, 203, 126);

        if offscreen {
            // Directional arrow pointing toward off-screen target
            let angle = (-by).atan2(bx);
            let dir = egui::vec2(angle.cos(), angle.sin());
            let perp = egui::vec2(-dir.y, dir.x);
            let tip = pos + dir * 13.0;
            let left = pos - dir * 7.0 + perp * 8.0;
            let right = pos - dir * 7.0 - perp * 8.0;
            painter.add(egui::Shape::convex_polygon(
                vec![tip, left, right],
                egui::Color32::from_rgba_unmultiplied(248, 203, 126, 210),
                egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
            ));
            painter.text(
                pos - dir * 16.0,
                egui::Align2::CENTER_CENTER,
                format!("{target_label}\n{dist_text}"),
                egui::FontId::proportional(11.0),
                accent,
            );
        } else {
            // On-screen diamond targeting bracket
            let r = 11.0_f32;
            let pts = [
                pos + egui::vec2(0.0, -r),
                pos + egui::vec2(r, 0.0),
                pos + egui::vec2(0.0, r),
                pos + egui::vec2(-r, 0.0),
                pos + egui::vec2(0.0, -r),
            ];
            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], egui::Stroke::new(1.6_f32, accent));
            }
            painter.text(
                pos + egui::vec2(0.0, 15.0),
                egui::Align2::CENTER_TOP,
                format!("{target_label} · {dist_text}"),
                egui::FontId::proportional(11.5),
                accent,
            );
        }
    }
}

// ============================================================
// Full Web-Style Interstellar Navigation Modal (3D Sector + 2D Orbit Diagram)
// ============================================================

pub fn draw_star_map_modal(ctx: &egui::Context, session: &mut GameSession, ui: &mut UiState) {
    let mut action_land: Option<(StarSystem, CelestialBody)> = None;
    let mut action_warp: Option<(StarSystem, CelestialBody)> = None;
    let mut action_waypoint: Option<(Option<String>, Option<String>, String)> = None;
    let mut close_now = false;

    let pilot_ly = if session.scene == SceneMode::Space {
        [
            session.space.pos.x / SPACE_UNITS_PER_LY,
            session.space.pos.y / SPACE_UNITS_PER_LY,
            session.space.pos.z / SPACE_UNITS_PER_LY,
        ]
    } else {
        [
            session.current_system.x,
            session.current_system.y,
            session.current_system.z,
        ]
    };

    let current_loc_label = if session.scene == SceneMode::Space {
        if session.space.in_local_system {
            format!("当前位置：{} · 太空", session.current_system.name)
        } else {
            format!(
                "当前位置：星际空间 ({:.1}, {:.1}, {:.1} 光年)",
                pilot_ly[0], pilot_ly[1], pilot_ly[2]
            )
        }
    } else {
        format!(
            "当前位置：{} / {}",
            session.current_system.name, session.current_body.name
        )
    };

    // Query nearby systems around the 3D star map focus point (infinite galaxy!)
    let query_radius = ((ui.star_map_distance as f64) * 1.45).clamp(24.0, 260.0);
    let visible_systems: Vec<StarSystem> = session.galaxy.systems_near(
        ui.star_map_focus[0],
        ui.star_map_focus[1],
        ui.star_map_focus[2],
        query_radius,
        220,
    );

    // Ensure selected system exists
    let selected_sys = session
        .galaxy
        .get_system(&ui.star_map_selected_sys)
        .unwrap_or_else(|| session.current_system.clone());

    if ui.star_map_orbit_sys != selected_sys.id {
        ui.star_map_orbit_sys = selected_sys.id.clone();
        ui.star_map_orbit_view = OrbitViewState::reset();
    }

    let screen = ctx.screen_rect();
    let win_w = (screen.width() - 48.0).clamp(840.0, 1180.0);

    egui::Window::new("星际导航 · 银河三维星区与恒星系轨道图")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .min_width(win_w)
        .show(ctx, |u| {
            // Header strip
            u.horizontal(|u| {
                u.colored_label(
                    egui::Color32::from_rgb(155, 224, 240),
                    egui::RichText::new(&current_loc_label).strong(),
                );
                u.separator();
                u.label(format!("当前星区可见 {} 个恒星系", visible_systems.len()));
                u.with_layout(egui::Layout::right_to_left(egui::Align::Center), |u| {
                    if u.button("关闭 (G/Esc)").clicked() {
                        close_now = true;
                    }
                    if session.scene == SceneMode::Surface && u.button("升空至轨道").clicked()
                    {
                        session.launch_to_space();
                        close_now = true;
                    }
                    if u.button("回到当前位置").clicked() {
                        ui.star_map_focus = pilot_ly;
                        ui.star_map_distance = 48.0;
                        ui.star_map_selected_sys = session.current_system.id.clone();
                        ui.star_map_selected_body = Some(session.current_body.id.clone());
                        ui.star_map_orbit_view = OrbitViewState::reset();
                    }
                });
            });
            u.separator();

            let left_w = (win_w * 0.49).max(400.0);
            let right_w = (win_w - left_w - 22.0).max(390.0);

            u.horizontal_top(|u| {
                // ======================================================
                // LEFT PANE: 3D Galactic Sector Map
                // ======================================================
                u.vertical(|u| {
                    u.set_width(left_w);
                    u.horizontal(|u| {
                        u.strong("三维银河星区");
                        u.label(
                            egui::RichText::new("左键旋转 · 右键平移 · 滚轮缩放 · 点击选星系")
                                .small()
                                .color(egui::Color32::from_rgb(150, 170, 195)),
                        );
                    });

                    let plot_h = 370.0_f32;
                    let (rect, resp) = u.allocate_exact_size(
                        egui::vec2(left_w, plot_h),
                        egui::Sense::click_and_drag(),
                    );

                    // Left drag = orbit rotate, Right/Middle drag = pan focus in galactic plane
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        let d = resp.drag_delta();
                        ui.star_map_yaw -= d.x * 0.0085;
                        ui.star_map_pitch = (ui.star_map_pitch + d.y * 0.0085).clamp(-1.38, 1.38);
                    } else if resp.dragged_by(egui::PointerButton::Secondary)
                        || resp.dragged_by(egui::PointerButton::Middle)
                    {
                        let d = resp.drag_delta();
                        let pan_scale = ui.star_map_distance as f64 * 0.0024;
                        let (sy, cy) = (ui.star_map_yaw as f64).sin_cos();
                        // Right vector = (cy, 0, -sy), Forward on plane = (-sy, 0, -cy)
                        ui.star_map_focus[0] += (-d.x as f64 * cy + d.y as f64 * sy) * pan_scale;
                        ui.star_map_focus[2] += (d.x as f64 * sy + d.y as f64 * cy) * pan_scale;
                    }

                    if resp.hovered() {
                        let scroll = u.input(|i| i.smooth_scroll_delta.y);
                        if scroll.abs() > 0.1 {
                            ui.star_map_distance =
                                (ui.star_map_distance * (-scroll * 0.0018).exp()).clamp(9.0, 190.0);
                        }
                    }

                    let p = u.painter_at(rect);
                    p.rect_filled(rect, 6.0, egui::Color32::from_rgb(5, 9, 18));
                    p.rect_stroke(
                        rect,
                        6.0,
                        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(42, 68, 96)),
                        egui::StrokeKind::Inside,
                    );

                    // 3D Camera projection around star_map_focus
                    let fov_rad = 48.0_f32.to_radians();
                    let focal = (rect.height() * 0.5) / (fov_rad * 0.5).tan();
                    let (sy, cy) = ui.star_map_yaw.sin_cos();
                    let (sp, cp) = ui.star_map_pitch.sin_cos();
                    let cam_dist = ui.star_map_distance;
                    // Camera position relative to focus
                    let cam_rel = Vec3::new(cam_dist * cp * sy, cam_dist * sp, cam_dist * cp * cy);
                    let fwd = (-cam_rel).normalize();
                    let right = fwd.cross(Vec3::Y).normalize_or_zero();
                    let up = right.cross(fwd);

                    let project_ly = |wx: f64, wy: f64, wz: f64| -> Option<(egui::Pos2, f32)> {
                        let rel = Vec3::new(
                            (wx - ui.star_map_focus[0]) as f32,
                            (wy - ui.star_map_focus[1]) as f32,
                            (wz - ui.star_map_focus[2]) as f32,
                        ) - cam_rel;
                        let vz = rel.dot(fwd);
                        if vz <= 0.5 {
                            return None;
                        }
                        let vx = rel.dot(right);
                        let vy = rel.dot(up);
                        let sx = rect.center().x + (vx / vz) * focal;
                        let sy_p = rect.center().y - (vy / vz) * focal;
                        Some((egui::pos2(sx, sy_p), vz))
                    };

                    // Galactic plane reference grid (Y = focus_y snapped to 10 ly)
                    let gx0 = (ui.star_map_focus[0] / 10.0).round() * 10.0;
                    let gz0 = (ui.star_map_focus[2] / 10.0).round() * 10.0;
                    let gy0 = ui.star_map_focus[1];
                    let grid_col = egui::Color32::from_rgba_unmultiplied(44, 78, 108, 65);
                    let axis_col = egui::Color32::from_rgba_unmultiplied(70, 122, 158, 105);
                    for i in -6..=6 {
                        let off = i as f64 * 10.0;
                        let col = if i == 0 { axis_col } else { grid_col };
                        if let (Some((a, _)), Some((b, _))) = (
                            project_ly(gx0 - 60.0, gy0, gz0 + off),
                            project_ly(gx0 + 60.0, gy0, gz0 + off),
                        ) {
                            p.line_segment([a, b], egui::Stroke::new(1.0_f32, col));
                        }
                        if let (Some((a, _)), Some((b, _))) = (
                            project_ly(gx0 + off, gy0, gz0 - 60.0),
                            project_ly(gx0 + off, gy0, gz0 + 60.0),
                        ) {
                            p.line_segment([a, b], egui::Stroke::new(1.0_f32, col));
                        }
                    }

                    // Dashed route lines: pilot -> selected (cyan), pilot -> waypoint (amber)
                    if let Some((pilot_p, _)) = project_ly(pilot_ly[0], pilot_ly[1], pilot_ly[2]) {
                        if let Some(wp) = &session.waypoint {
                            if let Some(wp_sys) = session.galaxy.get_system(&wp.system_id) {
                                if let Some((wp_p, _)) = project_ly(wp_sys.x, wp_sys.y, wp_sys.z) {
                                    draw_dashed_line(
                                        &p,
                                        pilot_p,
                                        wp_p,
                                        6.0,
                                        4.5,
                                        egui::Stroke::new(
                                            1.6_f32,
                                            egui::Color32::from_rgba_unmultiplied(
                                                248, 203, 126, 205,
                                            ),
                                        ),
                                    );
                                }
                            }
                        }
                        if selected_sys.id != session.current_system.id {
                            if let Some((sel_p, _)) =
                                project_ly(selected_sys.x, selected_sys.y, selected_sys.z)
                            {
                                draw_dashed_line(
                                    &p,
                                    pilot_p,
                                    sel_p,
                                    5.0,
                                    4.0,
                                    egui::Stroke::new(
                                        1.5_f32,
                                        egui::Color32::from_rgba_unmultiplied(131, 229, 232, 200),
                                    ),
                                );
                            }
                        }
                    }

                    // Project all visible star systems and sort back-to-front
                    let mut proj_stars: Vec<(&StarSystem, egui::Pos2, f32, u8)> = Vec::new();
                    for sys in &visible_systems {
                        if let Some((pos, depth)) = project_ly(sys.x, sys.y, sys.z) {
                            if !rect.expand(16.0).contains(pos) {
                                continue;
                            }
                            let is_sel = sys.id == selected_sys.id;
                            let is_wp = session
                                .waypoint
                                .as_ref()
                                .map(|w| w.system_id == sys.id)
                                .unwrap_or(false);
                            let is_cur = sys.id == session.current_system.id;
                            let prio = if is_sel {
                                0
                            } else if is_wp {
                                1
                            } else if is_cur {
                                2
                            } else {
                                3
                            };
                            proj_stars.push((sys, pos, depth, prio));
                        }
                    }
                    proj_stars.sort_by(|a, b| b.2.total_cmp(&a.2));

                    let click_pos = if resp.clicked() {
                        u.ctx().pointer_interact_pos()
                    } else {
                        None
                    };
                    let mut clicked_sys: Option<(String, Option<String>)> = None;
                    let mut best_click_d = 16.0_f32;

                    for &(sys, pos, depth, _) in &proj_stars {
                        let sc = sys.star.color;
                        let col = egui::Color32::from_rgb(sc[0], sc[1], sc[2]);
                        let halo = egui::Color32::from_rgba_unmultiplied(sc[0], sc[1], sc[2], 55);
                        let is_sel = sys.id == selected_sys.id;
                        let is_cur = sys.id == session.current_system.id;
                        let is_wp = session
                            .waypoint
                            .as_ref()
                            .map(|w| w.system_id == sys.id)
                            .unwrap_or(false);

                        let base_r = (210.0 / depth.max(12.0)).clamp(2.4, 6.2);
                        p.circle_filled(pos, base_r * 2.1, halo);
                        p.circle_filled(pos, base_r, col);

                        if is_cur {
                            p.circle_stroke(
                                pos,
                                base_r + 4.5,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(124, 231, 241)),
                            );
                        }
                        if is_sel {
                            p.circle_stroke(
                                pos,
                                base_r + 7.5,
                                egui::Stroke::new(1.8_f32, egui::Color32::WHITE),
                            );
                        }
                        if is_wp {
                            draw_dashed_circle(
                                &p,
                                pos,
                                base_r + 10.5,
                                16,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(248, 203, 126)),
                            );
                        }

                        if let Some(cp_pos) = click_pos {
                            let d = cp_pos.distance(pos);
                            if d < best_click_d {
                                best_click_d = d;
                                let pref = sys
                                    .planets
                                    .iter()
                                    .find(|pl| pl.config.planet_type == PlanetType::Life)
                                    .or_else(|| sys.planets.first())
                                    .map(|pl| pl.id.clone());
                                clicked_sys = Some((sys.id.clone(), pref));
                            }
                        }
                    }

                    // Pilot diamond marker in Space mode
                    if session.scene == SceneMode::Space {
                        if let Some((pp, _)) = project_ly(pilot_ly[0], pilot_ly[1], pilot_ly[2]) {
                            if rect.contains(pp) {
                                let cyan = egui::Color32::from_rgb(124, 231, 241);
                                let d = 5.5_f32;
                                p.add(egui::Shape::convex_polygon(
                                    vec![
                                        pp + egui::vec2(0.0, -d),
                                        pp + egui::vec2(d, 0.0),
                                        pp + egui::vec2(0.0, d),
                                        pp + egui::vec2(-d, 0.0),
                                    ],
                                    cyan,
                                    egui::Stroke::new(1.0_f32, egui::Color32::WHITE),
                                ));
                            }
                        }
                    }

                    // Smart label placement with collision avoidance (matching star-map.js updateLabels)
                    let show_all_names = ui.star_map_distance < 68.0;
                    proj_stars.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| a.2.total_cmp(&b.2)));
                    let mut occupied: Vec<egui::Rect> = Vec::new();
                    for &(sys, pos, _, prio) in &proj_stars {
                        let major = prio < 3;
                        if !show_all_names && !major {
                            continue;
                        }
                        let w_est = (sys.name.chars().count() as f32 * 11.5).max(32.0);
                        let lrect = egui::Rect::from_min_size(
                            egui::pos2(pos.x - w_est * 0.5, pos.y + 10.0),
                            egui::vec2(w_est, 16.0),
                        );
                        if !rect.shrink(4.0).contains_rect(lrect) {
                            continue;
                        }
                        if occupied.iter().any(|r| r.intersects(lrect)) {
                            continue;
                        }
                        occupied.push(lrect);
                        let text_col = if prio == 0 {
                            egui::Color32::WHITE
                        } else if prio == 1 {
                            egui::Color32::from_rgb(248, 203, 126)
                        } else if prio == 2 {
                            egui::Color32::from_rgb(131, 229, 232)
                        } else {
                            egui::Color32::from_rgb(180, 202, 228)
                        };
                        p.text(
                            egui::pos2(pos.x, pos.y + 10.0),
                            egui::Align2::CENTER_TOP,
                            &sys.name,
                            egui::FontId::proportional(if major { 12.0 } else { 10.5 }),
                            text_col,
                        );
                    }

                    // Overlay scale bar + galactic coordinates inside bottom of 3D canvas
                    let px_per_ly = focal / cam_dist.max(1.0);
                    let mut bar_ly = 10.0_f32;
                    for &step in &[1.0_f32, 2.0, 5.0, 10.0, 20.0, 50.0] {
                        let px = step * px_per_ly;
                        if (36.0..=110.0).contains(&px) {
                            bar_ly = step;
                            break;
                        }
                    }
                    let bar_w = (bar_ly * px_per_ly).clamp(28.0, 120.0);
                    let bl = rect.left_bottom() + egui::vec2(12.0, -14.0);
                    p.line_segment(
                        [bl, bl + egui::vec2(bar_w, 0.0)],
                        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(155, 205, 235)),
                    );
                    p.text(
                        bl + egui::vec2(0.0, -4.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{} 光年", bar_ly as i32),
                        egui::FontId::proportional(11.0),
                        egui::Color32::from_rgb(175, 210, 235),
                    );
                    p.text(
                        rect.right_bottom() + egui::vec2(-10.0, -10.0),
                        egui::Align2::RIGHT_BOTTOM,
                        format!(
                            "X {:.0} · Y {:.0} · Z {:.0} 光年",
                            ui.star_map_focus[0], ui.star_map_focus[1], ui.star_map_focus[2]
                        ),
                        egui::FontId::proportional(11.0),
                        egui::Color32::from_rgb(155, 185, 215),
                    );

                    if let Some((sid, pref_bid)) = clicked_sys {
                        ui.star_map_selected_sys = sid;
                        ui.star_map_selected_body = pref_bid;
                    }

                    // Pan / Zoom quick bar + visible system chips
                    u.add_space(4.0);
                    u.horizontal(|u| {
                        let step = (ui.star_map_distance as f64 * 0.25).max(4.0);
                        if u.small_button("←").clicked() {
                            ui.star_map_focus[0] -= step;
                        }
                        if u.small_button("→").clicked() {
                            ui.star_map_focus[0] += step;
                        }
                        if u.small_button("↑").clicked() {
                            ui.star_map_focus[2] -= step;
                        }
                        if u.small_button("↓").clicked() {
                            ui.star_map_focus[2] += step;
                        }
                        if u.small_button("+放大").clicked() {
                            ui.star_map_distance = (ui.star_map_distance * 0.78).clamp(9.0, 190.0);
                        }
                        if u.small_button("-缩小").clicked() {
                            ui.star_map_distance = (ui.star_map_distance * 1.28).clamp(9.0, 190.0);
                        }
                    });

                    u.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("sector_sys_chips")
                        .max_height(112.0)
                        .show(u, |u| {
                            u.horizontal_wrapped(|u| {
                                for sys in visible_systems.iter().take(36) {
                                    let sel = sys.id == selected_sys.id;
                                    let cur = sys.id == session.current_system.id;
                                    let wp = session
                                        .waypoint
                                        .as_ref()
                                        .map(|w| w.system_id == sys.id)
                                        .unwrap_or(false);
                                    let tag = if cur {
                                        "● "
                                    } else if wp {
                                        "◆ "
                                    } else {
                                        ""
                                    };
                                    if u.selectable_label(sel, format!("{tag}{}", sys.name))
                                        .clicked()
                                    {
                                        ui.star_map_selected_sys = sys.id.clone();
                                        ui.star_map_selected_body = sys
                                            .planets
                                            .iter()
                                            .find(|pl| pl.config.planet_type == PlanetType::Life)
                                            .or_else(|| sys.planets.first())
                                            .map(|pl| pl.id.clone());
                                        ui.star_map_focus = [sys.x, sys.y, sys.z];
                                    }
                                }
                            });
                        });
                });

                u.separator();

                // ======================================================
                // RIGHT PANE: True-Scale 2D System Orbit Diagram & Details
                // ======================================================
                u.vertical(|u| {
                    u.set_width(right_w);
                    let layout = create_orbit_diagram_layout(&selected_sys);
                    let sim_t = session.simulation_seconds;

                    // System header + spectral info
                    u.horizontal(|u| {
                        u.heading(&selected_sys.name);
                        let sc = selected_sys.star.color;
                        u.colored_label(
                            egui::Color32::from_rgb(sc[0], sc[1], sc[2]),
                            format!(
                                "{} · {}",
                                selected_sys.star.spectral_type, selected_sys.star.label
                            ),
                        );
                    });
                    u.label(
                        egui::RichText::new(format!(
                            "{:.0} K · 光度 {:.3} 太阳光度 · 宜居带 {:.2}–{:.2} AU",
                            selected_sys.star.temperature,
                            selected_sys.star.luminosity,
                            selected_sys.habitable_zone.inner,
                            selected_sys.habitable_zone.outer
                        ))
                        .small()
                        .color(egui::Color32::from_rgb(170, 195, 220)),
                    );

                    // Orbit toolbar (+ / - / 聚焦 / 重置总览)
                    u.horizontal(|u| {
                        if u.small_button("＋ 放大").clicked() {
                            ui.star_map_orbit_view = zoom_orbit_view_at(
                                &layout,
                                &ui.star_map_orbit_view,
                                1.5,
                                right_w as f64,
                                230.0,
                                right_w as f64 * 0.5,
                                115.0,
                            );
                        }
                        if u.small_button("－ 缩小").clicked() {
                            ui.star_map_orbit_view = zoom_orbit_view_at(
                                &layout,
                                &ui.star_map_orbit_view,
                                1.0 / 1.5,
                                right_w as f64,
                                230.0,
                                right_w as f64 * 0.5,
                                115.0,
                            );
                        }
                        if u.small_button("聚焦天体").clicked() {
                            let (z, follow) =
                                compute_focus_view(&layout, ui.star_map_selected_body.as_deref());
                            ui.star_map_orbit_view.zoom = z;
                            ui.star_map_orbit_view.follow_body_id = follow;
                            if ui.star_map_orbit_view.follow_body_id.is_none() {
                                ui.star_map_orbit_view.center_x = 0.0;
                                ui.star_map_orbit_view.center_y = 0.0;
                            }
                        }
                        if u.small_button("↺ 重置总览").clicked() {
                            ui.star_map_orbit_view = OrbitViewState::reset();
                        }
                        let z = ui.star_map_orbit_view.zoom;
                        let z_label = if z >= 10.0 {
                            format!("{:.0}×", z)
                        } else {
                            format!("{:.1}×", z)
                        };
                        u.label(
                            egui::RichText::new(format!("缩放 {z_label}"))
                                .small()
                                .color(egui::Color32::from_rgb(145, 200, 230)),
                        );
                    });

                    // 2D Interactive Orbit Canvas
                    let orb_h = 230.0_f32;
                    let (orect, oresp) = u.allocate_exact_size(
                        egui::vec2(right_w, orb_h),
                        egui::Sense::click_and_drag(),
                    );
                    let ow = orect.width() as f64;
                    let oh = orect.height() as f64;

                    // Compute real-time planet positions in orbital plane
                    let mut planet_worlds: Vec<(String, f64, f64)> = Vec::new();
                    for entry in &layout.planets {
                        let ang = orbit_angle(&selected_sys, &entry.body, sim_t);
                        planet_worlds.push((
                            entry.id.clone(),
                            entry.orbit * ang.cos(),
                            entry.orbit * ang.sin(),
                        ));
                    }

                    // Follow tracked planet if active
                    if let Some(fid) = ui.star_map_orbit_view.follow_body_id.clone() {
                        if let Some((_, wx, wy)) =
                            planet_worlds.iter().find(|(id, _, _)| id == &fid)
                        {
                            let (cx, cy) = clamp_orbit_center(&layout, *wx, *wy);
                            ui.star_map_orbit_view.center_x = cx;
                            ui.star_map_orbit_view.center_y = cy;
                        }
                    }

                    // Pan & cursor-anchored wheel zoom
                    if oresp.dragged() {
                        let d = oresp.drag_delta();
                        let sc = orbit_base_scale(&layout, ow, oh) * ui.star_map_orbit_view.zoom;
                        if sc > 1e-9 {
                            let (cx, cy) = clamp_orbit_center(
                                &layout,
                                ui.star_map_orbit_view.center_x - d.x as f64 / sc,
                                ui.star_map_orbit_view.center_y - d.y as f64 / sc,
                            );
                            ui.star_map_orbit_view.center_x = cx;
                            ui.star_map_orbit_view.center_y = cy;
                            ui.star_map_orbit_view.follow_body_id = None;
                        }
                    }
                    if oresp.hovered() {
                        let scroll = u.input(|i| i.smooth_scroll_delta.y);
                        if scroll.abs() > 0.1 {
                            let anchor = u
                                .ctx()
                                .pointer_hover_pos()
                                .map(|pt| {
                                    ((pt.x - orect.left()) as f64, (pt.y - orect.top()) as f64)
                                })
                                .unwrap_or((ow * 0.5, oh * 0.5));
                            let factor = (scroll as f64 * 0.0022).exp();
                            let mut next = zoom_orbit_view_at(
                                &layout,
                                &ui.star_map_orbit_view,
                                factor,
                                ow,
                                oh,
                                anchor.0,
                                anchor.1,
                            );
                            next.follow_body_id = None;
                            ui.star_map_orbit_view = next;
                        }
                    }
                    ui.star_map_orbit_view.zoom = ui
                        .star_map_orbit_view
                        .zoom
                        .clamp(ORBIT_MIN_ZOOM, layout.max_zoom);

                    let scale = orbit_base_scale(&layout, ow, oh) * ui.star_map_orbit_view.zoom;
                    let diams = compute_body_diameters(&layout, scale);
                    let (sx0, sy0) =
                        world_to_screen(0.0, 0.0, &ui.star_map_orbit_view, ow, oh, scale);
                    let star_screen =
                        egui::pos2(orect.left() + sx0 as f32, orect.top() + sy0 as f32);

                    let op = u.painter_at(orect);
                    op.rect_filled(orect, 6.0, egui::Color32::from_rgb(7, 12, 22));
                    op.rect_stroke(
                        orect,
                        6.0,
                        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(42, 68, 96)),
                        egui::StrokeKind::Inside,
                    );

                    // Habitable Zone green annulus
                    let hab_in = (layout.habitable_inner * scale) as f32;
                    let hab_out = (layout.habitable_outer * scale) as f32;
                    if hab_out > hab_in + 0.5 && hab_out < 4000.0 {
                        let mid_r = (hab_in + hab_out) * 0.5;
                        let band_w = (hab_out - hab_in).max(1.0);
                        op.circle_stroke(
                            star_screen,
                            mid_r,
                            egui::Stroke::new(
                                band_w,
                                egui::Color32::from_rgba_unmultiplied(152, 214, 166, 38),
                            ),
                        );
                        op.circle_stroke(
                            star_screen,
                            hab_in,
                            egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_rgba_unmultiplied(152, 214, 166, 95),
                            ),
                        );
                        op.circle_stroke(
                            star_screen,
                            hab_out,
                            egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_rgba_unmultiplied(152, 214, 166, 95),
                            ),
                        );
                    }

                    // Central Star glow + disc
                    let star_r = (diams.star_diameter * 0.5) as f32;
                    let sc = selected_sys.star.color;
                    op.circle_filled(
                        star_screen,
                        (star_r * 2.4).clamp(10.0, 42.0),
                        egui::Color32::from_rgba_unmultiplied(sc[0], sc[1], sc[2], 42),
                    );
                    op.circle_filled(
                        star_screen,
                        star_r,
                        egui::Color32::from_rgb(sc[0], sc[1], sc[2]),
                    );
                    if ui.star_map_selected_body.is_none() {
                        op.circle_stroke(
                            star_screen,
                            star_r + 3.5,
                            egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
                        );
                    }

                    let sel_id = ui.star_map_selected_body.as_deref();
                    let sel_host_id = sel_id.and_then(|id| {
                        selected_sys
                            .find_body(id)
                            .map(|b| b.parent_id.as_deref().unwrap_or(&b.id))
                    });

                    let orb_click = if oresp.clicked() {
                        u.ctx().pointer_interact_pos()
                    } else {
                        None
                    };
                    let orb_dbl = oresp.double_clicked();
                    let mut picked_body: Option<Option<String>> = None;
                    let mut best_orb_d = 14.0_f32;
                    if let Some(cp_pos) = orb_click {
                        let d = cp_pos.distance(star_screen);
                        if d < (star_r + 8.0).max(12.0) {
                            best_orb_d = d;
                            picked_body = Some(None);
                        }
                    }

                    // Planet orbits, discs, moons
                    for (idx, entry) in layout.planets.iter().enumerate() {
                        let (_, wx, wy) = planet_worlds[idx];
                        let orbit_r = (entry.orbit * scale) as f32;
                        let is_host_sel = sel_host_id == Some(entry.id.as_str());
                        if orbit_r > 1.5 && orbit_r < 6000.0 {
                            op.circle_stroke(
                                star_screen,
                                orbit_r,
                                egui::Stroke::new(
                                    if is_host_sel { 1.5_f32 } else { 1.0_f32 },
                                    if is_host_sel {
                                        egui::Color32::from_rgba_unmultiplied(160, 239, 243, 185)
                                    } else {
                                        egui::Color32::from_rgba_unmultiplied(130, 169, 194, 78)
                                    },
                                ),
                            );
                        }

                        let (px, py) =
                            world_to_screen(wx, wy, &ui.star_map_orbit_view, ow, oh, scale);
                        let ppos = egui::pos2(orect.left() + px as f32, orect.top() + py as f32);
                        let pdiam = diams.planet_diameter(entry.radius);
                        let pr = (pdiam * 0.5) as f32;
                        let pcol = planet_ui_color(entry.body.config.planet_type);

                        // Check moons
                        let mut any_resolved = false;
                        for moon in &entry.moons {
                            let morb_px = moon.orbit * scale;
                            let resolved = is_moon_resolved(morb_px, pdiam);
                            if resolved {
                                any_resolved = true;
                                let is_msel = sel_id == Some(moon.id.as_str());
                                op.circle_stroke(
                                    ppos,
                                    morb_px as f32,
                                    egui::Stroke::new(
                                        if is_msel { 1.4_f32 } else { 0.9_f32 },
                                        if is_msel {
                                            egui::Color32::from_rgba_unmultiplied(
                                                160, 239, 243, 210,
                                            )
                                        } else {
                                            egui::Color32::from_rgba_unmultiplied(140, 183, 212, 95)
                                        },
                                    ),
                                );
                                let mang = orbit_angle(&selected_sys, &moon.body, sim_t);
                                let mx = wx + moon.orbit * mang.cos();
                                let my = wy + moon.orbit * mang.sin();
                                let (msx, msy) =
                                    world_to_screen(mx, my, &ui.star_map_orbit_view, ow, oh, scale);
                                let mpos =
                                    egui::pos2(orect.left() + msx as f32, orect.top() + msy as f32);
                                let mr = (diams.moon_diameter(moon.radius, pdiam) * 0.5) as f32;
                                let mcol = planet_ui_color(moon.body.config.planet_type);
                                op.circle_filled(mpos, mr.max(2.0), mcol);
                                if is_msel {
                                    op.circle_stroke(
                                        mpos,
                                        mr + 3.0,
                                        egui::Stroke::new(1.4_f32, egui::Color32::WHITE),
                                    );
                                }
                                if orect.contains(mpos) {
                                    op.text(
                                        mpos + egui::vec2(0.0, mr + 3.0),
                                        egui::Align2::CENTER_TOP,
                                        &moon.body.name,
                                        egui::FontId::proportional(9.5),
                                        egui::Color32::from_rgb(185, 208, 232),
                                    );
                                }
                                if let Some(cp_pos) = orb_click {
                                    let d = cp_pos.distance(mpos);
                                    if d < best_orb_d {
                                        best_orb_d = d;
                                        picked_body = Some(Some(moon.id.clone()));
                                    }
                                }
                            }
                        }

                        // Dashed moon-hint ring when moons aren't resolved yet
                        if !entry.moons.is_empty()
                            && !any_resolved
                            && orect.expand(16.0).contains(ppos)
                        {
                            draw_dashed_circle(
                                &op,
                                ppos,
                                pr + 3.2,
                                12,
                                egui::Stroke::new(
                                    1.0_f32,
                                    egui::Color32::from_rgba_unmultiplied(157, 195, 220, 110),
                                ),
                            );
                        }

                        if orect.expand(20.0).contains(ppos) {
                            op.circle_filled(ppos, pr.max(2.5), pcol);
                            if sel_id == Some(entry.id.as_str()) {
                                op.circle_stroke(
                                    ppos,
                                    pr + 3.5,
                                    egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
                                );
                            }
                            if selected_sys.id == session.current_system.id
                                && entry.id == session.current_body.id
                            {
                                op.circle_stroke(
                                    ppos,
                                    pr + 6.0,
                                    egui::Stroke::new(
                                        1.2_f32,
                                        egui::Color32::from_rgb(124, 231, 241),
                                    ),
                                );
                            }
                            op.text(
                                ppos + egui::vec2(0.0, pr + 4.0),
                                egui::Align2::CENTER_TOP,
                                &entry.body.name,
                                egui::FontId::proportional(10.5),
                                egui::Color32::from_rgb(205, 222, 242),
                            );
                        }

                        if let Some(cp_pos) = orb_click {
                            let d = cp_pos.distance(ppos);
                            if d < best_orb_d {
                                best_orb_d = d;
                                picked_body = Some(Some(entry.id.clone()));
                            }
                        }
                    }

                    if let Some(choice) = picked_body {
                        ui.star_map_selected_body = choice;
                        if orb_dbl {
                            let (z, follow) =
                                compute_focus_view(&layout, ui.star_map_selected_body.as_deref());
                            ui.star_map_orbit_view.zoom = z;
                            ui.star_map_orbit_view.follow_body_id = follow;
                        }
                    }

                    // Dynamic Orbit Scale Bar (AU / 航行单位)
                    let (scale_label, scale_w) =
                        compute_orbit_scale_bar(&layout, scale, 110.0, 34.0);
                    let obl = orect.left_bottom() + egui::vec2(10.0, -12.0);
                    op.line_segment(
                        [obl, obl + egui::vec2(scale_w as f32, 0.0)],
                        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(155, 205, 235)),
                    );
                    op.text(
                        obl + egui::vec2(0.0, -4.0),
                        egui::Align2::LEFT_BOTTOM,
                        scale_label,
                        egui::FontId::proportional(10.5),
                        egui::Color32::from_rgb(175, 210, 235),
                    );

                    // Planet & Moon Chips Strip
                    u.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("orbit_body_chips")
                        .max_height(84.0)
                        .show(u, |u| {
                            u.horizontal_wrapped(|u| {
                                if u.selectable_label(
                                    ui.star_map_selected_body.is_none(),
                                    "☀ 恒星系",
                                )
                                .clicked()
                                {
                                    ui.star_map_selected_body = None;
                                }
                                for p_entry in &layout.planets {
                                    let sel = ui.star_map_selected_body.as_deref()
                                        == Some(p_entry.id.as_str());
                                    let lbl = format!(
                                        "● {} ({:.2} AU)",
                                        p_entry.body.name, p_entry.orbit_au
                                    );
                                    let r = u.selectable_label(sel, lbl);
                                    if r.clicked() {
                                        ui.star_map_selected_body = Some(p_entry.id.clone());
                                    }
                                    if r.double_clicked() {
                                        let (z, follow) =
                                            compute_focus_view(&layout, Some(&p_entry.id));
                                        ui.star_map_orbit_view.zoom = z;
                                        ui.star_map_orbit_view.follow_body_id = follow;
                                    }
                                    for m_entry in &p_entry.moons {
                                        let msel = ui.star_map_selected_body.as_deref()
                                            == Some(m_entry.id.as_str());
                                        let mlbl = format!("· {}", m_entry.body.name);
                                        let mr = u.selectable_label(msel, mlbl);
                                        if mr.clicked() {
                                            ui.star_map_selected_body = Some(m_entry.id.clone());
                                        }
                                        if mr.double_clicked() {
                                            let (z, follow) =
                                                compute_focus_view(&layout, Some(&m_entry.id));
                                            ui.star_map_orbit_view.zoom = z;
                                            ui.star_map_orbit_view.follow_body_id = follow;
                                        }
                                    }
                                }
                            });
                        });

                    u.separator();

                    // Destination Details & Action Buttons (matching star-map.js renderDestination)
                    let sel_body = ui
                        .star_map_selected_body
                        .as_deref()
                        .and_then(|id| selected_sys.find_body(id))
                        .cloned();

                    let interstellar = selected_sys.id != session.current_system.id;
                    let dist_ly = ((selected_sys.x - pilot_ly[0]).powi(2)
                        + (selected_sys.y - pilot_ly[1]).powi(2)
                        + (selected_sys.z - pilot_ly[2]).powi(2))
                    .sqrt();

                    let dest_title = match &sel_body {
                        Some(b) => format!("{} / {}", selected_sys.name, b.name),
                        None => selected_sys.name.clone(),
                    };
                    u.strong(dest_title);

                    if let Some(b) = &sel_body {
                        let mut facts = vec![
                            b.config.planet_type.label().to_string(),
                            atmosphere_fact(b),
                            if b.is_moon {
                                "天然卫星".to_string()
                            } else if b.in_habitable_zone {
                                "宜居带内".to_string()
                            } else {
                                "宜居带外".to_string()
                            },
                        ];
                        if !b.is_moon {
                            facts.push(format!("{:.2} AU", b.orbit_au));
                            let mc = selected_sys.planet_moons(&b.id).len();
                            if mc > 0 {
                                facts.push(format!("{mc} 颗卫星"));
                            }
                        }
                        facts.push(format!("轴倾角 {:.1}°", b.axial_tilt.to_degrees()));
                        facts.push(format!("轨道倾角 {:.1}°", b.inclination.to_degrees()));
                        facts.push(format!("赤道一圈 {} 格", b.size_blocks));
                        if interstellar {
                            facts.push(format!("航程 {:.1} 光年", dist_ly));
                        }
                        u.label(
                            egui::RichText::new(facts.join(" · "))
                                .small()
                                .color(egui::Color32::from_rgb(205, 222, 238)),
                        );

                        let spin_note = if b.is_moon {
                            if is_tidally_locked(&selected_sys, b) {
                                "（潮汐锁定）"
                            } else {
                                "（独立自转）"
                            }
                        } else {
                            ""
                        };
                        u.label(
                            egui::RichText::new(format!(
                                "公转一圈 {} · 自转一圈 {}{} · 太阳日 {}",
                                period_label(orbit_period(&selected_sys, b)),
                                period_label(rotation_period(&selected_sys, b)),
                                spin_note,
                                period_label(solar_day_period(&selected_sys, b)),
                            ))
                            .small()
                            .color(egui::Color32::from_rgb(155, 190, 218)),
                        );
                    } else {
                        let mut facts = vec![
                            selected_sys.star.label.to_string(),
                            format!("{} 颗行星", selected_sys.planets.len()),
                        ];
                        if interstellar {
                            facts.push(format!("航程 {:.1} 光年", dist_ly));
                        }
                        u.label(
                            egui::RichText::new(facts.join(" · "))
                                .small()
                                .color(egui::Color32::from_rgb(205, 222, 238)),
                        );
                    }

                    u.add_space(6.0);
                    let is_wp_match = session
                        .waypoint
                        .as_ref()
                        .map(|w| {
                            w.system_id == selected_sys.id
                                && w.planet_id
                                    == ui.star_map_selected_body.clone().unwrap_or_default()
                        })
                        .unwrap_or(false);
                    let local_here = session.scene == SceneMode::Surface
                        && !interstellar
                        && sel_body
                            .as_ref()
                            .map(|b| b.id == session.current_body.id)
                            .unwrap_or(false);

                    u.horizontal(|u| {
                        let wp_btn = if is_wp_match {
                            "× 清除航点"
                        } else {
                            "设为航点"
                        };
                        if u.button(wp_btn).clicked() {
                            if is_wp_match {
                                action_waypoint = Some((None, None, "已清除航点".to_string()));
                            } else {
                                let name = sel_body
                                    .as_ref()
                                    .map(|b| format!("{} · {}", selected_sys.name, b.name))
                                    .unwrap_or_else(|| selected_sys.name.clone());
                                action_waypoint = Some((
                                    Some(selected_sys.id.clone()),
                                    sel_body.as_ref().map(|b| b.id.clone()),
                                    format!("已设航点：{name}"),
                                ));
                            }
                        }

                        if let Some(b) = sel_body {
                            let travel_lbl = if local_here {
                                "已在此处"
                            } else if interstellar {
                                "快捷跃迁"
                            } else {
                                "快捷登陆"
                            };
                            if u.add_enabled(!local_here, egui::Button::new(travel_lbl))
                                .clicked()
                            {
                                action_land = Some((selected_sys.clone(), b.clone()));
                            }
                            if u.button("跃迁至轨道").clicked() {
                                action_warp = Some((selected_sys.clone(), b));
                            }
                        } else {
                            u.add_enabled(false, egui::Button::new("选择登陆行星"));
                        }
                    });
                });
            });
        });

    if let Some((sid, pid, msg)) = action_waypoint {
        session.set_waypoint_and_aim(sid, pid);
        ui.status_toast = Some((msg, 2.5));
        ui.modal = ActiveModal::None;
    } else if let Some((sys, body)) = action_land {
        ui.status_toast = Some((format!("已抵达 {}", body.name), 2.5));
        session.land_on_body(sys, body);
        ui.modal = ActiveModal::None;
    } else if let Some((sys, body)) = action_warp {
        ui.status_toast = Some((format!("已跃迁至 {} 轨道", body.name), 2.5));
        session.warp_to_orbit(sys, body);
        ui.modal = ActiveModal::None;
    } else if close_now {
        ui.modal = ActiveModal::None;
    }
}
