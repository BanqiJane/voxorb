//! Player input, cursor grab, surface & space simulation step, digging/placing, and autosave.

use crate::audio::Cue;
use crate::state::{ActiveModal, GameSession, GameSettings, SceneMode, UiState};
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, PrimaryWindow, WindowCloseRequested, WindowFocused};
use std::ops::{Add, Sub};
use std::time::Duration;
use voxorb_core::block_ids::{block, is_plant_block, item};
use voxorb_core::blocks::{block_def, item_def, ItemStack, ShapeKind};
use voxorb_core::boats::Boat;
use voxorb_core::eclipse::Vec3d;
use voxorb_core::mobs::{FeedResult, FishSpecies};
use voxorb_core::orbits::{
    body_orientation, body_spin_axis, rotate_around, rotation_angular_speed, solar_day_period,
};
use voxorb_core::perspective::look_vector;
use voxorb_core::planet_frame::{
    camera_right, flight_forward, orientation_from_axes, smooth_band, space_to_surface,
    surface_coordinates, surface_height_at_radius, surface_velocity_to_orbit, Pose,
    APPROACH_ALTITUDE, FLIGHT_PITCH_LIMIT, HANDOFF_ALTITUDE, SURFACE_EYE,
};
use voxorb_core::player::{raycast_block, raycast_source, GameMode, MoveInput, Stance, REACH};
use voxorb_core::shapes::{get_chest_pair, BlockAccess};
use voxorb_core::space_navigation::{
    moving_sphere_entry_fraction, space_flight_speed, space_planet_entry_radius,
    space_planet_orbit, space_planet_position, space_planet_velocity, space_system_position,
    space_system_radius, sphere_entry_fraction, SPACE_UNITS_PER_LY,
};

pub struct InputSimPlugin;

impl Plugin for InputSimPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, persist_session);
        app.add_systems(
            Update,
            (
                handle_shortcuts_and_cursor,
                step_simulation_and_interactions,
            )
                .chain()
                .before(crate::SceneSync),
        );
    }
}

fn persist_session(
    mut session: ResMut<GameSession>,
    settings: Res<GameSettings>,
    mut ui: ResMut<UiState>,
    mut closing: EventReader<WindowCloseRequested>,
    mut exiting: EventReader<AppExit>,
    mut focus: EventReader<WindowFocused>,
) {
    let blurred = focus.read().any(|event| !event.focused);
    let closing = closing.read().next().is_some() || exiting.read().next().is_some();
    if blurred && !closing && ui.modal == ActiveModal::None {
        ui.modal = ActiveModal::Pause;
    }
    if !(session.manual_save || session.save_pending || closing || blurred) {
        return;
    }
    match session.save(&settings, &ui) {
        Ok(()) if session.manual_save => {
            ui.status_toast = Some((format!("已保存至 {}", session.save_path.display()), 2.5));
        }
        Ok(()) => {}
        Err(err) => {
            error!("存档写入失败 {}: {err}", session.save_path.display());
            ui.status_toast = Some((format!("存档写入失败，{err}"), 6.0));
        }
    }
    session.save_pending = false;
    session.manual_save = false;
    session.autosave_timer = 0.0;
}

fn handle_shortcuts_and_cursor(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_btn: Res<ButtonInput<MouseButton>>,
    mut scroll_ev: EventReader<MouseWheel>,
    mut session: ResMut<GameSession>,
    mut settings: ResMut<GameSettings>,
    mut ui: ResMut<UiState>,
    mut win_q: Query<&mut Window, With<PrimaryWindow>>,
) {
    // Global hotkeys
    if ui.stack_dialog.is_some() {
        if keys.just_pressed(KeyCode::Escape) {
            ui.stack_dialog = None;
        }
        scroll_ev.clear();
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        if ui.modal == ActiveModal::Pause && ui.confirm_hostile_spawn {
            ui.confirm_hostile_spawn = false;
        } else if ui.modal != ActiveModal::None {
            ui.confirm_hostile_spawn = false;
            return_craft_and_cursor(&mut session, &mut ui);
            ui.modal = ActiveModal::None;
        } else {
            ui.modal = ActiveModal::Pause;
        }
    }

    let editing = ui.editing_search || matches!(ui.modal, ActiveModal::Sign { .. });
    if !editing && keys.just_pressed(KeyCode::KeyC) {
        match ui.modal {
            ActiveModal::None
            | ActiveModal::Inventory {
                station: voxorb_core::crafting::Station::Pocket,
            } => {
                return_craft_and_cursor(&mut session, &mut ui);
                ui.open_wardrobe(&session);
            }
            ActiveModal::Wardrobe => ui.modal = ActiveModal::None,
            _ => {}
        }
    }
    if keys.just_pressed(KeyCode::KeyP)
        && session.scene == SceneMode::Surface
        && session.player.mounted_boat.is_some()
        && session.player.mode != GameMode::Spectator
    {
        match ui.modal {
            ActiveModal::None => ui.modal = ActiveModal::BoatPassenger,
            ActiveModal::BoatPassenger => ui.modal = ActiveModal::None,
            _ => {}
        }
    }
    if !editing && ui.modal != ActiveModal::Wardrobe && keys.just_pressed(KeyCode::KeyG) {
        if ui.modal == ActiveModal::StarMap {
            ui.modal = ActiveModal::None;
        } else {
            return_craft_and_cursor(&mut session, &mut ui);
            if session.scene == SceneMode::Space {
                ui.star_map_focus = [
                    session.space.pos.x / SPACE_UNITS_PER_LY,
                    session.space.pos.y / SPACE_UNITS_PER_LY,
                    session.space.pos.z / SPACE_UNITS_PER_LY,
                ];
            } else {
                ui.star_map_focus = [
                    session.current_system.x,
                    session.current_system.y,
                    session.current_system.z,
                ];
            }
            ui.star_map_selected_sys = session.current_system.id.clone();
            ui.star_map_selected_body = Some(session.current_body.id.clone());
            ui.star_map_orbit_sys.clear();
            ui.modal = ActiveModal::StarMap;
        }
    }
    if !editing && keys.just_pressed(KeyCode::KeyZ) && session.scene == SceneMode::Surface {
        if ui.modal == ActiveModal::SurfaceMap {
            ui.modal = ActiveModal::None;
        } else if ui.modal == ActiveModal::None {
            return_craft_and_cursor(&mut session, &mut ui);
            ui.modal = ActiveModal::SurfaceMap;
        }
    }

    if !editing
        && keys.just_pressed(KeyCode::KeyE)
        && session.scene == SceneMode::Surface
        && session.player.mode != GameMode::Spectator
    {
        if matches!(
            ui.modal,
            ActiveModal::Inventory { .. }
                | ActiveModal::Container { .. }
                | ActiveModal::TerrainScanner
                | ActiveModal::WeatherForecast
        ) {
            return_craft_and_cursor(&mut session, &mut ui);
            ui.modal = ActiveModal::None;
        } else if ui.modal == ActiveModal::None {
            ui.show_item_library = session.player.mode == GameMode::Creative;
            ui.modal = ActiveModal::Inventory {
                station: voxorb_core::crafting::Station::Pocket,
            };
        }
    }

    if ui.modal == ActiveModal::None {
        if keys.just_pressed(KeyCode::F3) {
            settings.show_f3 = !settings.show_f3;
        }
        if keys.just_pressed(KeyCode::KeyM) {
            settings.show_minimap = !settings.show_minimap;
        }
        if keys.just_pressed(KeyCode::F4) {
            let next = session.player.mode.next();
            session.player.set_mode(next);
            ui.status_toast = Some((format!("游戏模式：{}", next.label()), 2.0));
        }
        if keys.just_pressed(KeyCode::F5) {
            session.perspective = session.perspective.next();
            ui.status_toast = Some((format!("视角：{}", session.perspective.label()), 2.0));
        }
        if keys.just_pressed(KeyCode::KeyF) && session.scene == SceneMode::Surface {
            session.player.toggle_flight_or_shuttle();
            let msg = if session.player.in_shuttle() {
                if session.player.auto_land {
                    "起降舱：自动降落中"
                } else {
                    "起降舱：已启动（长按空格升空）"
                }
            } else if session.player.flying {
                "飞行模式：开启"
            } else {
                "飞行模式：关闭"
            };
            ui.status_toast = Some((msg.to_string(), 2.0));
        }
        if keys.just_pressed(KeyCode::KeyT) && session.scene == SceneMode::Space {
            if let Some(rate) = &mut session.space.observation_rate {
                *rate = match *rate {
                    1 => 4,
                    4 => 12,
                    _ => 1,
                };
            }
        }
        if keys.just_pressed(KeyCode::KeyN) && session.scene == SceneMode::Surface {
            let half_day = solar_day_period(&session.current_system, &session.current_body) * 0.5;
            session.simulation_seconds += half_day;
            session.update_astronomy();
            ui.status_toast = Some(("星区时钟已推进半个太阳日".to_string(), 2.0));
        }

        // Hotbar number keys 1-9
        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        for (idx, k) in digits.iter().enumerate() {
            if keys.just_pressed(*k) {
                session.player.selected_slot = idx;
            }
        }
        for ev in scroll_ev.read() {
            if ev.y > 0.0 {
                session.player.selected_slot = (session.player.selected_slot + 8) % 9;
            } else if ev.y < 0.0 {
                session.player.selected_slot = (session.player.selected_slot + 1) % 9;
            }
        }

        if keys.just_pressed(KeyCode::KeyQ)
            && !editing
            && session.scene == SceneMode::Surface
            && session.player.mode != GameMode::Spectator
        {
            let s = &mut *session;
            let index = s.player.selected_slot;
            if let Some(stack) = ItemStack::take_from(&mut s.player.inventory.slots[index], 1) {
                s.drops.toss(&s.player, stack);
            }
        }

        // Creative double-space toggle flight
        if keys.just_pressed(KeyCode::Space)
            && session.scene == SceneMode::Surface
            && session.player.mode == GameMode::Creative
        {
            let now = session.elapsed_secs;
            if now - session.last_space_tap < 0.30 {
                session.player.flying = !session.player.flying;
                session.player.vy = 0.0;
                session.last_space_tap = -10.0;
            } else {
                session.last_space_tap = now;
            }
        }
    } else {
        scroll_ev.clear();
    }

    ui.just_grabbed = false;
    // Cursor grab management
    if let Ok(mut win) = win_q.get_single_mut() {
        if ui.modal == ActiveModal::None {
            if mouse_btn.just_pressed(MouseButton::Left)
                && win.cursor_options.grab_mode == CursorGrabMode::None
            {
                ui.just_grabbed = true;
                win.cursor_options.grab_mode = CursorGrabMode::Locked;
                win.cursor_options.visible = false;
            }
        } else if win.cursor_options.grab_mode != CursorGrabMode::None {
            win.cursor_options.grab_mode = CursorGrabMode::None;
            win.cursor_options.visible = true;
        }
    }
}

pub fn return_craft_and_cursor(session: &mut GameSession, ui: &mut UiState) {
    ui.stack_dialog = None;
    ui.craft_drag = None;
    for st in ui
        .held_cursor
        .take()
        .into_iter()
        .chain(ui.craft_grid.iter_mut().filter_map(Option::take))
    {
        let rem = session.player.inventory.add_stack(&st);
        if rem > 0 {
            session.drops.spawn_stack(
                session.player.x,
                session.player.y + 0.6,
                session.player.z,
                st.clone_with_count(rem),
            );
        }
    }
}

/// A held key generates only one tap. Consume the pair on success so a third
/// press after stopping starts a new walk.
#[derive(Default)]
pub(crate) struct SprintGesture {
    first_tap: Option<Duration>,
    running: bool,
}

impl SprintGesture {
    fn update(&mut self, keys: &ButtonInput<KeyCode>, now: Duration, enabled: bool) -> bool {
        if !enabled || keys.pressed(KeyCode::KeyS) {
            *self = Self::default();
        } else if keys.just_pressed(KeyCode::KeyW) {
            self.running = self
                .first_tap
                .is_some_and(|t| now.saturating_sub(t) <= Duration::from_millis(300));
            self.first_tap = (!self.running).then_some(now);
        }
        self.running &= keys.pressed(KeyCode::KeyW);
        self.running
    }
}

#[test]
fn sprint_needs_two_quick_presses_and_ends_on_release_or_menu() {
    let mut gesture = SprintGesture::default();
    let mut keys = ButtonInput::default();
    let mut sample = |ms, down, enabled| {
        keys.clear();
        if down {
            keys.press(KeyCode::KeyW)
        } else {
            keys.release(KeyCode::KeyW)
        }
        gesture.update(&keys, Duration::from_millis(ms), enabled)
    };
    assert!(!sample(0, true, true));
    assert!(!sample(90, true, true));
    assert!(!sample(120, false, true));
    assert!(!sample(400, true, true));
    assert!(!sample(460, false, true));
    assert!(sample(520, true, true));
    assert!(sample(1500, true, true));
    assert!(!sample(1600, false, true));
    assert!(!sample(1700, true, true));
    assert!(!sample(1740, false, false));
    assert!(!sample(1820, true, true));
    assert!(!sample(1870, false, true));
    assert!(sample(1930, true, true));
    assert!(!sample(1980, true, false));
    assert!(!sample(2050, true, true));
}

pub(crate) fn step_simulation_and_interactions(
    time: Res<Time>,
    (keys, mouse_btn, mut sprint): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Local<SprintGesture>,
    ),
    mut mouse_motion: EventReader<MouseMotion>,
    mut session: ResMut<GameSession>,
    settings: Res<GameSettings>,
    mut ui: ResMut<UiState>,
    win_q: Query<&Window, With<PrimaryWindow>>,
) {
    let dt = time.delta_secs().clamp(0.0, 0.1);
    session.elapsed_secs += dt;

    if let Some((_, t)) = &mut ui.status_toast {
        *t -= dt;
        if *t <= 0.0 {
            ui.status_toast = None;
        }
    }

    let toggle_prone = keys.any_just_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let descend = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let p = &session.player;
    let running = sprint.update(
        &keys,
        time.elapsed(),
        ui.modal == ActiveModal::None
            && session.scene == SceneMode::Surface
            && !toggle_prone
            && p.stance == Stance::Standing
            && !p.flying
            && p.mode != GameMode::Spectator
            && p.mounted_boat.is_none()
            // Shift dives while swimming, but crouching cancels a land sprint.
            && (p.swim_mode().is_some() || (!descend && !p.feet_in_water))
            && !p.feet_in_lava
            && p.hp > 0,
    );
    // Pause the world during longer edits and passenger selection.
    if ui.pauses_world() {
        session.player.sprinting = false;
        session.player.cancel_mining();
        mouse_motion.clear();
        return;
    }

    let previous_tick = session.sim_ms / 50;
    session.sim_ms = session.sim_ms.saturating_add((dt * 1000.0).round() as u64);

    // Autosave every 30s
    session.autosave_timer += dt;
    if session.autosave_timer >= 30.0 {
        session.autosave_timer = 0.0;
        session.save_pending = true;
    }

    let cursor_locked = win_q
        .get_single()
        .map(|w| w.cursor_options.grab_mode != CursorGrabMode::None)
        .unwrap_or(false);

    // Mouse look when locked & no modal
    if ui.modal == ActiveModal::None && cursor_locked {
        let mut dx = 0.0_f32;
        let mut dy = 0.0_f32;
        for ev in mouse_motion.read() {
            dx += ev.delta.x;
            dy += ev.delta.y;
        }
        let sens = settings.mouse_sensitivity;
        match session.scene {
            SceneMode::Surface => {
                session.player.yaw -= dx * sens;
                if dy != 0. {
                    session.player.pitch = (session.player.pitch - dy * sens)
                        .clamp(-FLIGHT_PITCH_LIMIT as f32, FLIGHT_PITCH_LIMIT as f32);
                }
            }
            SceneMode::Space => {
                session.space.yaw -= (dx * sens) as f64;
                session.space.pitch = (session.space.pitch - (dy * sens) as f64)
                    .clamp(-FLIGHT_PITCH_LIMIT, FLIGHT_PITCH_LIMIT);
            }
        }
    } else {
        mouse_motion.clear();
    }

    let input = if ui.modal == ActiveModal::None {
        MoveInput {
            forward: (keys.pressed(KeyCode::KeyW) as i32 - keys.pressed(KeyCode::KeyS) as i32)
                as f32,
            strafe: (keys.pressed(KeyCode::KeyD) as i32 - keys.pressed(KeyCode::KeyA) as i32)
                as f32,
            jump: keys.pressed(KeyCode::Space),
            sprint: running,
            toggle_prone,
            auto_jump: settings.auto_jump,
            descend,
            boost: keys.pressed(KeyCode::KeyR),
        }
    } else {
        MoveInput::default()
    };

    if session.scene == SceneMode::Space {
        step_space_flight(&mut session, input, dt);
        return;
    }

    // Surface mode step
    session.simulation_seconds += dt as f64;
    let previous = (session.player.x, session.player.z);

    // Mounted boat control
    if let Some(bidx) = session.player.mounted_boat {
        session.player.sprinting = false;
        if input.descend {
            session.player.mounted_boat = None;
            session.player.y += 1.1;
        } else {
            let s = &mut *session;
            if let Some(boat) = s.boats.get_mut(bidx) {
                boat.update_ridden(&s.world, &mut s.player, input, dt);
                if s.rowing.update(input, boat.speed, dt) {
                    s.sounds.push(Cue::Paddle);
                }
            } else {
                s.player.mounted_boat = None;
            }
        }
    } else {
        let should_launch = {
            let s = &mut *session;
            s.player
                .step_physics_with_mobs(&s.world, input, dt, &mut s.mobs.mobs)
        };
        if should_launch {
            session.record_region_visit();
            session.launch_to_space();
            return;
        }
    }

    session.update_astronomy();

    // Death & respawn
    if session.player.mode == GameMode::Survival && session.player.hp <= 0 {
        if !settings.keep_inventory {
            let (px, py, pz) = (session.player.x, session.player.y + 0.5, session.player.z);
            let s = &mut *session;
            let inv = &mut s.player.inventory;
            for slot in inv.slots.iter_mut().chain(inv.armor.iter_mut()) {
                if let Some(st) = slot.take() {
                    s.drops.spawn_stack(px, py, pz, st);
                }
            }
        }
        session.player.respawn();
        session.sounds.push(Cue::Hurt);
        ui.status_toast = Some(("你阵亡了，已回到出生点".to_string(), 3.0));
    }

    let pc = (
        session.player.x.floor() as i32,
        session.player.z.floor() as i32,
    );
    if pc != (previous.0.floor() as i32, previous.1.floor() as i32) {
        // Boosted flight can cross a narrow shore between frames. Only follow
        // continuous movement, never the line back to a distant respawn point.
        if session.player.flying {
            let dx = session.player.x - previous.0;
            let dz = session.player.z - previous.1;
            let steps = dx.abs().max(dz.abs()).ceil() as i32;
            if steps <= 32 {
                for i in 1..steps {
                    let t = i as f32 / steps as f32;
                    session
                        .world
                        .record_region_visit(previous.0 + t * dx, previous.1 + t * dz);
                }
            }
        }
        session.record_region_visit();
    }
    let center = voxorb_core::world::World::chunk_of(pc.0, pc.1).0;
    let current_tick = session.sim_ms / 50;
    if current_tick / 5 != previous_tick / 5 {
        crate::weather::apply_precipitation(&mut session, center, previous_tick / 5);
    }
    for tick in previous_tick.max(current_tick.saturating_sub(4))..current_tick {
        for ((x, y, z), id) in session.world.random_tick(tick, center) {
            session
                .drops
                .spawn_drop(x as f32 + 0.5, y as f32 + 0.3, z as f32 + 0.5, id as u16, 1);
        }
    }

    // Fluids, mobs, drops
    let sim_ms = session.sim_ms;
    {
        let s = &mut *session;
        s.water_sim.process(&mut s.world, sim_ms, false);
        resolve_detached(s);
    }

    session.mobs.spawn_passive = settings.spawn_passive;
    session.mobs.spawn_hostile = settings.spawn_hostile;
    let is_night = session.sun_dir.y < -0.05;
    let mob_drops = {
        let s = &mut *session;
        s.mobs.regrow_wool(s.simulation_seconds);
        for boat in &mut s.boats {
            if let Some(passenger) = &mut boat.passenger {
                passenger.update(s.simulation_seconds, dt);
            }
        }
        let drops = s
            .mobs
            .update_with_damage(&s.world, &mut s.player, is_night, dt, |mob| {
                s.sounds.push(Cue::MobHurt(mob.into()));
            });
        if let Some(name) = s.mobs.newborn {
            ui.status_toast = Some((format!("繁殖成功，{name}出生了！"), 2.5));
        }
        // 100 world ticks = 5 seconds. Pausing the game also pauses grazing.
        if current_tick / 100 != previous_tick / 100 {
            s.mobs.graze(&mut s.world, &s.player);
        }
        drops
    };
    for (x, y, z, id, cnt) in mob_drops {
        session.drops.spawn_drop(x, y, z, id, cnt);
    }
    {
        let s = &mut *session;
        if s.drops.update(&mut s.world, &mut s.player, dt) {
            s.sounds.push(Cue::Pickup);
        }
        crate::felling::advance(s, dt);
    }

    // A spectator inside solid terrain would see the selection outline
    // cutting across the camera, even though interaction is disabled.
    if session.player.mode == GameMode::Spectator {
        session.ray_hit = None;
        session.player.cancel_mining();
        return;
    }

    // Raycast target block
    let eye = session.player.eye_pos();
    let look = look_vector(session.player.yaw as f64, session.player.pitch as f64);
    let dir = [look.x as f32, look.y as f32, look.z as f32];
    session.ray_hit = raycast_block(&session.world, eye, dir, REACH);

    if ui.modal != ActiveModal::None || !cursor_locked || ui.just_grabbed {
        session.player.cancel_mining();
        return;
    }

    if mouse_btn.just_pressed(MouseButton::Left) {
        session.player.swing_timer = 1.0;
    }
    if mouse_btn.pressed(MouseButton::Left)
        && session.player.mining_target.is_some()
        && session.player.swing_timer <= 0.0
    {
        session.player.swing_timer = 1.0;
    }
    // Left click: attack mob or mine block
    if mouse_btn.just_pressed(MouseButton::Left) {
        if let Some(midx) = session.mobs.raycast(eye, dir, 4.2) {
            session.player.cancel_mining();
            let held = session.player.inventory.slots[session.player.selected_slot].as_ref();
            let dmg = if held.is_none() && !session.mobs.mobs[midx].spec().hostile {
                1
            } else {
                held.and_then(|s| item_def(s.id))
                    .filter(|d| d.damage > 0)
                    .map_or(3, |d| d.damage as i32)
            };
            let px = session.player.x;
            let pz = session.player.z;
            let mob = &mut session.mobs.mobs[midx];
            if mob.hurt(dmg, px, pz) {
                let reaction = Cue::MobHurt((&*mob).into());
                session.sounds.extend([reaction, Cue::Hit]);
                session.player.consume_held_durability();
                session.player.swing_timer = 1.0;
            }
            return;
        }
    }

    let mining = session.ray_hit.filter(|hit| {
        mouse_btn.pressed(MouseButton::Left) && block_def(hit.block_id).hard.is_finite()
    });
    if let Some(hit) = mining {
        match session
            .world
            .tree_mining_time_factor((hit.bx, hit.by, hit.bz))
        {
            None => {
                session.player.cancel_mining();
                if mouse_btn.just_pressed(MouseButton::Left) {
                    ui.status_toast = Some(("请从贴近地面的树干底部砍伐".into(), 1.6));
                }
            }
            Some(_) if session.player.mode == GameMode::Creative => {
                if mouse_btn.just_pressed(MouseButton::Left) {
                    break_block(&mut session, hit.bx, hit.by, hit.bz, false);
                }
            }
            Some(factor) => {
                let pos = session.world.canonical_pos(hit.bx, hit.by, hit.bz);
                if session.player.mining_target != Some(pos) {
                    session.player.mining_target = Some(pos);
                    session.player.mining_progress = 0.0;
                }
                let (rate, harvest) = session.player.mining_rate(hit.block_id);
                let duration = block_def(hit.block_id).hard.max(0.05) * factor;
                session.player.mining_progress += dt * rate / duration;
                if session.player.mining_progress >= 1.0 {
                    session.player.cancel_mining();
                    break_block(&mut session, hit.bx, hit.by, hit.bz, harvest);
                    session.player.consume_held_durability();
                } else if session.player.swing_timer == 1.0 && !is_plant_block(hit.block_id) {
                    // A short-lived plant already has a complete swipe and tear on break.
                    session.sounds.push(Cue::Mine(hit.block_id));
                }
            }
        }
    } else {
        session.player.cancel_mining();
    }

    // Right click: open workbench/chest/sign, place boat, or interact/place block
    if mouse_btn.just_pressed(MouseButton::Right) {
        let sneak = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        session.player.swing_timer = 1.0;
        if session.player.mounted_boat.take().is_some() {
            session.player.y += 1.1;
            return;
        }
        let held = session.player.inventory.slots[session.player.selected_slot]
            .as_ref()
            .map(|s| s.id);
        if !sneak {
            let s = &mut *session;
            if let Some(result) = s.mobs.try_feed(&s.world, &mut s.player, eye, dir) {
                if matches!(result, FeedResult::Fed | FeedResult::Grew) {
                    s.sounds.push(Cue::Eat);
                }
                let message = match result {
                    FeedResult::Fed => "喂食成功".to_owned(),
                    FeedResult::Grew => "喂食成功，幼体长大了！".to_owned(),
                    FeedResult::Cooldown(seconds) => {
                        format!("已经吃饱了，{seconds} 秒后可再喂食，未消耗食物")
                    }
                    FeedResult::WrongFood(id) => {
                        format!("这只动物吃{}，未消耗物品", block_def(id).name)
                    }
                };
                ui.status_toast = Some((message, 1.5));
                return;
            }
        }
        if !sneak && shear_sheep(&mut session, eye, dir) {
            session.sounds.push(Cue::Shear);
            ui.status_toast = Some(("剪毛成功 · 3 个当地太阳日后长回".into(), 2.));
            return;
        }
        if held == Some(item::TERRAIN_SCANNER) {
            ui.modal = ActiveModal::TerrainScanner;
            return;
        }
        if held == Some(item::WEATHER_FORECASTER) {
            ui.modal = ActiveModal::WeatherForecast;
            return;
        }
        if !sneak {
            let nearby = session
                .boats
                .iter()
                .enumerate()
                .filter_map(|(i, b)| b.hit_distance(eye, dir, REACH).map(|d| (i, d)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|&(_, d)| raycast_block(&session.world, eye, dir, d).is_none());
            if let Some((idx, _)) = nearby {
                let s = &mut *session;
                s.player.mounted_boat = Some(idx);
                s.rowing = default();
                s.boats[idx].seat_rider(&mut s.player);
                s.sounds.push(Cue::Board);
                return;
            }
        }
        if held == Some(item::IRON_BUCKET_WATER) && !sneak {
            let s = &mut *session;
            if let Some(bucket) = s.mobs.catch_fish_bucket(&s.world, eye, dir) {
                s.sounds.push(Cue::Splash);
                s.player.inventory.slots[s.player.selected_slot] = Some(bucket);
                return;
            }
        }
        let fish = session.player.inventory.slots[session.player.selected_slot]
            .as_ref()
            .filter(|s| FishSpecies::from_bucket(s.id).is_some())
            .cloned();
        let floating = held
            .and_then(|id| u8::try_from(id).ok())
            .is_some_and(voxorb_core::block_ids::is_floating_plant);
        if matches!(
            held,
            Some(item::BOAT | item::WOOD_BUCKET | item::IRON_BUCKET)
        ) || floating
            || fish.is_some()
        {
            let Some(mut source) = raycast_source(&session.world, eye, dir, REACH) else {
                return;
            };
            let (x, y, z) = (source.bx, source.by, source.bz);
            if let Some(bucket) = fish {
                let s = &mut *session;
                if s.mobs.release_fish_bucket(&s.world, &bucket, (x, y, z)) {
                    s.sounds.push(Cue::Splash);
                    s.player.inventory.slots[s.player.selected_slot] =
                        Some(ItemStack::new(item::IRON_BUCKET_WATER, 1, None));
                } else {
                    ui.status_toast = Some(("请选择一格空闲的水源放鱼".into(), 1.8));
                }
            } else if floating {
                (source.nx, source.ny, source.nz) = (0, 1, 0);
                let s = &mut *session;
                if s.player.interact_or_place(&mut s.world, source, sneak) {
                    s.sounds.push(Cue::Paddle);
                    s.water_sim
                        .on_block_change(&mut s.world, x, y + 1, z, sim_ms);
                }
            } else if held == Some(item::BOAT) {
                if source.block_id != block::WATER
                    || session.world.get_block(x, y + 1, z) != block::AIR
                {
                    return;
                }
                let yaw = session.player.yaw;
                let boat = Boat {
                    x: x as f32 + 0.5,
                    y: y as f32 + voxorb_core::water::fluid_top_height(block::WATER, 0, false),
                    z: z as f32 + 0.5,
                    yaw,
                    speed: 0.0,
                    passenger: None,
                };
                if !boat.fits(&session.world) {
                    ui.status_toast = Some(("船身碰到岸边了，请选更开阔的水面".into(), 2.));
                    return;
                }
                session.boats.push(boat);
                session.sounds.push(Cue::Splash);
                if session.player.mode == GameMode::Survival {
                    session.player.consume_one_held();
                }
            } else {
                // Empty buckets use the source cell itself, not the face above it.
                (source.nx, source.ny, source.nz) = (0, 0, 0);
                let s = &mut *session;
                if s.player.interact_or_place(&mut s.world, source, sneak) {
                    s.sounds.push(Cue::Splash);
                    s.water_sim.on_block_change(&mut s.world, x, y, z, sim_ms);
                }
            }
            return;
        }
        if let Some(hit) = session.ray_hit {
            let tid = hit.block_id;
            if !sneak {
                if let Some(station) = voxorb_core::crafting::Station::for_block(tid) {
                    ui.show_item_library = false;
                    ui.recipe_category = 0;
                    ui.recipe_filter = None;
                    ui.modal = ActiveModal::Inventory { station };
                    return;
                }
                if tid == block::CHEST || tid == block::BARREL {
                    let pos = session.world.canonical_pos(hit.bx, hit.by, hit.bz);
                    session.world.containers.entry(pos).or_default();
                    let partner = if tid == block::CHEST {
                        get_chest_pair(&session.world, hit.bx, hit.by, hit.bz).map(|p| {
                            let pp = session.world.canonical_pos(p.x, p.y, p.z);
                            session.world.containers.entry(pp).or_default();
                            pp
                        })
                    } else {
                        None
                    };
                    let title = if partner.is_some() {
                        "大箱子 (54格)".to_string()
                    } else if tid == block::BARREL {
                        "橡木桶 (27格)".to_string()
                    } else {
                        "箱子 (27格)".to_string()
                    };
                    let (primary, partner) = match partner {
                        Some(pp) if pp < pos => (pp, Some(pos)),
                        _ => (pos, partner),
                    };
                    ui.modal = ActiveModal::Container {
                        primary,
                        partner,
                        title,
                    };
                    return;
                }
                if tid == block::SIGN {
                    let pos = session.world.canonical_pos(hit.bx, hit.by, hit.bz);
                    ui.sign_lines = session.world.signs.get(&pos).cloned().unwrap_or_default();
                    ui.modal = ActiveModal::Sign { pos };
                    return;
                }
            }

            let s = &mut *session;
            let changed = if let Some(result) = s.player.try_bone_meal(&mut s.world, hit) {
                use voxorb_core::growth::BoneMealResult::*;
                let message = match result {
                    Blocked if voxorb_core::block_ids::is_leaves_block(tid) => {
                        "树叶需要连接树木，旁边还要有空位"
                    }
                    Blocked => "生长条件不满足，未消耗骨粉",
                    Miss => "这次骨粉未能催长",
                    Giant => "催长成功，已长成巨树",
                    Grew => "催长成功",
                };
                ui.status_toast = Some((message.into(), 1.5));
                matches!(result, Grew | Giant)
            } else {
                s.player.interact_or_place(&mut s.world, hit, sneak)
            };
            if changed {
                s.sounds.push(Cue::interaction(tid, held, sneak));
                s.water_sim.on_block_change(
                    &mut s.world,
                    hit.bx + hit.nx,
                    hit.by + hit.ny,
                    hit.bz + hit.nz,
                    s.sim_ms,
                );
            }
        } else if session.player.eat_held() {
            session.sounds.push(Cue::Eat);
        }
    }
}

pub(crate) fn shear_sheep(session: &mut GameSession, eye: [f32; 3], dir: [f32; 3]) -> bool {
    let player = &session.player;
    if player.mode == GameMode::Spectator
        || !player.inventory.slots[player.selected_slot]
            .as_ref()
            .is_some_and(|st| st.id == item::SHEARS)
    {
        return false;
    }
    let day = solar_day_period(&session.current_system, &session.current_body);
    let Some(([x, y, z], wool)) =
        session
            .mobs
            .shear(&session.world, eye, dir, session.simulation_seconds, day)
    else {
        return false;
    };
    session.drops.spawn_drop(x, y, z, block::WOOL.into(), wool);
    session.player.consume_held_durability();
    session.player.swing_timer = 1.;
    true
}

fn resolve_detached(session: &mut GameSession) {
    for (pos @ (x, y, z), id, meta) in session.world.take_detached() {
        let def = block_def(id);
        if def.falling {
            session.drops.spawn_falling(x, y, z, id);
        } else if !(def.shape == Some(ShapeKind::Door) && meta & 8 != 0) {
            session.drops.block_loot(pos, id, meta, session.sim_ms);
        }
        session
            .water_sim
            .on_block_change(&mut session.world, x, y, z, session.sim_ms);
    }
}

pub(crate) fn break_block(session: &mut GameSession, bx: i32, by: i32, bz: i32, harvest: bool) {
    let id = session.world.get_block(bx, by, bz);
    if id == block::AIR {
        return;
    }
    if voxorb_core::block_ids::is_log_block(id) && session.world.tree_part((bx, by, bz)).is_some() {
        if let Some(tree) = session.world.fell_tree((bx, by, bz), session.sim_ms as i32) {
            crate::felling::start(session, tree, harvest);
            resolve_detached(session);
        }
        return;
    }
    // Breaking either door half removes the base. The top detaches without extra loot.
    let by = if block_def(id).shape == Some(ShapeKind::Door)
        && session.world.get_meta(bx, by, bz) & 8 != 0
        && session.world.get_block(bx, by - 1, bz) == id
    {
        by - 1
    } else {
        by
    };
    let meta = session.world.get_meta(bx, by, bz);
    let pos = session.world.canonical_pos(bx, by, bz);
    if let Some(ct) = session.world.containers.remove(&pos) {
        for stack in ct.slots.into_iter().flatten() {
            session
                .drops
                .spawn_stack(bx as f32 + 0.5, by as f32 + 0.5, bz as f32 + 0.5, stack);
        }
    }
    let replacement = if voxorb_core::block_ids::waterlogged(id) {
        block::WATER
    } else {
        block::AIR
    };
    session.world.set_block(bx, by, bz, replacement, 0);
    session.sounds.push(Cue::Break(id));
    session
        .water_sim
        .on_block_change(&mut session.world, bx, by, bz, session.sim_ms);
    resolve_detached(session);
    if harvest {
        let tool = session.player.inventory.slots[session.player.selected_slot]
            .as_ref()
            .and_then(|st| item_def(st.id)?.tool);
        session
            .drops
            .harvest((bx, by, bz), id, meta, session.sim_ms, tool);
    }
}

pub(crate) fn step_space_flight(session: &mut GameSession, input: MoveInput, dt: f32) {
    let dt64 = (dt as f64).clamp(0.0, 0.1);
    let t_prev = session.simulation_seconds;
    if input.forward != 0. || input.strafe != 0. || input.jump || input.descend {
        session.space.observation_rate = None;
    }
    if let Some(rate) = session.space.observation_rate {
        session.simulation_seconds += dt64 * rate as f64;
        let sys = &session.current_system;
        let body = &session.current_body;
        let center = space_planet_position(sys, body, t_prev);
        let next = space_planet_position(sys, body, session.simulation_seconds);
        session.space.pos = next + (session.space.pos - center);
        session.space.vel = space_planet_velocity(sys, body, session.simulation_seconds);
        return;
    }
    session.simulation_seconds += dt64;
    let t_next = session.simulation_seconds;

    // Clear launch-ascent lock once player releases Space
    if !input.jump {
        session.space.launch_ascent_normal = None;
    }

    // Query nearby star systems in 3D space so players can freely fly between stars
    let mx = session.space.pos.x / SPACE_UNITS_PER_LY;
    let my = session.space.pos.y / SPACE_UNITS_PER_LY;
    let mz = session.space.pos.z / SPACE_UNITS_PER_LY;
    let nearby = session.galaxy.systems_near(mx, my, mz, 32.0, 24);
    if let Some(nearest_sys) = nearby.first() {
        if nearest_sys.id != session.current_system.id {
            session.current_system = nearest_sys.clone();
        }
    }

    let sys = session.current_system.clone();
    let star_pos = space_system_position(&sys);
    let star_r = space_system_radius(&sys);
    let mut sys_outer_r = star_r;
    for b in sys.bodies() {
        let r = space_planet_orbit(&sys, b) + space_planet_entry_radius(b);
        if r > sys_outer_r {
            sys_outer_r = r;
        }
    }
    let detail_range = (sys_outer_r * 1.35 + 24_000.0).max(60_000.0);
    let dist_star = session.space.pos.sub(star_pos).length();
    session.space.in_local_system = dist_star <= detail_range;

    let mut nearest_clearance = (dist_star - star_r).max(0.0);
    let mut nearest_name = sys.name.clone();
    let mut close_body: Option<(voxorb_core::galaxy::CelestialBody, Vec3d, f64, f64)> = None;

    let mut carrier = None;
    if session.space.in_local_system {
        for b in sys.bodies() {
            let bp = space_planet_position(&sys, b, t_prev);
            let entry_r = space_planet_entry_radius(b);
            let dist = session.space.pos.sub(bp).length();
            let clr = dist - entry_r;
            if clr < nearest_clearance {
                nearest_clearance = clr.max(0.0);
                nearest_name = b.name.clone();
                // Match orbital translation before the much narrower rotation
                // band. A single boosted frame used to skip that band entirely.
                let weight = 1. - smooth_band(clr, 4., entry_r * 0.70 + 22.);
                carrier = Some((b, bp, weight));
            }
            let alt = surface_height_at_radius(b, dist) - SURFACE_EYE;
            if alt <= APPROACH_ALTITUDE && close_body.as_ref().map(|c| alt < c.3).unwrap_or(true) {
                close_body = Some((b.clone(), bp, entry_r, alt));
            }
        }
    }

    session.space.nearest_clearance = nearest_clearance;
    session.space.nearest_body_name = nearest_name;
    session.space.warning = None;
    session.space.close_body_id = close_body.as_ref().map(|c| c.0.id.clone());
    session.space.close_altitude = close_body.as_ref().map(|c| c.3).unwrap_or(f64::INFINITY);

    // Maintain continuous surface chart reference during close approach
    if let Some((ref cb, bp, _, _)) = close_body {
        let orient = body_orientation(&sys, cb, t_prev);
        let rel = orient.unrotate(session.space.pos.sub(bp));
        let cref = session.space.chart_reference(&sys.id, &cb.id);
        let (sx, sz) = surface_coordinates(rel, cb.size_blocks as f64, cref);
        session.space.surface_chart = Some((sys.id.clone(), cb.id.clone(), sx, sz));
    }

    // Smooth roll leveling outside immediate handoff altitude
    let alt_for_roll = close_body
        .as_ref()
        .map(|c| c.3)
        .unwrap_or(APPROACH_ALTITUDE);
    if dt64 > 0.0 {
        let decay =
            (-dt64 * 1.8 * smooth_band(alt_for_roll, HANDOFF_ALTITUDE, HANDOFF_ALTITUDE + 250.0))
                .exp();
        session.space.roll *= decay;
    }

    // Compute orbital-to-atmospheric blended movement velocity (matching space-flight.js::movement)
    let space_up = Vec3d::new(0.0, 1.0, 0.0);
    let fwd = flight_forward(session.space.yaw, session.space.pitch);
    let right = camera_right(session.space.yaw, session.space.pitch, session.space.roll);
    let thrust = input.forward as f64;
    let strafe = input.strafe as f64;
    let vertical = (input.jump as i32 - input.descend as i32) as f64;

    let blend = close_body
        .as_ref()
        .map(|c| smooth_band(c.3, HANDOFF_ALTITUDE, APPROACH_ALTITUDE))
        .unwrap_or(1.0);

    let up = if let Some(ln) = session.space.launch_ascent_normal {
        ln
    } else if let Some((_, bp, _, _)) = &close_body {
        if blend < 1.0 {
            let radial = session.space.pos.sub(*bp).normalize();
            // Smooth spherical slerp from radial-up to space-up
            let v_rad = Vec3::new(radial.x as f32, radial.y as f32, radial.z as f32);
            let q_full = Quat::from_rotation_arc(v_rad, Vec3::Y);
            let q = Quat::IDENTITY.slerp(q_full, blend as f32);
            let u = q * v_rad;
            Vec3d::new(u.x as f64, u.y as f64, u.z as f64).normalize()
        } else {
            space_up
        }
    } else {
        space_up
    };

    let raw_dir = fwd
        .scale(thrust)
        .add(right.scale(strafe))
        .add(up.scale(vertical));
    let mut speed = space_flight_speed(nearest_clearance, dist_star, input.boost, sys_outer_r);
    if carrier.is_some() {
        let brake = if input.boost { 4.6 } else { 2.6 };
        speed = speed.min(brake * (nearest_clearance + 0.15));
    }
    let mut vel = if raw_dir.length() > 1e-6 {
        raw_dir.normalize().scale(speed)
    } else {
        Vec3d::ZERO
    };

    if let Some((ref cb, bp, _, _)) = close_body {
        if blend < 1.0 {
            let orient = body_orientation(&sys, cb, t_prev);
            let cref = session.space.chart_reference(&sys.id, &cb.id);
            let pose = space_to_surface(
                cb,
                bp,
                Pose {
                    x: session.space.pos.x,
                    y: session.space.pos.y,
                    z: session.space.pos.z,
                    yaw: session.space.yaw,
                    pitch: session.space.pitch,
                    roll: session.space.roll,
                },
                cref,
                Some(orient),
            );
            let local = voxorb_core::player::atmospheric_velocity(pose.yaw, pose.pitch, input);
            let atmo_vel =
                surface_velocity_to_orbit(cb, pose.x, pose.y, pose.z, local, Some(orient));
            vel = vel.scale(blend).add(atmo_vel.scale(1.0 - blend));
        }
    }

    let mut delta = vel.scale(dt64);
    let propulsion_speed = if dt64 > 1e-6 {
        delta.length() / dt64
    } else {
        0.0
    };

    // Co-rotate with nearby planet/moon's orbital velocity AND axial spin (matching carryWithSurface)
    let mut carry_spin = 0.0_f64;
    let mut carry_axis = space_up;
    let carry_id = close_body.as_ref().map(|c| c.0.id.clone());
    if let Some((ref cb, bp, _, alt)) = close_body {
        let follow = 1.0 - smooth_band(alt, HANDOFF_ALTITUDE, APPROACH_ALTITUDE);
        if follow > 1e-5 {
            carry_spin = -rotation_angular_speed(&sys, cb) * (t_next - t_prev) * follow;
            carry_axis = body_spin_axis(&sys, cb).normalize();
            let offset = session.space.pos.sub(bp).add(delta);
            let rotated = rotate_around(offset, carry_axis, carry_spin);
            delta = delta.add(rotated.sub(offset));
        }
    }

    if let Some((body, center, weight)) = carrier {
        delta = delta + (space_planet_position(&sys, body, t_next) - center).scale(weight);
    }

    // Swept contact test against star and all bodies in the local system (matching firstContact)
    let mut best_frac = f64::INFINITY;
    let mut hit_star = false;
    type Contact = (
        voxorb_core::galaxy::CelestialBody,
        f64,
        Option<(Vec3d, Vec3d)>,
    );
    let mut hit_body: Option<Contact> = None;

    if session.space.in_local_system {
        if let Some(f) = sphere_entry_fraction(session.space.pos, delta, star_pos, star_r * 1.06) {
            if f < best_frac {
                best_frac = f;
                hit_star = true;
            }
        }
        for b in sys.bodies() {
            let c0 = space_planet_position(&sys, b, t_prev);
            let c1 = space_planet_position(&sys, b, t_next);
            let entry_r = space_planet_entry_radius(b);
            let is_carrier = carry_id.as_deref() == Some(b.id.as_str()) && carry_spin.abs() > 1e-12;
            let (entry, rel_info) = if is_carrier {
                let start_off = session.space.pos.sub(c0);
                let end_unspun = rotate_around(
                    session.space.pos.add(delta).sub(c1),
                    carry_axis,
                    -carry_spin,
                );
                let rel_delta = end_unspun.sub(start_off);
                (
                    sphere_entry_fraction(start_off, rel_delta, Vec3d::ZERO, entry_r),
                    Some((start_off, rel_delta)),
                )
            } else {
                (
                    moving_sphere_entry_fraction(session.space.pos, delta, c0, c1, entry_r),
                    None,
                )
            };
            if let Some(f) = entry {
                if f < best_frac {
                    best_frac = f;
                    hit_star = false;
                    hit_body = Some((b.clone(), f, rel_info));
                }
            }
        }
    }

    let start_pos = session.space.pos;
    if hit_star {
        let stop = (best_frac - 0.035 / delta.length().max(1e-6)).max(0.0);
        session.space.pos = start_pos.add(delta.scale(stop));
        session.space.warning = Some("已接近恒星表面".to_string());
        session.space.speed = propulsion_speed * stop;
        session.space.vel = if dt64 > 1e-6 {
            session.space.pos.sub(start_pos).scale(1.0 / dt64)
        } else {
            Vec3d::ZERO
        };
        return;
    }

    if let Some((body, frac, rel_info)) = hit_body {
        let contact_t = t_prev + (t_next - t_prev) * frac;
        let contact_center = space_planet_position(&sys, &body, contact_t);
        if let Some((start_off, rel_delta)) = rel_info {
            let spun = rotate_around(
                start_off.add(rel_delta.scale(frac)),
                carry_axis,
                carry_spin * frac,
            );
            session.space.pos = contact_center.add(spun);
        } else {
            session.space.pos = start_pos.add(delta.scale(frac));
        }
        carry_view(&mut session.space, carry_axis, carry_spin * frac);
        let orient = body_orientation(&sys, &body, contact_t);
        let cref = session.space.chart_reference(&sys.id, &body.id);
        let mut entry = space_to_surface(
            &body,
            contact_center,
            Pose {
                x: session.space.pos.x,
                y: session.space.pos.y,
                z: session.space.pos.z,
                yaw: session.space.yaw,
                pitch: session.space.pitch,
                roll: session.space.roll,
            },
            cref,
            Some(orient),
        );
        entry.y = (entry.y - SURFACE_EYE).min(HANDOFF_ALTITUDE - 0.05);
        session.enter_atmosphere_seamless(sys, body, entry);
        let local = voxorb_core::player::atmospheric_velocity(entry.yaw, entry.pitch, input);
        session.player.vx = local.x as f32;
        session.player.vy = local.y as f32;
        session.player.vz = local.z as f32;
        let remaining = dt * (1.0 - frac as f32);
        if session.player.step_physics_with_mobs(
            &session.world,
            input,
            remaining,
            &mut session.mobs.mobs,
        ) {
            session.launch_to_space();
        } else {
            session.update_astronomy();
            session.sync_surface_orbit_view();
        }
        return;
    }

    // Normal space flight step
    session.space.pos = start_pos.add(delta);
    carry_view(&mut session.space, carry_axis, carry_spin);
    if let Some(ln) = session.space.launch_ascent_normal.as_mut() {
        *ln = rotate_around(*ln, carry_axis, carry_spin).normalize();
    }
    session.space.speed = propulsion_speed;
    session.space.vel = if dt64 > 1e-6 {
        session.space.pos.sub(start_pos).scale(1.0 / dt64)
    } else {
        Vec3d::ZERO
    };

    // Predict in the rotating frame, not relative to a stationary sphere.
    if let Some((cb, _, _, alt)) = close_body {
        if alt <= APPROACH_ALTITUDE && !input.jump {
            let center_now = space_planet_position(&sys, &cb, t_next);
            let orient_now = body_orientation(&sys, &cb, t_next);
            let rel_now = session.space.pos.sub(center_now);
            let fixed = orient_now.unrotate(rel_now);
            let cref = session.space.chart_reference(&sys.id, &cb.id);
            let (x, z) = surface_coordinates(fixed, cb.size_blocks as f64, cref);

            // Predict landing coordinates along relative velocity if descending
            let mut entry_x = x;
            let mut entry_z = z;
            let rel_vel = session
                .space
                .vel
                .sub(space_planet_velocity(&sys, &cb, t_next));
            let surface_motion = body_spin_axis(&sys, &cb)
                .cross(rel_now)
                .scale(-rotation_angular_speed(&sys, &cb));
            let ray = orient_now.unrotate(rel_vel - surface_motion);
            if ray.length() > 1e-4 {
                let r = space_planet_entry_radius(&cb);
                let ray_scaled = ray.normalize().scale(rel_now.length() + r);
                if let Some(f) = sphere_entry_fraction(fixed, ray_scaled, Vec3d::ZERO, r) {
                    let hit_pt = fixed.add(ray_scaled.scale(f));
                    let (px, pz) = surface_coordinates(hit_pt, cb.size_blocks as f64, Some((x, z)));
                    entry_x = px;
                    entry_z = pz;
                }
            }
            session.prewarm_approach_terrain(&sys, &cb, entry_x, entry_z);
        }
    }
}

// The spin axis is tilted. Incrementing yaw alone makes the ground slide
// relative to the camera and snaps the roll on polar entries.
fn carry_view(state: &mut crate::state::SpaceFlightState, axis: Vec3d, angle: f64) {
    if angle.abs() < 1e-12 {
        return;
    }
    let forward = flight_forward(state.yaw, state.pitch);
    let right = camera_right(state.yaw, state.pitch, state.roll);
    (state.yaw, state.pitch, state.roll) = orientation_from_axes(
        rotate_around(forward, axis, angle),
        rotate_around(right, axis, angle),
    );
}
