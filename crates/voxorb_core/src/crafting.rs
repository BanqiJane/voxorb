//! Crafting & smelting recipes, 2x2 / 3x3 pattern matching, and recipe book categories.

use crate::block_ids::{block, item, leaves_to_sapling, LEAVES_BLOCKS, LOG_BLOCKS, SAPLING_BLOCKS};
use crate::blocks::{item_def, max_stack_size, ItemStack, ToolKind};
use crate::dyes::{Dye, FLOWERS};
use crate::inventory::Inventory;
use crate::shapes::BlockAccess;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const RECIPE_CATEGORIES: [&str; 8] = [
    "全部", "建筑", "工具", "装备", "食物", "材料", "熔炼", "染色",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Station {
    Pocket,
    Workbench,
    Cutter,
    Mill,
}

impl Station {
    pub fn grid_size(self) -> usize {
        match self {
            Self::Pocket => 2,
            Self::Workbench | Self::Cutter => 3,
            Self::Mill => 1,
        }
    }

    pub fn for_block(id: u8) -> Option<Self> {
        match id {
            block::CRAFTING_TABLE => Some(Self::Workbench),
            block::CUTTER => Some(Self::Cutter),
            block::CROP_MILL => Some(Self::Mill),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Pocket => "随身合成",
            Self::Workbench => "工作台",
            Self::Cutter => "切割机",
            Self::Mill => "作物碾磨机",
        }
    }
}

#[derive(Debug, Clone)]
pub enum RecipeKind {
    /// One log of any species, using one point of an axe's durability.
    SplitLog,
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
    pub station: Station,
    pocket_only: bool,
    pub output_id: u16,
    pub output_count: u32,
    pub categories: Vec<&'static str>,
    pub kind: RecipeKind,
}

impl Recipe {
    pub fn is_smelt(&self) -> bool {
        matches!(self.kind, RecipeKind::Smelt { .. })
    }

    fn at(mut self, station: Station) -> Self {
        self.station = station;
        self
    }

    fn pocket_only(mut self) -> Self {
        debug_assert_eq!(self.station, Station::Pocket);
        self.pocket_only = true;
        self
    }

    pub fn fits(&self, station: Station) -> bool {
        !self.is_smelt()
            && (station == self.station
                || (station == Station::Workbench
                    && self.station == Station::Pocket
                    && !self.pocket_only))
    }

    pub fn mill_chance(&self) -> Option<u8> {
        (self.station == Station::Mill).then_some(if self.output_id == item::SEEDS {
            60
        } else {
            15
        })
    }

    /// Resolve the two interchangeable ingredients from the grid first. The static
    /// ingredients list uses a flint axe and oak as the example in an empty bag.
    pub fn ingredients_for(&self, inv: &Inventory, grid: &CraftGrid) -> Vec<(u16, u32)> {
        if matches!(self.kind, RecipeKind::SplitLog) {
            let stacks = grid.iter().chain(&inv.slots).flatten();
            let axe = stacks
                .clone()
                .find(|s| usable_axe(s))
                .map_or(item::FLINT_AXE, |s| s.id);
            let log = stacks
                .clone()
                .find(|s| is_log(s.id))
                .map_or(block::LOG.into(), |s| s.id);
            return vec![(axe, 1), (log, 1)];
        }
        self.ingredients()
    }

    pub fn ingredients(&self) -> Vec<(u16, u32)> {
        match &self.kind {
            RecipeKind::SplitLog => vec![(item::FLINT_AXE, 1), (block::LOG.into(), 1)],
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

fn usable_axe(stack: &ItemStack) -> bool {
    stack.count == 1
        && stack.dur.is_some_and(|d| d > 0)
        && item_def(stack.id).is_some_and(|def| def.tool == Some(ToolKind::Axe))
}

fn split_slots(grid: &CraftGrid) -> Option<(usize, usize)> {
    // Pocket rows use the same three-cell stride as the workbench.
    let mut occupied = [0, 1, 3, 4]
        .into_iter()
        .filter_map(|i| grid[i].as_ref().filter(|s| s.count > 0).map(|s| (i, s)));
    let (a, first) = occupied.next()?;
    let (b, second) = occupied.next()?;
    if occupied.next().is_some() {
        return None;
    }
    if usable_axe(first) && is_log(second.id) {
        Some((a, b))
    } else if usable_axe(second) && is_log(first.id) {
        Some((b, a))
    } else {
        None
    }
}

fn is_log(id: u16) -> bool {
    u8::try_from(id).is_ok_and(|id| LOG_BLOCKS.contains(&id))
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
        pocket_only: false,
        station: if width > 2 || height > 2 {
            Station::Workbench
        } else {
            Station::Pocket
        },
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
        pocket_only: false,
        station: if ingredients.iter().map(|v| v.1).sum::<u32>() > 4 {
            Station::Workbench
        } else {
            Station::Pocket
        },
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
        pocket_only: false,
        station: Station::Pocket,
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
        let mut r = Vec::with_capacity(176);

        // Bootstrap woodworking without requiring the workbench it unlocks.
        let stone = u16::from(block::STONE);
        r.push(
            build_shaped(
                &["XX", "XS"],
                &[('X', item::FLINT), ('S', item::STICK)],
                item::FLINT_AXE,
                1,
                &["工具"],
            )
            .pocket_only(),
        );
        r.push(Recipe {
            station: Station::Pocket,
            pocket_only: true,
            output_id: block::PLANKS.into(),
            output_count: 4,
            categories: vec!["材料"],
            kind: RecipeKind::SplitLog,
        });
        r.push(
            build_shaped(
                &["XX", "XX"],
                &[('X', block::PLANKS.into())],
                block::CRAFTING_TABLE.into(),
                1,
                &["建筑"],
            )
            .pocket_only(),
        );

        // The first metal can be mined and smelted before cobblestone is available.
        r.push(build_shaped(
            &["XXX", " S ", " S "],
            &[('X', stone), ('S', item::STICK)],
            item::STONE_PICKAXE,
            1,
            &["工具"],
        ));
        r.push(build_shaped(
            &["XXX", "X X", "XXX"],
            &[('X', stone)],
            block::FURNACE.into(),
            1,
            &["建筑"],
        ));
        r.push(build_shaped(
            &[" I ", "XXX"],
            &[('I', item::IRON_INGOT), ('X', stone)],
            block::CUTTER.into(),
            1,
            &["建筑"],
        ));
        r.push(
            build_shapeless(
                &[(block::STONE.into(), 1)],
                block::COBBLE.into(),
                1,
                &["建筑", "材料"],
            )
            .at(Station::Cutter),
        );

        for log in LOG_BLOCKS {
            r.push(
                build_shapeless(&[(log as u16, 1)], block::PLANKS as u16, 4, &["材料"])
                    .at(Station::Cutter),
            );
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

        r.push(build_shaped(&["X", "X"], &[('X', p)], s, 4, &["材料"]).at(Station::Cutter));
        r.push(
            build_shaped(
                &["XX", "XX"],
                &[('X', p)],
                block::CRAFTING_TABLE as u16,
                1,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XXX", "X X", "XXX"],
                &[('X', c)],
                block::FURNACE as u16,
                1,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XX", "XX"],
                &[('X', c)],
                block::STONE_BRICKS as u16,
                4,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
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
        r.push(
            build_shaped(&["XXX"], &[('X', p)], block::OAK_SLAB as u16, 6, &["建筑"])
                .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["X  ", "XX ", "XXX"],
                &[('X', p)],
                block::OAK_STAIRS as u16,
                4,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XSX", "XSX"],
                &[('X', p), ('S', s)],
                block::OAK_FENCE as u16,
                3,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["SXS", "SXS"],
                &[('X', p), ('S', s)],
                block::OAK_FENCE_GATE as u16,
                1,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XX", "XX", "XX"],
                &[('X', p)],
                block::OAK_DOOR as u16,
                3,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XXX", "XXX"],
                &[('X', p)],
                block::OAK_TRAPDOOR as u16,
                2,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XXX", "X X", "XXX"],
                &[('X', p)],
                block::CHEST as u16,
                1,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XSX", "X X", "XSX"],
                &[('X', p), ('S', block::OAK_SLAB as u16)],
                block::BARREL as u16,
                1,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XXX", "XXX", " S "],
                &[('X', p), ('S', s)],
                block::SIGN as u16,
                3,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["XXX", "BBB", "XXX"],
                &[('X', p), ('B', item::BOOK)],
                block::BOOKSHELF as u16,
                1,
                &["建筑"],
            )
            .at(Station::Cutter),
        );
        r.push(
            build_shaped(
                &["   ", "X X", " X "],
                &[('X', p)],
                item::WOOD_BUCKET,
                1,
                &["工具"],
            )
            .at(Station::Cutter),
        );
        // Three planks yield a bowl only if neither the horizontal slab nor the V-shaped bucket matched.
        r.push(build_shapeless(&[(p, 3)], item::BOWL, 4, &["材料"]).at(Station::Cutter));
        r.push(
            build_shaped(&["X X", "XXX"], &[('X', p)], item::BOAT, 1, &["工具"])
                .at(Station::Cutter),
        );

        r.push(
            build_shapeless(&[(p, 2), (c, 2)], block::CROP_MILL.into(), 1, &["建筑"])
                .at(Station::Cutter),
        );
        r.push(
            build_shaped(&[" X", "X "], &[('X', ir)], item::SHEARS, 1, &["工具"])
                .at(Station::Workbench),
        );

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
                item::FLINT,
                item::FLINT_PICKAXE,
                item::FLINT_AXE,
                item::FLINT_SHOVEL,
                item::FLINT_SWORD,
                item::FLINT_HOE,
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

        for source in SAPLING_BLOCKS.into_iter().chain([block::DEAD_BUSH]) {
            r.push(
                build_shapeless(&[(source.into(), 1)], item::STICK, 1, &["材料"])
                    .at(Station::Cutter),
            );
        }
        for source in [block::TALL_GRASS, block::FERN]
            .into_iter()
            .chain(LEAVES_BLOCKS)
        {
            let output = leaves_to_sapling(source)
                .map(u16::from)
                .unwrap_or(item::SEEDS);
            r.push(build_shapeless(&[(source.into(), 1)], output, 1, &["材料"]).at(Station::Mill));
        }

        // Smelting
        for (raw, ingot) in [
            (item::RAW_IRON, item::IRON_INGOT),
            (item::RAW_COPPER, item::COPPER_INGOT),
            (item::RAW_ALUMINUM, item::ALUMINUM_INGOT),
            (item::RAW_GOLD, item::GOLD_INGOT),
        ] {
            r.push(build_smelt(raw, ingot, &["材料", "熔炼"]));
        }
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
    let station = match size {
        2 => Station::Pocket,
        3 => Station::Workbench,
        _ => return None,
    };
    match_at(craft, station)
}

pub fn match_at(craft: &CraftGrid, station: Station) -> Option<&'static Recipe> {
    let size = station.grid_size();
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
        if !recipe.fits(station) {
            continue;
        }
        match &recipe.kind {
            RecipeKind::SplitLog => {
                if split_slots(craft).is_some() {
                    return Some(recipe);
                }
            }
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
        station: Station,
        furnace: bool,
    ) -> Result<(), &'static str> {
        if self.is_smelt() {
            if !furnace {
                return Err("需要靠近熔炉");
            }
            if inv.capacity_for(self.output_id) < self.output_count {
                return Err("物品栏已满");
            }
        } else if !self.fits(station) {
            if self.pocket_only {
                return Err("请使用个人 2×2 合成栏");
            }
            return Err(match self.station {
                Station::Cutter => "需要切割机",
                Station::Mill => "需要作物碾磨机",
                Station::Workbench => "需要 3×3 工作台",
                Station::Pocket => "请在随身合成栏或工作台合成",
            });
        }
        if matches!(self.kind, RecipeKind::SplitLog) {
            let stacks = grid.iter().chain(&inv.slots).flatten();
            if !stacks.clone().any(usable_axe) {
                return Err("需要一把有耐久的斧头");
            }
            if !stacks.clone().any(|s| s.count > 0 && is_log(s.id)) {
                return Err("需要一根原木");
            }
            return Ok(());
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
        station: Station,
    ) -> Result<(), &'static str> {
        self.available(inv, grid, station, false)?;
        let size = station.grid_size();
        let mut layout = [None; 9];
        match &self.kind {
            RecipeKind::SplitLog => {
                for (slot, (id, _)) in self.ingredients_for(inv, grid).into_iter().enumerate() {
                    layout[slot] = Some(id);
                }
            }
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
        // Move actual stacks, including the remaining durability of used axes.
        let mut placed = CraftGrid::default();
        for (i, id) in layout.into_iter().enumerate() {
            let Some(id) = id else { continue };
            let source = old
                .iter_mut()
                .chain(&mut next.slots)
                .find(|slot| {
                    slot.as_ref()
                        .is_some_and(|s| s.id == id && s.count > 0 && s.dur != Some(0))
                })
                .ok_or("材料不足")?;
            placed[i] = ItemStack::take_from(source, 1);
        }
        for st in old.iter().flatten() {
            if next.add_stack(st) > 0 {
                return Err("物品栏已满");
            }
        }
        *inv = next;
        *grid = placed;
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
            if let Err(msg) = self.available(inv, &Default::default(), Station::Pocket, furnace) {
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

fn put_on_cursor(cursor: &mut Option<ItemStack>, id: u16, n: u32) -> Result<(), &'static str> {
    match cursor {
        Some(s) if s.id == id && s.count + n <= max_stack_size(id) => s.count += n,
        None => *cursor = Some(ItemStack::new(id, n, None)),
        _ => return Err("请先放下手中的物品"),
    }
    Ok(())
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
    let station = match size {
        2 => Station::Pocket,
        3 => Station::Workbench,
        _ => return Err("合成栏尺寸无效"),
    };
    take_at(inv, grid, station, cursor, bulk, 0)
}

pub fn take_at(
    inv: &mut Inventory,
    grid: &mut CraftGrid,
    station: Station,
    cursor: &mut Option<ItemStack>,
    bulk: bool,
    sim_ms: u64,
) -> Result<u32, &'static str> {
    let size = station.grid_size();
    let r = match_at(grid, station).ok_or("没有匹配的配方")?;
    let (id, n) = (r.output_id, r.output_count);
    if let Some(chance) = r.mill_chance() {
        // Only roll after verifying space. Failed rolls still consume the input.
        let mut produced = 0;
        let mut attempts = 0;
        let source = grid[0].as_ref().unwrap().id;
        for i in 0..if bulk { 128 } else { 1 } {
            if inv.capacity_for(id) == 0 {
                break;
            }
            if grid[0].is_none() && r.fill_grid(inv, grid, station).is_err() {
                break;
            }
            use_grid(grid, size);
            attempts += 1;
            if crate::noise::hash3(source.into(), i, id.into(), sim_ms as i32)
                < f64::from(chance) / 100.
            {
                inv.add(id, 1, None);
                produced += 1;
            }
        }
        return if attempts == 0 {
            Err("物品栏已满")
        } else {
            Ok(produced)
        };
    }
    if matches!(r.kind, RecipeKind::SplitLog) {
        // Only refill the chosen species. Never switch to a spare axe when this one breaks.
        let (axe, log) = split_slots(grid).ok_or("需要一把斧头和一根原木")?;
        let durability = grid[axe]
            .as_ref()
            .and_then(|axe| axe.dur)
            .ok_or("斧头已损坏")?;
        let stack = grid[log].as_ref().ok_or("需要一根原木")?;
        let batches = if bulk {
            let room = inv.capacity_for(id) / n;
            if room == 0 {
                return Err("物品栏已满");
            }
            room.min(durability)
                .min(stack.count + inv.count_of(stack.id))
        } else {
            put_on_cursor(cursor, id, n)?;
            1
        };
        let from_grid = stack.count.min(batches);
        if bulk {
            inv.consume(stack.id, batches - from_grid);
            inv.add(id, batches * n, None);
        }
        ItemStack::take_from(&mut grid[log], from_grid);
        if batches == durability {
            grid[axe] = None;
        } else {
            grid[axe]
                .as_mut()
                .expect("axe slot is distinct from log")
                .dur = Some(durability - batches);
        }
        return Ok(batches * n);
    }
    if !bulk {
        put_on_cursor(cursor, id, n)?;
        use_grid(grid, size);
        return Ok(n);
    }
    let mut produced = 0;
    for _ in 0..128 {
        if inv.capacity_for(id) < n {
            break;
        }
        if grid.iter().all(Option::is_none) && r.fill_grid(inv, grid, station).is_err() {
            break;
        }
        if !match_at(grid, station).is_some_and(|next| std::ptr::eq(next, r)) {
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
