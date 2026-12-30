//! Read a one-block-thick slice without changing streaming, lighting or simulation.
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use bevy_egui::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use std::{collections::HashMap, sync::Arc};
use voxorb_core::{
    block_ids::{block, is_leaves_block},
    blocks::block_def,
    terrain_common::HEIGHT_USIZE,
    world::{Chunk, ChunkKey, World},
};

use super::{View, CAVE, DEEP, LAVA, ROCK, WATER};

type Preview = HashMap<ChunkKey, Vec<u8>>;

#[derive(Default)]
pub(super) struct Scan {
    pending: Option<Task<Preview>>,
    preview: Preview,
    image: Option<Section>,
}

pub(super) struct Section {
    pub view: View,
    pub texture: TextureHandle,
    pixels: Arc<ColorImage>,
    pub blocks: Vec<u8>,
    pub height: usize,
}

impl Scan {
    pub fn read(&mut self, ctx: &Context, world: &World, view: View) -> Option<&Section> {
        if self.image.as_ref().is_some_and(|s| s.view == view) {
            return self.image.as_ref();
        }
        // Only one batch is in flight. After a drag, use whatever is still
        // relevant and always compose the picture for the latest selection.
        if let Some(task) = &mut self.pending {
            self.preview.extend(block_on(poll_once(task))?);
            self.pending = None;
        }
        let mut keys = Vec::new();
        for col in 0..view.span {
            let key = column(world, view, col).0;
            if keys.last() != Some(&key) && !world.chunks.contains_key(&key) {
                keys.push(key);
            }
        }
        self.preview.retain(|key, _| keys.contains(key));
        keys.retain(|key| !self.preview.contains_key(key));
        if !keys.is_empty() {
            let terrain = world.terrain.clone();
            self.pending = Some(AsyncComputeTaskPool::get().spawn(async move {
                keys.into_iter()
                    .map(|(x, z)| ((x, z), terrain.generate_chunk(x, z).data))
                    .collect()
            }));
            return None;
        }
        let (blocks, height) = sample(world, view, &mut self.preview);
        let pixels = Arc::new(paint(&blocks, view.span as usize, height));
        let texture = ctx.load_texture(
            "terrain-section",
            bevy_egui::egui::ImageData::Color(pixels.clone()),
            TextureOptions::NEAREST,
        );
        self.image = Some(Section {
            view,
            blocks,
            pixels,
            texture,
            height,
        });
        self.image.as_ref()
    }

    pub fn into_display(self) -> Option<bevy::prelude::Image> {
        use bevy::{
            image::ImageSampler,
            prelude::Image,
            render::{
                render_asset::RenderAssetUsages,
                render_resource::{Extent3d, TextureDimension, TextureFormat},
            },
        };
        let pixels = self.image?.pixels;
        let mut image = Image::new(
            Extent3d {
                width: pixels.width() as u32,
                height: pixels.height() as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_array())
                .collect(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        Some(image)
    }
}

fn column(world: &World, view: View, col: i32) -> (ChunkKey, usize, usize) {
    let [x, z] = view.position(col);
    let (x, z) = world.canonical_xz(x, z);
    World::chunk_of(x, z)
}

// Store the grid in world order (Y=0 first). Trim only empty sky.
fn sample(world: &World, view: View, preview: &mut Preview) -> (Vec<u8>, usize) {
    for (&key, data) in preview.iter_mut() {
        world.apply_chunk_edits(key, data);
    }
    let width = view.span as usize;
    let mut blocks = vec![block::AIR; width * HEIGHT_USIZE];
    let mut top = 0;
    for col in 0..width {
        let (key, lx, lz) = column(world, view, col as i32);
        let data = world
            .chunks
            .get(&key)
            .map_or_else(|| &preview[&key], |chunk| &chunk.data);
        for y in 0..HEIGHT_USIZE {
            let id = data[Chunk::idx(lx, y, lz)];
            blocks[y * width + col] = id;
            if id != block::AIR {
                top = top.max(y);
            }
        }
    }
    let height = (top + 10).next_multiple_of(16).min(HEIGHT_USIZE);
    blocks.truncate(width * height);
    (blocks, height)
}

fn paint(blocks: &[u8], width: usize, height: usize) -> ColorImage {
    let mut image = ColorImage::new([width, height], Color32::BLACK);
    for x in 0..width {
        let mut sky = true;
        for row in 0..height {
            let id = blocks[(height - 1 - row) * width + x];
            let color = match id {
                block::AIR if sky => Color32::from_rgb(167, 210, 231),
                block::AIR => CAVE,
                id if voxorb_core::block_ids::is_water(id) => WATER,
                block::LAVA => LAVA,
                block::MAGMA_BLOCK => Color32::from_rgb(173, 73, 36),
                block::BEDROCK => Color32::from_rgb(16, 25, 36),
                block::STONE => ROCK,
                block::DEEPSLATE => DEEP,
                block::BASALT => Color32::from_rgb(53, 67, 83),
                block::GRAVEL => Color32::from_rgb(90, 105, 124),
                _ => {
                    let [r, g, b] = block_def(id).top_color;
                    Color32::from_rgb(r, g, b)
                }
            };
            if sky && id != block::AIR && !is_leaves_block(id) && !block_def(id).cross {
                sky = false;
            }
            image.pixels[row * width + x] = color;
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::planets::{create_planet, PlanetTerrain, PlanetType, Richness};

    #[test]
    fn scans_match_loaded_blocks_and_remote_edits_across_chart_edges() {
        let config = create_planet(PlanetType::Life, Richness::Normal, None);
        for axis in [0, 1] {
            let mut world = World::new(PlanetTerrain::new(12345, config, Some(1024)));
            let mut view = View {
                center: [-7, -9],
                span: 33,
                axis,
            };
            view.center[axis] = 512;
            let [x, z] = view.position(0);
            world.ensure_chunk(x.div_euclid(16), z.div_euclid(16));
            world.set_block(x, 199, z, block::GLASS, 0);
            let [x, z] = view.position(32);
            world.set_block(x, 246, z, block::WATER, 0);
            let mut preview = Preview::new();
            for col in 0..view.span {
                let key = column(&world, view, col).0;
                if !world.chunks.contains_key(&key) {
                    preview
                        .entry(key)
                        .or_insert_with(|| world.terrain.generate_chunk(key.0, key.1).data);
                }
            }
            let (blocks, height) = sample(&world, view, &mut preview);
            assert_eq!(world.chunks.len(), 1);
            assert_eq!(height, HEIGHT_USIZE);
            assert_eq!(blocks[199 * 33], block::GLASS);
            assert_eq!(blocks[246 * 33 + 32], block::WATER);
            for col in 0..view.span {
                let [x, z] = view.position(col);
                world.ensure_chunk(x.div_euclid(16), z.div_euclid(16));
                for y in 0..height {
                    assert_eq!(
                        blocks[y * 33 + col as usize],
                        world.get_block_raw(x, y as i32, z)
                    );
                }
            }
        }
    }

    #[test]
    fn sky_caves_and_fluids_display_in_vertical_order() {
        let grid = [
            block::LAVA,
            block::AIR,
            block::DEEPSLATE,
            block::WATER,
            block::STONE,
            block::AIR,
        ];
        let image = paint(&grid, 1, 6);
        assert_ne!(image.pixels[0], CAVE);
        assert_eq!(image.pixels[1..], [ROCK, WATER, DEEP, CAVE, LAVA]);
    }
}
