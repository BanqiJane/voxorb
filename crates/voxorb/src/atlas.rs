//! Embedded procedural pixel-art texture sheets for blocks and item icons.
//! The executable embeds both, so the current directory is irrelevant to asset loading.

use bevy_egui::egui;
use voxorb_core::textures::{ATLAS_HEIGHT, ATLAS_WIDTH, TILE_PX};

const ICONS: &[u8] = include_bytes!("../assets/icons.png");
const BLOCKS: &[u8] = include_bytes!("../assets/blocks.png");
const ICON_HEIGHT: usize = ATLAS_HEIGHT + TILE_PX;
const ICON_KEY: &str = "voxorb.item-icons";

fn decode(bytes: &[u8], height: usize) -> Vec<u8> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded texture sheet")
        .into_rgba8();
    assert_eq!(img.dimensions(), (ATLAS_WIDTH as u32, height as u32));
    img.into_raw()
}

pub fn block_pixels() -> Vec<u8> {
    decode(BLOCKS, ATLAS_HEIGHT)
}

pub fn icon_pixels() -> &'static [u8] {
    static PIXELS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    PIXELS.get_or_init(|| decode(ICONS, ICON_HEIGHT))
}

pub fn load_icons(ctx: &egui::Context) {
    let image = egui::ColorImage::from_rgba_unmultiplied([ATLAS_WIDTH, ICON_HEIGHT], icon_pixels());
    let texture = ctx.load_texture(ICON_KEY, image, egui::TextureOptions::NEAREST);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ICON_KEY), texture));
}

pub fn draw_icon(painter: &egui::Painter, id: u16, rect: egui::Rect) {
    let Some(texture) = painter
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new(ICON_KEY)))
    else {
        return;
    };
    let uv = icon_uv(id);
    painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
}

fn icon_uv(id: u16) -> egui::Rect {
    // Item IDs 256 and 257 occupy the extra row and must never be truncated to u8.
    let col = id as usize % (ATLAS_WIDTH / TILE_PX);
    let row = id as usize / (ATLAS_WIDTH / TILE_PX);
    let point = |x, y| {
        egui::pos2(
            (x * TILE_PX) as f32 / ATLAS_WIDTH as f32,
            (y * TILE_PX) as f32 / ICON_HEIGHT as f32,
        )
    };
    egui::Rect::from_min_max(point(col, row), point(col + 1, row + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::block_ids::{is_block_id, is_item_id, item};

    #[test]
    fn every_visible_id_has_its_own_nonempty_icon() {
        let icons = decode(ICONS, ICON_HEIGHT);
        let blocks = block_pixels();
        for id in 1..=item::ALUMINUM_INGOT {
            if !is_block_id(id) && !is_item_id(id) {
                continue;
            }
            let uv = icon_uv(id);
            assert!(uv.max.x <= 1.0 && uv.max.y <= 1.0);
            let x = (uv.min.x * ATLAS_WIDTH as f32).round() as usize;
            let y = (uv.min.y * ICON_HEIGHT as f32).round() as usize;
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
            assert!(visible(&icons), "empty icon {id}");
            if is_block_id(id) {
                assert!(visible(&blocks), "empty block {id}");
            }
        }
    }
}
