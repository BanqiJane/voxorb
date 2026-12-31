//! Crafting & smelting recipes, 2x2 / 3x3 pattern matching, and recipe book categories.

use crate::block_ids::{block, item, LOG_BLOCKS};
use crate::blocks::{max_stack_size, ItemStack};
use crate::dyes::{Dye, FLOWERS};
use crate::inventory::Inventory;
use crate::shapes::BlockAccess;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const RECIPE_CATEGORIES: [&str; 8] = [
    "全部", "建筑", "工具", "装备", "食物", "材料", "熔炼", "染色",
];

#[derive(Debug, Clone)]
pub enum RecipeKind {
    Shapeless {
        ingredients: Vec<(u16, u32)>,
    },
    Shaped {
        width: usize,
        height: usize,
        pattern: Vec<Vec<Option<u16>>>,
        mirrored: Vec<Vec<Option<u16>>>,
    },
    Smelt {
        input: (u16, u32),
        fuel: (u16, u32),
    },
}

#[derive(Debug, Clone)]
pub struct Recipe {
    pub output_id: u16,
    pub output_count: u32,
    pub categories: Vec<&'static str>,
    pub kind: RecipeKind,
}

impl Recipe {
    pub fn is_smelt(&self) -> bool {
        matches!(self.kind, RecipeKind::Smelt { .. })
    }

    pub fn fits_grid(&self, size: usize) -> bool {
        if !(2..=3).contains(&size) {
            return false;
        }
        match &self.kind {
            RecipeKind::Smelt { .. } => false,
            RecipeKind::Shapeless { ingredients } => {
                let total: u32 = ingredients.iter().map(|(_, c)| *c).sum();
                (total as usize) <= size * size
            }
            RecipeKind::Shaped { width, height, .. } => *width <= size && *height <= size,
        }
    }

    pub fn ingredients(&self) -> Vec<(u16, u32)> {
        match &self.kind {
            RecipeKind::Shapeless { ingredients } => ingredients.clone(),
            RecipeKind::Shaped { pattern, .. } => {
                let mut counts: HashMap<u16, u32> = HashMap::new();
                for row in pattern {
                    for cell in row.iter().flatten() {
                        *counts.entry(*cell).or_insert(0) += 1;
                    }
                }
                let mut v: Vec<(u16, u32)> = counts.into_iter().collect();
                v.sort_by_key(|(id, _)| *id);
                v
            }
            RecipeKind::Smelt { input, fuel } => vec![*input, *fuel],
        }
    }
}

fn build_shaped(
    rows: &[&str],
    keys: &[(char, u16)],
    output_id: u16,
    output_count: u32,
    categories: &[&'static str],
) -> Recipe {
    let key_map: HashMap<char, u16> = keys.iter().copied().collect();
    let raw: Vec<Vec<Option<u16>>> = rows
        .iter()
        .map(|r| {
            r.chars()
                .map(|ch| {
                    if ch == ' ' {
                        None
                    } else {
                        key_map.get(&ch).copied()
                    }
                })
                .collect()
        })
        .collect();

    // Trim outer empty rows/cols
    let mut min_r = raw.len();
    let mut max_r = 0;
    let mut min_c = usize::MAX;
    let mut max_c = 0;
    for (r, row) in raw.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.is_some() {
                min_r = min_r.min(r);
                max_r = max_r.max(r);
                min_c = min_c.min(c);
                max_c = max_c.max(c);
            }
        }
    }
    let height = max_r - min_r + 1;
    let width = max_c - min_c + 1;
    let mut pattern = Vec::with_capacity(height);
    let mut mirrored = Vec::with_capacity(height);
    for source in &raw[min_r..=max_r] {
        let mut row = Vec::with_capacity(width);
        for c in min_c..=max_c {
            row.push(source.get(c).copied().flatten());
        }
        let mut mrow = row.clone();
        mrow.reverse();
        pattern.push(row);
        mirrored.push(mrow);
    }

    Recipe {
        output_id,
        output_count,
        categories: categories.to_vec(),
        kind: RecipeKind::Shaped {
            width,
            height,
            pattern,
            mirrored,
        },
    }
}

fn build_shapeless(
    ingredients: &[(u16, u32)],
    output_id: u16,
    output_count: u32,
    categories: &[&'static str],
) -> Recipe {
    Recipe {
        output_id,
        output_count,
        categories: categories.to_vec(),
        kind: RecipeKind::Shapeless {
            ingredients: ingredients.to_vec(),
        },
    }
}

fn build_smelt(input_id: u16, output_id: u16, categories: &[&'static str]) -> Recipe {
    Recipe {
        output_id,
        output_count: 4,
        categories: categories.to_vec(),
        kind: RecipeKind::Smelt {
            input: (input_id, 4),
            fuel: (item::COAL, 1),
        },
    }
}

fn add_dye_recipes(recipes: &mut Vec<Recipe>) {
    use Dye::*;
    let materials = &["材料", "染色"];
    let building = &["建筑", "染色"];
    recipes.push(build_shapeless(
        &[(block::LIMESTONE.into(), 1), (block::CLAY.into(), 1)],
        block::CEMENT.into(),
        2,
        building,
    ));

    let sources = FLOWERS.into_iter().map(|(id, _, dye)| (u16::from(id), dye));
    for (source, dye) in sources.chain([
        (item::INK_SAC, Black),
        (block::CACTUS.into(), Green),
        (item::BONE_MEAL, White),
        (item::LEATHER, Brown),
        (block::LOTUS_FLOWER.into(), Pink),
        (block::WATER_HYACINTH.into(), Purple),
        (block::CORAL.into(), Red),
        (block::FAN_CORAL.into(), Magenta),
    ]) {
        recipes.push(build_shapeless(&[(source, 1)], dye.item(), 1, materials));
    }
    for (a, b, result) in [
        (Black, White, Gray),
        (Gray, White, LightGray),
        (Red, Yellow, Orange),
        (Red, White, Pink),
        (Blue, White, LightBlue),
        (Green, White, Lime),
        (Blue, Green, Cyan),
        (Blue, Red, Purple),
        (Pink, Purple, Magenta),
    ] {
        recipes.push(build_shapeless(
            &[(a.item(), 1), (b.item(), 1)],
            result.item(),
            2,
            materials,
        ));
    }
    for dye in Dye::ALL {
        for (base, result) in [(block::GLASS, dye.glass()), (block::CEMENT, dye.cement())] {
            recipes.push(build_shapeless(
                &[(base.into(), 1), (dye.item(), 1)],
                result.into(),
                1,
                building,
            ));
        }
    }
}

pub fn all_recipes() -> &'static [Recipe] {
    static RECIPES: OnceLock<Vec<Recipe>> = OnceLock::new();
    RECIPES.get_or_init(|| {
        let mut r = Vec::with_capacity(144);

        // Shapeless
        for log in LOG_BLOCKS {
            r.push(build_shapeless(
                &[(log as u16, 1)],
                block::PLANKS as u16,
                4,
                &["材料"],
            ));
        }
        r.push(build_shapeless(
            &[(item::BONE, 1)],
            item::BONE_MEAL,
            3,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(item::LEATHER, 1), (block::PLANKS as u16, 3)],
            item::BOOK,
            1,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(block::IRON_BLOCK as u16, 1)],
            item::IRON_INGOT,
            9,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(item::IRON_INGOT, 1)],
            item::IRON_NUGGET,
            9,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(item::IRON_NUGGET, 9)],
            item::IRON_INGOT,
            1,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(block::COPPER_BLOCK as u16, 1)],
            item::COPPER_INGOT,
            9,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(block::ALUMINUM_BLOCK as u16, 1)],
            item::ALUMINUM_INGOT,
            9,
            &["材料"],
        ));
        r.push(build_shapeless(
            &[(item::WHEAT, 3)],
            item::BREAD,
            1,
            &["食物"],
        ));

        // Shaped building & utility
        let p = block::PLANKS as u16;
        let c = block::COBBLE as u16;
        let s = item::STICK;
        let ir = item::IRON_INGOT;

        r.push(build_shaped(&["X", "X"], &[('X', p)], s, 4, &["材料"]));
        r.push(build_shaped(
            &["XX", "XX"],
            &[('X', p)],
            block::CRAFTING_TABLE as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX", "X X", "XXX"],
            &[('X', c)],
            block::FURNACE as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XX", "XX"],
            &[('X', c)],
            block::STONE_BRICKS as u16,
            4,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX"],
            &[('X', block::SNOW as u16)],
            block::SNOW_LAYER as u16,
            6,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["C", "S"],
            &[('C', item::COAL), ('S', s)],
            block::TORCH as u16,
            4,
            &["建筑"],
        ));
        r.push(build_shaped(
            &[" G ", "GCG", " G "],
            &[('G', block::GLASS as u16), ('C', item::COAL)],
            block::LAMP_OFF as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX"],
            &[('X', p)],
            block::OAK_SLAB as u16,
            6,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["X  ", "XX ", "XXX"],
            &[('X', p)],
            block::OAK_STAIRS as u16,
            4,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XSX", "XSX"],
            &[('X', p), ('S', s)],
            block::OAK_FENCE as u16,
            3,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["SXS", "SXS"],
            &[('X', p), ('S', s)],
            block::OAK_FENCE_GATE as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XX", "XX", "XX"],
            &[('X', p)],
            block::OAK_DOOR as u16,
            3,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX", "XXX"],
            &[('X', p)],
            block::OAK_TRAPDOOR as u16,
            2,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX", "X X", "XXX"],
            &[('X', p)],
            block::CHEST as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XSX", "X X", "XSX"],
            &[('X', p), ('S', block::OAK_SLAB as u16)],
            block::BARREL as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX", "XXX", " S "],
            &[('X', p), ('S', s)],
            block::SIGN as u16,
            3,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XXX", "BBB", "XXX"],
            &[('X', p), ('B', item::BOOK)],
            block::BOOKSHELF as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["   ", "X X", " X "],
            &[('X', p)],
            item::WOOD_BUCKET,
            1,
            &["工具"],
        ));
        // Three planks yield a bowl only if neither the horizontal slab nor the V-shaped bucket matched.
        r.push(build_shapeless(&[(p, 3)], item::BOWL, 4, &["材料"]));
        r.push(build_shaped(
            &["X X", "XXX"],
            &[('X', p)],
            item::BOAT,
            1,
            &["工具"],
        ));

        // Metal blocks & iron building
        r.push(build_shaped(
            &["XXX", "XXX", "XXX"],
            &[('X', ir)],
            block::IRON_BLOCK as u16,
            1,
            &["建筑", "材料"],
        ));
        r.push(build_shaped(
            &["XXX", "XXX", "XXX"],
            &[('X', item::COPPER_INGOT)],
            block::COPPER_BLOCK as u16,
            1,
            &["建筑", "材料"],
        ));
        r.push(build_shaped(
            &["XXX", "XXX", "XXX"],
            &[('X', item::ALUMINUM_INGOT)],
            block::ALUMINUM_BLOCK as u16,
            1,
            &["建筑", "材料"],
        ));
        r.push(build_shaped(
            &["XXX", "XXX"],
            &[('X', ir)],
            block::IRON_BARS as u16,
            16,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XX", "XX", "XX"],
            &[('X', ir)],
            block::IRON_DOOR as u16,
            3,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["XX", "XX"],
            &[('X', ir)],
            block::IRON_TRAPDOOR as u16,
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &["   ", "X X", " X "],
            &[('X', ir)],
            item::IRON_BUCKET,
            1,
            &["工具"],
        ));

        r.push(build_shaped(
            &["AGA", "CGC", "AIA"],
            &[
                ('A', item::ALUMINUM_INGOT),
                ('G', block::GLASS as u16),
                ('C', item::COPPER_INGOT),
                ('I', ir),
            ],
            item::TERRAIN_SCANNER,
            1,
            &["工具"],
        ));
        r.push(build_shaped(
            &["AGA", "CGC", "AFA"],
            &[
                ('A', item::ALUMINUM_INGOT),
                ('G', block::GLASS as u16),
                ('C', item::COPPER_INGOT),
                ('F', item::FEATHER),
            ],
            item::WEATHER_FORECASTER,
            1,
            &["工具"],
        ));

        // Armor
        r.push(build_shaped(
            &["XXX", "X X"],
            &[('X', ir)],
            item::IRON_HELMET,
            1,
            &["装备"],
        ));
        r.push(build_shaped(
            &["X X", "XXX", "XXX"],
            &[('X', ir)],
            item::IRON_CHESTPLATE,
            1,
            &["装备"],
        ));
        r.push(build_shaped(
            &["XXX", "X X", "X X"],
            &[('X', ir)],
            item::IRON_LEGGINGS,
            1,
            &["装备"],
        ));
        r.push(build_shaped(
            &["X X", "X X"],
            &[('X', ir)],
            item::IRON_BOOTS,
            1,
            &["装备"],
        ));

        // Tool sets
        let tool_tiers = [
            (
                p,
                item::WOOD_PICKAXE,
                item::WOOD_AXE,
                item::WOOD_SHOVEL,
                item::WOOD_SWORD,
                item::WOOD_HOE,
            ),
            (
                c,
                item::STONE_PICKAXE,
                item::STONE_AXE,
                item::STONE_SHOVEL,
                item::STONE_SWORD,
                item::STONE_HOE,
            ),
            (
                ir,
                item::IRON_PICKAXE,
                item::IRON_AXE,
                item::IRON_SHOVEL,
                item::IRON_SWORD,
                item::IRON_HOE,
            ),
            (
                item::DIAMOND,
                item::DIAMOND_PICKAXE,
                item::DIAMOND_AXE,
                item::DIAMOND_SHOVEL,
                item::DIAMOND_SWORD,
                item::DIAMOND_HOE,
            ),
        ];
        for (mat, pick, axe, shovel, sword, hoe) in tool_tiers {
            r.push(build_shaped(
                &["XXX", " S ", " S "],
                &[('X', mat), ('S', s)],
                pick,
                1,
                &["工具"],
            ));
            r.push(build_shaped(
                &["XX", "XS", " S"],
                &[('X', mat), ('S', s)],
                axe,
                1,
                &["工具"],
            ));
            r.push(build_shaped(
                &["X", "S", "S"],
                &[('X', mat), ('S', s)],
                shovel,
                1,
                &["工具"],
            ));
            r.push(build_shaped(
                &["X", "X", "S"],
                &[('X', mat), ('S', s)],
                sword,
                1,
                &["工具"],
            ));
            r.push(build_shaped(
                &["XX", " S", " S"],
                &[('X', mat), ('S', s)],
                hoe,
                1,
                &["工具"],
            ));
        }

        // Smelting
        r.push(build_smelt(
            block::IRON_ORE as u16,
            item::IRON_INGOT,
            &["材料", "熔炼"],
        ));
        r.push(build_smelt(
            block::COPPER_ORE as u16,
            item::COPPER_INGOT,
            &["材料", "熔炼"],
        ));
        r.push(build_smelt(
            block::ALUMINUM_ORE as u16,
            item::ALUMINUM_INGOT,
            &["材料", "熔炼"],
        ));
        r.push(build_smelt(
            block::GOLD_ORE as u16,
            item::GOLD_INGOT,
            &["材料", "熔炼"],
        ));
        r.push(build_smelt(
            block::SAND as u16,
            block::GLASS as u16,
            &["建筑", "熔炼"],
        ));
        r.push(build_smelt(
            block::COBBLE as u16,
            block::STONE as u16,
            &["建筑", "熔炼"],
        ));
        r.push(build_smelt(
            item::PORK,
            item::COOKED_PORK,
            &["食物", "熔炼"],
        ));
        r.push(build_smelt(item::BEEF, item::STEAK, &["食物", "熔炼"]));
        r.push(build_smelt(
            item::MUTTON,
            item::COOKED_MUTTON,
            &["食物", "熔炼"],
        ));
        r.push(build_smelt(
            item::CHICKEN,
            item::COOKED_CHICKEN,
            &["食物", "熔炼"],
        ));
        r.push(build_smelt(
            item::DUCK,
            item::COOKED_DUCK,
            &["食物", "熔炼"],
        ));
        r.push(build_smelt(
            item::GOOSE,
            item::COOKED_GOOSE,
            &["食物", "熔炼"],
        ));

        add_dye_recipes(&mut r);
        r
    })
}

/// Match a `size x size` grid stored in `craft` with stride 3 (`craft[y * 3 + x]`).
pub fn find_matching_recipe(
    craft: &[Option<ItemStack>; 9],
    size: usize,
) -> Option<&'static Recipe> {
    if !(2..=3).contains(&size) {
        return None;
    }
    let mut non_empty: Vec<(usize, usize, u16)> = Vec::new();
    for y in 0..size {
        for x in 0..size {
            if let Some(st) = &craft[y * 3 + x] {
                if st.count > 0 {
                    non_empty.push((x, y, st.id));
                }
            }
        }
    }
    if non_empty.is_empty() {
        return None;
    }

    let mut min_x = size;
    let mut max_x = 0;
    let mut min_y = size;
    let mut max_y = 0;
    let mut flat_ids: Vec<u16> = Vec::with_capacity(non_empty.len());
    for &(x, y, id) in &non_empty {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        flat_ids.push(id);
    }
    flat_ids.sort_unstable();
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;

    for recipe in all_recipes() {
        match &recipe.kind {
            RecipeKind::Smelt { .. } => continue,
            RecipeKind::Shapeless { ingredients } => {
                let mut need = Vec::new();
                for &(id, cnt) in ingredients {
                    for _ in 0..cnt {
                        need.push(id);
                    }
                }
                need.sort_unstable();
                if need == flat_ids {
                    return Some(recipe);
                }
            }
            RecipeKind::Shaped {
                width,
                height,
                pattern,
                mirrored,
            } => {
                if bw != *width || bh != *height {
                    continue;
                }
                let matches_pat = |pat: &[Vec<Option<u16>>]| -> bool {
                    for r in 0..bh {
                        for c in 0..bw {
                            let got = craft[(min_y + r) * 3 + (min_x + c)]
                                .as_ref()
                                .filter(|s| s.count > 0)
                                .map(|s| s.id);
                            if got != pat[r][c] {
                                return false;
                            }
                        }
                    }
                    true
                };
                if matches_pat(pattern) || matches_pat(mirrored) {
                    return Some(recipe);
                }
            }
        }
    }
    None
}

pub type CraftGrid = [Option<ItemStack>; 9];

pub fn near_furnace(world: &impl BlockAccess, x: f32, y: f32, z: f32) -> bool {
    let (x, y, z) = (x.floor() as i32, (y + 1.0).floor() as i32, z.floor() as i32);
    (-4..=4).any(|dx| {
        (-4..=4)
            .any(|dy| (-4..=4).any(|dz| world.get_block(x + dx, y + dy, z + dz) == block::FURNACE))
    })
}

impl Recipe {
    /// The inventory UI uses the same rules as the actions themselves.
    pub fn available(
        &self,
        inv: &Inventory,
        grid: &CraftGrid,
        size: usize,
        furnace: bool,
    ) -> Result<(), &'static str> {
        if self.is_smelt() {
            if !furnace {
                return Err("需要靠近熔炉");
            }
            if inv.capacity_for(self.output_id) < self.output_count {
                return Err("物品栏已满");
            }
        } else if !self.fits_grid(size) {
            return Err("需要 3×3 工作台");
        }
        for (id, count) in self.ingredients() {
            let mut have = inv.count_of(id);
            if !self.is_smelt() {
                have += grid
                    .iter()
                    .flatten()
                    .filter(|s| s.id == id)
                    .map(|s| s.count)
                    .sum::<u32>();
            } else if id == item::COAL {
                have += inv.count_of(item::IRON_BUCKET_LAVA);
            }
            if have < count {
                return Err("材料不足");
            }
        }
        Ok(())
    }

    /// Reuse ingredients already on the grid. Commit the new layout only if all
    /// remaining items can go back into the bag, even when it is almost full.
    pub fn fill_grid(
        &self,
        inv: &mut Inventory,
        grid: &mut CraftGrid,
        size: usize,
    ) -> Result<(), &'static str> {
        self.available(inv, grid, size, false)?;
        let mut layout = [None; 9];
        match &self.kind {
            RecipeKind::Shaped { pattern, .. } => {
                for (row, values) in pattern.iter().enumerate() {
                    for (col, id) in values.iter().enumerate() {
                        layout[3 * row + col] = *id;
                    }
                }
            }
            RecipeKind::Shapeless { ingredients } => {
                // Fill columns first: three planks must not accidentally make a slab.
                let mut i = 0;
                for &(id, n) in ingredients {
                    for _ in 0..n {
                        layout[(i % size) * 3 + i / size] = Some(id);
                        i += 1;
                    }
                }
            }
            RecipeKind::Smelt { .. } => return Err("需要靠近熔炉"),
        }
        let mut next = inv.clone();
        let mut old = grid.clone();
        for id in layout.iter().flatten() {
            if let Some(st) = old
                .iter_mut()
                .flatten()
                .find(|st| st.id == *id && st.count > 0)
            {
                st.count -= 1;
            } else if next.consume(*id, 1) != 0 {
                return Err("材料不足");
            }
        }
        for st in old.iter().flatten() {
            if next.add_stack(st) > 0 {
                return Err("物品栏已满");
            }
        }
        *inv = next;
        *grid = layout.map(|id| id.map(|v| ItemStack::new(v, 1, None)));
        Ok(())
    }

    /// The original furnace consumes four inputs per batch. Coal takes priority
    /// over a lava bucket, which returns an empty iron bucket in the same slot.
    pub fn smelt(
        &self,
        inv: &mut Inventory,
        furnace: bool,
        bulk: bool,
    ) -> Result<u32, &'static str> {
        let RecipeKind::Smelt { input, fuel } = self.kind else {
            return Err("不是熔炼配方");
        };
        let mut produced = 0;
        for _ in 0..if bulk { 32 } else { 1 } {
            if let Err(msg) = self.available(inv, &Default::default(), 0, furnace) {
                return if produced > 0 { Ok(produced) } else { Err(msg) };
            }
            inv.consume(input.0, input.1);
            if inv.count_of(fuel.0) >= fuel.1 {
                inv.consume(fuel.0, fuel.1);
            } else {
                let bucket = inv
                    .slots
                    .iter_mut()
                    .flatten()
                    .find(|s| s.id == item::IRON_BUCKET_LAVA)
                    .expect("available checked bucket fuel");
                *bucket = ItemStack::new(item::IRON_BUCKET, 1, None);
            }
            inv.add(self.output_id, self.output_count, None);
            produced += self.output_count;
        }
        Ok(produced)
    }
}

fn use_grid(grid: &mut CraftGrid, size: usize) {
    for y in 0..size {
        for cell in &mut grid[3 * y..3 * y + size] {
            if let Some(st) = cell {
                if st.count <= 1 {
                    *cell = None;
                } else {
                    st.count -= 1;
                }
            }
        }
    }
}

/// A normal click takes the result onto the cursor. Shift+click crafts whole
/// batches into the inventory, automatically refilling only an empty grid.
pub fn take_result(
    inv: &mut Inventory,
    grid: &mut CraftGrid,
    size: usize,
    cursor: &mut Option<ItemStack>,
    bulk: bool,
) -> Result<u32, &'static str> {
    let r = find_matching_recipe(grid, size).ok_or("没有匹配的配方")?;
    let (id, n) = (r.output_id, r.output_count);
    if !bulk {
        match cursor {
            Some(s) if s.id == id && s.count + n <= max_stack_size(id) => s.count += n,
            None => *cursor = Some(ItemStack::new(id, n, None)),
            _ => return Err("请先放下手中的物品"),
        }
        use_grid(grid, size);
        return Ok(n);
    }
    let mut produced = 0;
    for _ in 0..128 {
        if inv.capacity_for(id) < n {
            break;
        }
        if grid.iter().all(Option::is_none) && r.fill_grid(inv, grid, size).is_err() {
            break;
        }
        if !find_matching_recipe(grid, size).is_some_and(|next| std::ptr::eq(next, r)) {
            break;
        }
        use_grid(grid, size);
        inv.add(id, n, None);
        produced += n;
    }
    if produced == 0 {
        Err("物品栏已满")
    } else {
        Ok(produced)
    }
}
