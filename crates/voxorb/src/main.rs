//! Voxorb (方星) — Rust (Bevy 0.15 + egui) Voxel Sandbox & Interstellar Exploration.

mod atlas;
mod audio;
mod clouds;
mod distant;
mod entity_render;
mod felling;
mod hand;
mod input_sim;
mod launch;
#[cfg(test)]
mod render_test;
mod rowing;
#[cfg(test)]
mod session_tests;
mod sky;
mod space_render;
mod space_shaders;
mod star_map_ui;
mod state;
mod terrain_material;
mod tools;
mod ui;
mod voxel_render;
mod weather;

use bevy::prelude::*;
use bevy_egui::EguiPlugin;
use entity_render::EntityRenderPlugin;
use input_sim::InputSimPlugin;
use space_render::SpaceRenderPlugin;
use space_shaders::SpaceShadersPlugin;
use state::{GameSession, GameSettings, UiState};
use ui::GameUiPlugin;
use voxel_render::VoxelRenderPlugin;

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("Voxorb · {message}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let Some(opts) = launch::Launch::parse(std::env::args().skip(1))? else {
        println!("{}", launch::HELP);
        return Ok(());
    };
    if let Some(source) = &opts.import_web {
        let store = voxorb_core::voyage::VoyageStore::import_web(source, &opts.save)
            .map_err(|e| format!("导入失败。{e}"))?;
        println!(
            "已导入 {} 个星区至 {}",
            store.galaxies.len(),
            opts.save.display()
        );
        return Ok(());
    }
    let (session, settings) = GameSession::bootstrap(&opts)?;
    let title = if opts.debug {
        println!(
            "调试模式 · 种子 {} · {} · 新存档 {}",
            session.galaxy.seed,
            session.current_body.name,
            session.save_path.display()
        );
        format!("Voxorb 方星 — 调试模式 · 种子 {}", session.galaxy.seed)
    } else {
        "Voxorb 方星 — 体素沙盒与星际探索".into()
    };
    let exit = game_app(session, settings, Window { title, ..default() }).run();
    if exit.is_error() {
        return Err("客户端异常退出".into());
    }
    Ok(())
}

/// Both cameras and their visual layers must sample the same simulation tick.
#[derive(SystemSet, Debug, Clone, Copy, Hash, Eq, PartialEq)]
struct SceneSync;

fn game_app(session: GameSession, settings: GameSettings, window: Window) -> App {
    let mut app = App::new();
    let mut winit = bevy::winit::WinitPlugin::<bevy::winit::WakeUp>::default();
    winit.run_on_any_thread = cfg!(test);
    app.add_plugins(DefaultPlugins.set(winit).set(WindowPlugin {
        primary_window: Some(Window {
            resolution: (1280.0_f32, 760.0_f32).into(),
            ..window
        }),
        ..default()
    }))
    .add_plugins(EguiPlugin)
    .insert_resource(session)
    .insert_resource(settings)
    .insert_resource(UiState::default())
    .add_plugins((
        clouds::CloudPlugin,
        weather::WeatherPlugin,
        terrain_material::TerrainPlugin,
        VoxelRenderPlugin,
        EntityRenderPlugin,
        hand::HandPlugin,
        SpaceShadersPlugin,
        sky::SkyPlugin,
        SpaceRenderPlugin,
        InputSimPlugin,
        GameUiPlugin,
        audio::GameAudioPlugin,
    ));
    app
}
