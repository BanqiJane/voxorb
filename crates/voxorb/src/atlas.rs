//! Embedded world textures, hand silhouettes and inventory artwork.

use crate::weather::Sky;
use bevy_egui::egui;
use voxorb_core::block_ids::item;
use voxorb_core::blocks::{item_def, ToolKind};
use voxorb_core::textures::{ATLAS_HEIGHT, ATLAS_TILES_X, ATLAS_WIDTH, TILE_PX};

const BLOCKS: &[u8] = include_bytes!("../assets/blocks.png");
const HAND_SPRITES: &[u8] = include_bytes!("../assets/icons.png");
// Both item sheets use the same ID grid, including IDs above 255.
const ITEM_ROWS: usize = voxorb_core::block_ids::MAX_ITEM_ID as usize / ATLAS_TILES_X + 1;
const ICONS: &[u8] = include_bytes!("../assets/inventory.png");
const ICON_PX: usize = 48;
const ICON_WIDTH: usize = ATLAS_TILES_X * ICON_PX;
const ICON_HEIGHT: usize = ITEM_ROWS * ICON_PX;
const ICON_KEY: &str = "voxorb.item-icons";
const TOOL_KEY: &str = "voxorb.tool-icons";
const TOOLS: &[u8] = include_bytes!("../assets/tools.png");
const TOOL_PX: usize = 96;
const TOOL_WIDTH: usize = TOOL_PX * 5;
const TOOL_HEIGHT: usize = TOOL_PX * 8;
const WEATHER: &[u8] = include_bytes!("../assets/weather.png");
const WEATHER_KEY: &str = "voxorb.weather";
const SYMBOLS: usize = 14;

fn decode(bytes: &[u8], width: usize, height: usize) -> Vec<u8> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded texture sheet")
        .into_rgba8();
    assert_eq!(img.dimensions(), (width as u32, height as u32));
    img.into_raw()
}

pub fn block_pixels() -> Vec<u8> {
    decode(BLOCKS, ATLAS_WIDTH, ATLAS_HEIGHT)
}

pub fn hand_pixels() -> &'static [u8] {
    static PIXELS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    PIXELS.get_or_init(|| decode(HAND_SPRITES, ATLAS_WIDTH, ITEM_ROWS * TILE_PX))
}

pub fn load_icons(ctx: &egui::Context) {
    for (key, sheet, width, height) in [
        (ICON_KEY, ICONS, ICON_WIDTH, ICON_HEIGHT),
        (TOOL_KEY, TOOLS, TOOL_WIDTH, TOOL_HEIGHT),
        (WEATHER_KEY, WEATHER, SYMBOLS * 96, 96),
    ] {
        let pixels = decode(sheet, width, height);
        let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &pixels);
        let texture = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(key), texture));
    }
}

pub fn weather_symbol(sky: Sky, hour: usize) -> usize {
    if matches!(
        sky,
        Sky::Downpour | Sky::TropicalCyclone | Sky::TemperateCyclone
    ) {
        // Three night variants occupy the slots after the original eight skies.
        return sky as usize + 3;
    }
    if !(6..18).contains(&hour) && matches!(sky, Sky::Clear | Sky::Fair | Sky::Cloudy) {
        sky as usize + 8
    } else {
        sky as usize
    }
}

pub fn draw_weather(p: &egui::Painter, sky: Sky, hour: usize, rect: egui::Rect) {
    let col = weather_symbol(sky, hour) as f32;
    let uv = egui::Rect::from_min_max(
        egui::pos2(col / SYMBOLS as f32, 0.),
        egui::pos2((col + 1.) / SYMBOLS as f32, 1.),
    );
    if let Some(sheet) = p
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new(WEATHER_KEY)))
    {
        p.image(sheet.id(), rect, uv, egui::Color32::WHITE);
    }
}

pub fn weather_screen(symbols: [usize; 4]) -> bevy::prelude::Image {
    use image::{imageops, GenericImageView};
    use std::sync::OnceLock;
    static ART: OnceLock<(image::RgbaImage, image::RgbaImage)> = OnceLock::new();
    let (background, symbols_png) = ART.get_or_init(|| {
        let load = |png: &[u8]| image::load_from_memory(png).unwrap().into_rgba8();
        (
            load(include_bytes!("../assets/weather-display.png")),
            load(WEATHER),
        )
    });
    let mut screen = background.clone();
    for (col, (x, y, size)) in
        symbols
            .into_iter()
            .zip([(3, 6, 108), (111, 25, 52), (168, 25, 52), (225, 25, 52)])
    {
        let glyph = symbols_png.view(col as u32 * 96, 0, 96, 96);
        let glyph = imageops::resize(&*glyph, size, size, imageops::FilterType::Triangle);
        imageops::overlay(&mut screen, &glyph, x, y);
    }
    bevy::prelude::Image::from_dynamic(
        screen.into(),
        true,
        bevy::render::render_asset::RenderAssetUsages::RENDER_WORLD,
    )
}

pub fn draw_icon(painter: &egui::Painter, id: u16, rect: egui::Rect) {
    let (key, uv) = if let Some(index) = tool_index(id) {
        let tile = egui::vec2(
            TOOL_PX as f32 / TOOL_WIDTH as f32,
            TOOL_PX as f32 / TOOL_HEIGHT as f32,
        );
        let origin = egui::pos2((index % 5) as f32 * tile.x, (index / 5) as f32 * tile.y);
        (TOOL_KEY, egui::Rect::from_min_size(origin, tile))
    } else {
        (ICON_KEY, icon_uv(id))
    };
    let Some(texture) = painter
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new(key)))
    else {
        return;
    };
    painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
}

// The sheet ends with buckets, instruments and live fish buckets.
pub fn tool_index(id: u16) -> Option<usize> {
    if (item::FISH_BUCKET_FIRST..=item::FISH_BUCKET_LAST).contains(&id) {
        return Some(27 + (id - item::FISH_BUCKET_FIRST) as usize);
    }
    if id == item::TERRAIN_SCANNER {
        return Some(25);
    }
    if id == item::WEATHER_FORECASTER {
        return Some(26);
    }
    let def = item_def(id)?;
    let col = match def.tool {
        Some(ToolKind::Pickaxe) => 0,
        Some(ToolKind::Axe) => 1,
        Some(ToolKind::Shovel) => 2,
        Some(ToolKind::Sword) => 3,
        Some(ToolKind::Hoe) => 4,
        Some(ToolKind::Shears) => return Some(39),
        None => {
            return [
                item::WOOD_BUCKET,
                item::WOOD_BUCKET_WATER,
                item::IRON_BUCKET,
                item::IRON_BUCKET_WATER,
                item::IRON_BUCKET_LAVA,
            ]
            .iter()
            .position(|&bucket| bucket == id)
            .map(|i| 20 + i)
        }
    };
    Some((def.tier as usize - 1) * 5 + col)
}

fn icon_uv(id: u16) -> egui::Rect {
    // Extended item IDs occupy the extra rows and must never be truncated to u8.
    let col = id as usize % ATLAS_TILES_X;
    let row = id as usize / ATLAS_TILES_X;
    let point = |x, y| egui::pos2(x as f32 / ATLAS_TILES_X as f32, y as f32 / ITEM_ROWS as f32);
    egui::Rect::from_min_max(point(col, row), point(col + 1, row + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::block_ids::{is_block_id, is_item_id};

    #[test]
    fn tool_sheet_covers_the_entire_tool_catalog() {
        let pixels = decode(TOOLS, TOOL_WIDTH, TOOL_HEIGHT);
        let mut seen = [false; 28 + voxorb_core::mobs::FishSpecies::ALL.len()];
        for id in voxorb_core::catalog::search(2, "") {
            let tile = tool_index(id).unwrap();
            assert!(!seen[tile], "duplicate icon {id}");
            seen[tile] = true;
            let visible = (0..TOOL_PX).any(|y| {
                let row = (tile / 5 * TOOL_PX + y) * TOOL_WIDTH + tile % 5 * TOOL_PX;
                (row..row + TOOL_PX).any(|p| pixels[p * 4 + 3] > 128)
            });
            assert!(visible, "empty tool {id}");
        }
        assert!(seen.into_iter().all(|s| s));
    }

    #[test]
    fn inventory_tiles_are_visible_and_isolated_for_linear_filtering() {
        let icons = decode(ICONS, ICON_WIDTH, ICON_HEIGHT);
        for id in voxorb_core::catalog::search(0, "") {
            if tool_index(id).is_some() {
                continue;
            }
            let uv = icon_uv(id);
            assert!(uv.max.x <= 1.0 && uv.max.y <= 1.0);
            let x = (uv.min.x * ICON_WIDTH as f32).round() as usize;
            let y = (uv.min.y * ICON_HEIGHT as f32).round() as usize;
            assert_eq!(y / ICON_PX * ATLAS_TILES_X + x / ICON_PX, id as usize);
            let mut visible = false;
            for dy in 0..ICON_PX {
                for dx in 0..ICON_PX {
                    let alpha = icons[((y + dy) * ICON_WIDTH + x + dx) * 4 + 3];
                    if dx == 0 || dy == 0 || dx == ICON_PX - 1 || dy == ICON_PX - 1 {
                        assert_eq!(alpha, 0, "icon {id} touches its neighbor");
                    }
                    visible |= alpha > 128;
                }
            }
            assert!(visible, "empty inventory icon {id}");
        }
    }

    #[test]
    fn planted_saplings_stand_above_tall_grass() {
        use voxorb_core::{
            block_ids::{block, SAPLING_BLOCKS},
            blocks::block_def,
        };
        let pixels = block_pixels();
        let height = |id: u8| {
            let x = id as usize % ATLAS_TILES_X * TILE_PX;
            let y = id as usize / ATLAS_TILES_X * TILE_PX;
            let first = (0..TILE_PX)
                .find(|&dy| {
                    let row = (y + dy) * ATLAS_WIDTH + x;
                    (row..row + TILE_PX).any(|i| pixels[i * 4 + 3] >= 128)
                })
                .unwrap();
            block_def(id).cross_height * (TILE_PX - first) as f32 / TILE_PX as f32
        };
        let grass = height(block::TALL_GRASS);
        for id in SAPLING_BLOCKS {
            assert!(
                height(id) > grass && (0.8..=1.0).contains(&height(id)),
                "sapling {id}"
            );
        }
    }

    #[test]
    fn dyed_glass_transmits_light_and_cement_is_opaque() {
        let pixels = block_pixels();
        for dye in voxorb_core::dyes::Dye::ALL {
            let alpha = |id: u8, x: usize, y: usize| {
                let col = id as usize % ATLAS_TILES_X * TILE_PX + x;
                let row = id as usize / ATLAS_TILES_X * TILE_PX + y;
                pixels[(row * ATLAS_WIDTH + col) * 4 + 3]
            };
            let pane = alpha(dye.glass(), 8, 8);
            assert!(pane > 0 && pane < alpha(dye.glass(), 0, 8));
            for y in 0..TILE_PX {
                for x in 0..TILE_PX {
                    assert_eq!(alpha(dye.cement(), x, y), 255);
                }
            }
        }
    }

    #[test]
    fn concrete_faces_are_solid_colors_matching_the_dry_blocks() {
        use voxorb_core::{block_ids::block, blocks::block_def, dyes::Dye};
        let pixels = block_pixels();
        for (cement, concrete) in std::iter::once((block::CEMENT, block::CONCRETE))
            .chain(Dye::ALL.map(|dye| (dye.cement(), dye.concrete())))
        {
            let [r, g, b] = block_def(cement).top_color;
            let x = concrete as usize % ATLAS_TILES_X * TILE_PX;
            let y = concrete as usize / ATLAS_TILES_X * TILE_PX;
            for row in y..y + TILE_PX {
                let start = (row * ATLAS_WIDTH + x) * 4;
                for &texel in pixels[start..start + TILE_PX * 4].as_chunks::<4>().0 {
                    assert_eq!(texel, [r, g, b, 255], "concrete {concrete}");
                }
            }
        }
    }

    #[test]
    fn hand_silhouettes_and_block_textures_are_nonempty() {
        let icons = hand_pixels();
        let blocks = block_pixels();
        for id in 1..=voxorb_core::block_ids::MAX_ITEM_ID {
            if !is_block_id(id) && !is_item_id(id) {
                continue;
            }
            let x = id as usize % ATLAS_TILES_X * TILE_PX;
            let y = id as usize / ATLAS_TILES_X * TILE_PX;
            let visible = |pixels: &[u8]| {
                (0..TILE_PX).any(|dy| {
                    let start = ((y + dy) * ATLAS_WIDTH + x) * 4;
                    pixels[start..start + TILE_PX * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[3] != 0)
                })
            };
            assert!(visible(icons), "empty hand sprite {id}");
            if is_block_id(id) {
                assert!(visible(&blocks), "empty block {id}");
            }
        }
    }
}
