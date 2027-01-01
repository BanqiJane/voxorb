use super::*;
use crate::ui::{
    wardrobe::{styles, Tab},
    TryPose,
};
use voxorb_core::{
    appearance::Gender,
    block_ids::block,
    mobs::{Mob, MobKind},
    perspective::Perspective,
};

#[test]
#[ignore = "requires a graphics adapter and a desktop session"]
fn desktop_wardrobe() {
    let dir = output_directory();
    println!("Wardrobe captures: {}", dir.display());
    let mut app = desktop_scene(&dir);
    // Keep the HUD off the group portrait. Include egui for the dressing room.
    app.sub_app_mut(RenderApp).add_systems(
        Render,
        include_egui_in_capture.in_set(RenderSet::Prepare).run_if(
            |cameras: Query<&bevy::render::camera::ExtractedCamera>| {
                cameras.iter().any(|c| c.order == -5)
            },
        ),
    );
    let mut game = app.world_mut().resource_mut::<GameSession>();
    game.weather_mode = crate::weather::WeatherMode::Clear;
    game.set_local_hour(13);
    game.player.x -= 6.;
    game.player.z += 2.;
    game.perspective = Perspective::ThirdFront;
    game.player.yaw = std::f32::consts::FRAC_PI_2;
    game.player.pitch = 0.;
    game.player.flying = false;
    let (x, y, z) = (
        game.player.x.floor() as i32,
        game.player.y.ceil() as i32 + 3,
        game.player.z.floor() as i32,
    );
    for i in x - 6..=x + 6 {
        for j in z - 8..=z + 4 {
            let (chunk, _, _) = voxorb_core::world::World::chunk_of(i, j);
            game.world.ensure_chunk(chunk.0, chunk.1);
            game.world.set_block(i, y - 1, j, block::GRASS, 0);
            for k in y..y + 6 {
                game.world.set_block(i, k, j, block::AIR, 0);
            }
        }
    }
    game.player.y = y as f32;
    game.mobs.mobs.clear();
    app.world_mut().resource_mut::<GameSettings>().fov_deg = 40.;
    app.world_mut().resource_mut::<GameSettings>().show_minimap = false;
    app.add_systems(
        Update,
        (|mut views: Query<&mut Transform, With<crate::voxel_render::MainCamera>>,
          game: Res<GameSession>| {
            let p = &game.player;
            let focus = Vec3::new(p.x, p.y + 0.70, p.z);
            *views.single_mut() = Transform::from_translation(
                focus + Quat::from_rotation_y(p.yaw) * Vec3::new(0., 0.97, -5.25),
            )
            .looking_at(focus, Vec3::Y);
        })
        .after(crate::SceneSync),
    );
    app.add_systems(
        Update,
        position
            .after(crate::input_sim::step_simulation_and_interactions)
            .before(crate::SceneSync),
    )
    .add_systems(Last, capture);
    assert!(!app.run().is_error());
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .into_rgb8()
    };
    let wardrobe = read("wardrobe");
    let female = read("female");
    let changed = (270..480)
        .flat_map(|x| (205..410).map(move |y| (x, y)))
        .filter(|&(x, y)| wardrobe.get_pixel(x, y)[1].abs_diff(female.get_pixel(x, y)[1]) > 45)
        .count();
    assert!(
        changed > 1000,
        "gender switch did not update the model: {changed} pixels"
    );
    let winter = read("winter");
    let changed = (230..540)
        .flat_map(|x| (220..495).map(move |y| (x, y)))
        .filter(|&(x, y)| wardrobe.get_pixel(x, y)[0].abs_diff(winter.get_pixel(x, y)[0]) > 45)
        .count();
    assert!(changed > 3500, "preview did not change: {changed} pixels");
    let (farm, dressed) = (read("farm"), read("dressed"));
    let young = read("young");
    for (left, right) in [(72, 225), (225, 467), (813, 1040), (1040, 1220)] {
        let changed = (left..right)
            .flat_map(|x| (460..655).map(move |y| (x, y)))
            .filter(|&(x, y)| young.get_pixel(x, y)[1].abs_diff(farm.get_pixel(x, y)[1]) > 45)
            .count();
        assert!(changed > 500, "missing juvenile near x={left}");
    }
    let changed = (540..740)
        .flat_map(|x| (180..500).map(move |y| (x, y)))
        .filter(|&(x, y)| farm.get_pixel(x, y)[0].abs_diff(dressed.get_pixel(x, y)[0]) > 45)
        .count();
    assert!(changed > 1500, "world outfit did not change");
}

fn position(mut frame: Local<u32>, mut game: ResMut<GameSession>, mut ui: ResMut<UiState>) {
    *frame += 1;
    if ui.modal == ActiveModal::Pause {
        ui.modal = ActiveModal::None;
    }
    if *frame == 62 {
        ui.open_wardrobe(&game);
    }
    if *frame == 82 {
        ui.dressing.draft.worn.gender = Gender::Female;
    }
    if *frame == 98 {
        ui.dressing.draft.worn = styles()[2].1;
        ui.dressing.draft.worn.gender = Gender::Female;
        ui.dressing.select(Tab::Presets);
        ui.dressing.yaw = -0.45;
    }
    if *frame == 121 {
        ui.dressing.select(Tab::Face);
    }
    if *frame == 143 {
        ui.modal = ActiveModal::None;
        game.player.wardrobe.worn = ui.dressing.draft.worn;
    }
    if *frame == 166 {
        ui.open_wardrobe(&game);
        ui.dressing.select(Tab::Dye);
        ui.dressing.draft.worn = styles()[3].1;
        ui.dressing.yaw = 2.47;
        ui.dressing.pose = TryPose::Run;
    }
    if *frame == 193 {
        ui.dressing.select(Tab::Clothes);
        ui.dressing.draft.worn = styles()[1].1;
        ui.dressing.yaw = -0.66;
        ui.dressing.pose = TryPose::Fly;
    }
    if *frame == 216 {
        ui.dressing.select(Tab::Presets);
        ui.dressing.draft.worn = styles()[4].1;
        ui.dressing.draft.worn.gender = Gender::Female;
        ui.dressing.yaw = 0.35;
        ui.dressing.pose = TryPose::Idle;
    }
    if *frame == 244 {
        ui.dressing.draft.worn = styles()[5].1;
        ui.dressing.select(Tab::Clothes);
        ui.dressing.yaw = -0.35;
    }
    game.player.on_ground = true;
    game.player.vx = 0.;
    game.player.vz = 0.;
    let p = &game.player;
    let (x, y, z) = (p.x, p.y, p.z);
    let facing = p.yaw;
    game.mobs.mobs = [
        (MobKind::Cow, -1.35, 0.05, -0.63),
        (MobKind::Sheep, 1.26, -0.05, 0.69),
        (MobKind::Pig, -2.60, 0.46, 0.21),
        (MobKind::Chicken, 2.30, -0.13, -0.37),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (kind, dx, dz, yaw))| {
        let offset = Quat::from_rotation_y(facing) * Vec3::new(dx, 0., dz);
        Mob::new(
            100 + i as u64,
            kind,
            x + offset.x,
            y,
            z + offset.z,
            yaw + facing,
        )
    })
    .collect();
    if *frame <= 45 {
        for (i, (kind, dx, dz, yaw)) in [
            (MobKind::Cow, -0.97, -1.24, 0.42),
            (MobKind::Sheep, 1.18, -1.20, -0.42),
            (MobKind::Pig, -2.07, -0.82, -0.57),
            (MobKind::Chicken, 2.06, -1.07, 0.51),
        ]
        .into_iter()
        .enumerate()
        {
            let offset = Quat::from_rotation_y(facing) * Vec3::new(dx, 0., dz);
            let mut young = Mob::new(
                110 + i as u64,
                kind,
                x + offset.x,
                y,
                z + offset.z,
                yaw + facing,
            );
            young.make_juvenile(0.);
            game.mobs.mobs.push(young);
        }
    }
}

fn capture(
    mut frame: Local<u32>,
    mut commands: Commands,
    out: Res<Output>,
    mut exit: EventWriter<AppExit>,
) {
    *frame += 1;
    let name = match *frame {
        42 => "young",
        58 => "farm",
        80 => "wardrobe",
        95 => "female",
        117 => "winter",
        139 => "face",
        163 => "dressed",
        190 => "dye",
        212 => "flight",
        240 => "sailor-uniform",
        269 => "gakuran",
        280 => {
            exit.send(AppExit::Success);
            return;
        }
        _ => return,
    };
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(out.0.join(format!("{name}.png"))));
}
