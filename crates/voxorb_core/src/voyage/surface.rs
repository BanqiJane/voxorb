//! The per-body terrain is independent of the galaxy-wide traveler.
use super::*;
use crate::block_ids::{is_block_id, is_item_id};
use crate::blocks::item_def;
use crate::container::CONTAINER_SLOTS;
use crate::inventory::{HOTBAR_SIZE, INVENTORY_SIZE};
use crate::player::PlayerState;
use crate::terrain_common::{CHUNK, HEIGHT};
use crate::world::{BlockPos, World};

pub(super) fn chunk_cell(key: &str, cell: &str) -> Option<BlockPos> {
    let (cx, cz) = key.split_once('|')?;
    let (cx, cz) = (cx.parse::<i32>().ok()?, cz.parse::<i32>().ok()?);
    let (x, y, z) = block_position(cell)?;
    if !(0..CHUNK).contains(&x) || !(0..CHUNK).contains(&z) {
        return None;
    }
    Some((
        cx.checked_mul(CHUNK)?.checked_add(x)?,
        y,
        cz.checked_mul(CHUNK)?.checked_add(z)?,
    ))
}

fn block_position(s: &str) -> Option<BlockPos> {
    let (x, rest) = s.split_once(',')?;
    let (y, z) = rest.split_once(',')?;
    let y = y.parse().ok()?;
    if !(0..HEIGHT).contains(&y) {
        return None;
    }
    Some((x.parse().ok()?, y, z.parse().ok()?))
}

fn normalized(stack: &ItemStack) -> Option<ItemStack> {
    if stack.id == 0
        || !is_block_id(stack.id) && !is_item_id(stack.id)
        || stack.count == 0
        || stack.dur == Some(0)
    {
        return None;
    }
    let mut normalized = ItemStack::new(stack.id, stack.count, stack.dur);
    if crate::mobs::FishSpecies::from_bucket(stack.id).is_some() {
        normalized.fish_age_ms = stack.fish_age_ms;
        normalized.fish_cooldown_ms = stack.fish_cooldown_ms;
    }
    Some(normalized)
}

impl TravelerSave {
    pub fn capture<'a>(
        player: &PlayerState,
        settings: &Settings,
        pending: impl Iterator<Item = &'a ItemStack>,
    ) -> Self {
        let mut inv = player.inventory.clone();
        let mut overflow = Vec::new();
        for stack in pending {
            let left = inv.add_stack(stack);
            if left > 0 {
                overflow.push(stack.clone_with_count(left));
            }
        }
        Self {
            wardrobe: player.wardrobe,
            inventory: inv.slots,
            armor: inv.armor,
            hp: player.hp,
            air: player.air,
            gamemode: player.mode,
            selected_slot: player.selected_slot,
            settings: settings.clone(),
            overflow,
        }
    }

    pub fn restore(&self, player: &mut PlayerState) {
        player.wardrobe = self.wardrobe;
        let inv = &mut player.inventory;
        inv.slots = self
            .inventory
            .iter()
            .take(INVENTORY_SIZE)
            .map(|slot| slot.as_ref().and_then(normalized))
            .collect();
        inv.slots.resize(INVENTORY_SIZE, None);
        inv.normalize();
        inv.armor = std::array::from_fn(|i| {
            let stack = normalized(self.armor[i].as_ref()?)?;
            (item_def(stack.id)?.armor_slot? as usize == i).then(|| stack.clone_with_count(1))
        });
        player.hp = self.hp.clamp(1, player.max_hp);
        player.air = self.air.clamp(0.0, player.air_max);
        player.set_mode(self.gamemode);
        player.selected_slot = self.selected_slot.min(HOTBAR_SIZE - 1);
    }
}

impl SurfaceSave {
    pub fn capture(world: &World, boats: &[Boat], player: &PlayerState, time: f64) -> Self {
        let size = world.terrain.surface_size.unwrap_or_default() as f64;
        let (x, z, polar_chart) = encode_surface_position(player.x as f64, player.z as f64, size);
        let edits = world
            .edits
            .iter()
            .map(|(&(cx, cz), cells)| {
                let cells = cells
                    .iter()
                    .map(|(&(lx, y, lz), &id)| (format!("{lx},{y},{lz}"), id))
                    .collect();
                (format!("{cx}|{cz}"), cells)
            })
            .collect();
        let key = |&(x, y, z): &BlockPos| format!("{x},{y},{z}");
        Self {
            time,
            region_visits: world.region_visits.clone(),
            edits,
            meta: world.meta.iter().map(|(p, &m)| (key(p), m)).collect(),
            containers: world
                .containers
                .iter()
                .map(|(p, c)| (key(p), c.clone()))
                .collect(),
            signs: world
                .signs
                .iter()
                .map(|(p, s)| (key(p), s.clone()))
                .collect(),
            persistent_leaves: world.persistent_leaves.iter().map(key).collect(),
            planted: world.planted.iter().map(|(&p, &part)| (p, part)).collect(),
            bone_meal_uses: world.bone_meal_uses,
            forest: world.terrain.forest.snapshot(),
            growing: world.growing.iter().map(|(&p, &tree)| (p, tree)).collect(),
            boats: boats.to_vec(),
            kept_fish: Vec::new(),
            kept_animals: Vec::new(),
            shorn_sheep: Vec::new(),
            map_marker: world.map_marker,
            player: Some(SurfacePlayerPose {
                x,
                y: player.y as f64,
                z,
                yaw: player.yaw as f64,
                pitch: player.pitch as f64,
                roll: player.roll as f64,
                // The last movement substep can carry a rising player under a new ceiling.
                stance: player.fitting_stance(world, player.stance == Stance::Crouching),
                polar_chart,
                flying: player.flying,
                auto_land: player.auto_land,
            }),
        }
    }

    /// Restore before generating the first chunk. Never use untrusted cell indices to address a chunk.
    pub fn restore_world(&self, world: &mut World) {
        world.restore_region_visits(&self.region_visits);
        for (key, cells) in &self.edits {
            for (cell, &id) in cells {
                if !is_block_id(id.into()) {
                    continue;
                }
                let Some((x, y, z)) = chunk_cell(key, cell) else {
                    continue;
                };
                let (x, z) = world.canonical_xz(x, z);
                // Saplings saved before growth clocks existed start at stage one.
                if crate::block_ids::is_sapling_block(id) {
                    world
                        .growing
                        .insert((x, y, z), crate::growth::GrowingTree::new(id));
                }
                let (chunk, lx, lz) = World::chunk_of(x, z);
                world
                    .edits
                    .entry(chunk)
                    .or_default()
                    .insert((lx as u8, y as u16, lz as u8), id);
            }
        }
        let size = world.terrain.surface_size.unwrap_or_default();
        let pos = |s: &str| {
            let (x, y, z) = block_position(s)?;
            let cell = crate::surface_topology::surface_block(x, z, size);
            Some((cell.x, y, cell.z))
        };
        world.meta = self
            .meta
            .iter()
            .filter_map(|(k, &m)| Some((pos(k)?, m)))
            .collect();
        world.signs = self
            .signs
            .iter()
            .filter_map(|(k, s)| Some((pos(k)?, s.clone())))
            .collect();
        world.containers = self
            .containers
            .iter()
            .filter_map(|(k, c)| {
                let mut slots: Vec<_> = c
                    .slots
                    .iter()
                    .take(CONTAINER_SLOTS)
                    .map(|s| s.as_ref().and_then(normalized))
                    .collect();
                slots.resize(CONTAINER_SLOTS, None);
                Some((pos(k)?, Container { slots }))
            })
            .collect();
        world.planted = self
            .planted
            .iter()
            .copied()
            .filter(|&((_, y, _), part)| (1..HEIGHT).contains(&y) && (1..=y).contains(&part.base.1))
            .collect();
        world.bone_meal_uses = self.bone_meal_uses;
        world.terrain.forest.restore(&self.forest);
        for &(base, tree) in &self.growing {
            if world.growing.contains_key(&base)
                || world
                    .planted
                    .get(&base)
                    .is_some_and(|part| part.base == base)
            {
                world.growing.insert(base, tree.restore_clock());
            }
        }
        world.persistent_leaves = self
            .persistent_leaves
            .iter()
            .filter_map(|s| pos(s))
            .collect();
        if let Some(marker) = self.map_marker {
            let (x, z) = world.canonical_xz(marker.x, marker.z);
            world.map_marker = Some(SurfaceMarker { x, z });
        }
    }

    pub fn restore_pose(&self, player: &mut PlayerState, size: i32) {
        let Some(p) = &self.player else {
            return;
        };
        let (x, z) = decode_surface_position(p.x, p.z, p.polar_chart, size as f64);
        if [x, z, p.y, p.yaw, p.pitch, p.roll]
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 1.0e9)
        {
            return;
        }
        player.x = x as f32;
        player.y = p.y as f32;
        player.z = z as f32;
        player.yaw = p.yaw as f32;
        player.pitch = (p.pitch as f32).clamp(-1.55, 1.55);
        player.roll = p.roll as f32;
        player.flying = p.flying || player.mode == GameMode::Spectator;
        player.restore_stance(if player.mode == GameMode::Spectator {
            Stance::Standing
        } else {
            p.stance
        });
        player.auto_land = p.auto_land && player.in_shuttle();
    }
}
