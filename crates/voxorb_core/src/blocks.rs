//! Block & item property definitions, tool/armor/food/bucket metadata, and light tables.

use crate::block_ids::{
    block, is_leaves_block, is_log_block, is_plant_block, is_sapling_block, is_tree_soil_block,
    item,
};
use crate::dyes::{Dye, FLOWERS};
use serde::{Deserialize, Serialize};

pub const TOOL_DURABILITY: [u32; 5] = [0, 59, 131, 250, 1561];
pub const TOOL_SPEED: [f32; 5] = [1.0, 2.0, 4.0, 6.0, 8.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialKind {
    Dirt,
    Stone,
    Wood,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Slab,
    Stairs,
    Fence,
    FenceGate,
    Door,
    Trapdoor,
    Chest,
    Barrel,
    Bars,
    Sign,
    SnowLayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Pickaxe,
    Axe,
    Shovel,
    Sword,
    Hoe,
    Shears,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmorSlot {
    Helmet = 0,
    Chest = 1,
    Legs = 2,
    Boots = 3,
}

#[derive(Debug, Clone, Copy)]
pub struct BlockDef {
    pub id: u8,
    pub name: &'static str,
    pub solid: bool,
    pub transparent: bool,
    pub partial: bool,
    pub foliage: bool,
    pub liquid: bool,
    pub cross: bool,
    pub cross_height: f32,
    pub shape: Option<ShapeKind>,
    pub hard: f32,
    pub drop: Option<u16>, // None => drops self; Some(0) => drops nothing
    pub mat: Option<MaterialKind>,
    pub min_tier: u8,
    pub falling: bool,
    pub opacity: u8,
    pub light: u8,
    pub top_color: [u8; 3],
    pub side_color: [u8; 3],
    pub bottom_color: [u8; 3],
}

impl BlockDef {
    /// Glass and tree canopies shelter the column even when skylight passes through.
    pub fn blocks_precipitation(&self) -> bool {
        self.solid || self.liquid || self.foliage
    }

    /// Glass and leaf cubes have a full top face. Crossed quads (even solid cacti) do not.
    pub fn is_full_cube(&self) -> bool {
        self.solid && !self.partial && !self.liquid && !self.cross && self.shape.is_none()
    }

    const fn full(id: u8, name: &'static str, hard: f32, color: [u8; 3]) -> Self {
        Self {
            id,
            name,
            solid: true,
            transparent: false,
            partial: false,
            foliage: false,
            liquid: false,
            cross: false,
            cross_height: 1.0,
            shape: None,
            hard,
            drop: None,
            mat: None,
            min_tier: 0,
            falling: false,
            opacity: 15,
            light: 0,
            top_color: color,
            side_color: color,
            bottom_color: color,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ItemDef {
    pub id: u16,
    pub name: &'static str,
    pub tool: Option<ToolKind>,
    pub tier: u8,
    pub durability: u32,
    pub damage: u32,
    pub armor_slot: Option<ArmorSlot>,
    pub defense: u32,
    pub food: u32,
    pub bucket: bool,
    pub can_hold_lava: bool,
    pub bucket_liquid: Option<u8>,
    pub bucket_empty: Option<u16>,
    pub bucket_water_id: Option<u16>,
    pub bucket_lava_id: Option<u16>,
    pub color: [u8; 3],
}

impl ItemDef {
    const fn simple(id: u16, name: &'static str, color: [u8; 3]) -> Self {
        Self {
            id,
            name,
            tool: None,
            tier: 0,
            durability: 0,
            damage: 0,
            armor_slot: None,
            defense: 0,
            food: 0,
            bucket: false,
            can_hold_lava: false,
            bucket_liquid: None,
            bucket_empty: None,
            bucket_water_id: None,
            bucket_lava_id: None,
            color,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStack {
    pub id: u16,
    pub count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dur: Option<u32>,
    /// Growth is paused while a young fish is in its bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fish_age_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fish_cooldown_ms: Option<u32>,
}

impl ItemStack {
    pub fn new(id: u16, count: u32, dur: Option<u32>) -> Self {
        let max_d = tool_durability(id);
        let d = if max_d > 0 {
            Some(dur.unwrap_or(max_d).min(max_d))
        } else {
            None
        };
        Self {
            id,
            count,
            dur: d,
            fish_age_ms: None,
            fish_cooldown_ms: None,
        }
    }

    pub fn clone_with_count(&self, count: u32) -> Self {
        Self { count, ..*self }
    }

    /// Take exactly this many from one slot, preserving durability and clearing empty slots.
    pub fn take_from(slot: &mut Option<Self>, count: u32) -> Option<Self> {
        let stack = slot.as_mut()?;
        if count == 0 || count > stack.count {
            return None;
        }
        if count == stack.count {
            return slot.take();
        }
        stack.count -= count;
        Some(stack.clone_with_count(count))
    }
}

/// Floor requirements shared by placement and updates to the block below.
/// For doors this applies to the lower half.
pub fn has_support(id: u8, below: u8) -> bool {
    match id {
        block::CROP1..=block::CROP3 => below == block::FARMLAND,
        block::CACTUS => matches!(below, block::CACTUS | block::SAND | block::RED_SAND),
        block::WATER_HYACINTH => crate::block_ids::is_water(below),
        block::LOTUS_LEAF | block::LOTUS_FLOWER => below == block::LOTUS_ROOT,
        block::LOTUS_ROOT => matches!(below, block::MUD | block::SILT | block::CLAY | block::DIRT),
        block::TALL_GRASS | block::WATER_GRASS if below == id => true,
        block::KELP if below == block::KELP => true,
        _ if crate::block_ids::waterlogged(id) => block_def(below).solid,
        block::REED if below == block::REED => true,
        _ if is_sapling_block(id) => is_tree_soil_block(below),
        // These two shapes reach the top of the cell under the entire torch stem.
        block::TORCH if matches!(below, block::BARREL | block::IRON_BARS) => true,
        block::TORCH | block::SNOW_LAYER => block_def(below).is_full_cube(),
        block::SIGN | block::OAK_DOOR | block::IRON_DOOR => block_def(below).solid,
        _ if is_plant_block(id) => block_def(below).solid,
        _ => true,
    }
}

pub fn block_def(id: u8) -> BlockDef {
    use MaterialKind::*;
    use ShapeKind::*;
    match id {
        block::AIR => BlockDef {
            solid: false,
            transparent: true,
            hard: f32::INFINITY,
            drop: Some(0),
            opacity: 0,
            ..BlockDef::full(id, "空气", f32::INFINITY, [0, 0, 0])
        },
        block::GRASS => BlockDef {
            mat: Some(Dirt),
            top_color: [98, 168, 72],
            side_color: [122, 92, 62],
            bottom_color: [134, 96, 67],
            ..BlockDef::full(id, "草方块", 0.9, [98, 168, 72])
        },
        block::DIRT => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "泥土", 0.75, [134, 96, 67])
        },
        block::STONE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "石头", 3.0, [132, 134, 138])
        },
        block::COBBLE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "圆石", 3.5, [118, 120, 124])
        },
        block::SAND => BlockDef {
            mat: Some(Dirt),
            falling: true,
            ..BlockDef::full(id, "沙子", 0.75, [219, 206, 152])
        },
        block::LOG => BlockDef {
            mat: Some(Wood),
            top_color: [176, 142, 96],
            side_color: [108, 82, 52],
            bottom_color: [176, 142, 96],
            ..BlockDef::full(id, "橡木原木", 3.0, [108, 82, 52])
        },
        block::LEAVES => BlockDef {
            foliage: true,
            opacity: 1,
            ..BlockDef::full(id, "橡树树叶", 0.35, [62, 132, 46])
        },
        block::PLANKS => BlockDef {
            mat: Some(Wood),
            ..BlockDef::full(id, "橡木木板", 3.0, [176, 140, 88])
        },
        block::LIMESTONE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "石灰岩", 2.5, [218, 207, 177])
        },
        block::CEMENT
        | block::DYED_CEMENT_FIRST..=block::DYED_CEMENT_LAST
        | block::CONCRETE
        | block::DYED_CONCRETE_FIRST..=block::DYED_CONCRETE_LAST => {
            let (name, color) = match id {
                block::CEMENT => ("水泥", [150, 149, 143]),
                block::CONCRETE => ("混凝土", [150, 149, 143]),
                block::DYED_CEMENT_FIRST..=block::DYED_CEMENT_LAST => {
                    let swatch = Dye::ALL[(id - block::DYED_CEMENT_FIRST) as usize].swatch();
                    (swatch.cement, swatch.rgb)
                }
                _ => {
                    let swatch = Dye::ALL[(id - block::DYED_CONCRETE_FIRST) as usize].swatch();
                    (swatch.concrete, swatch.rgb)
                }
            };
            BlockDef {
                mat: Some(Stone),
                min_tier: 1,
                ..BlockDef::full(id, name, 3.5, color)
            }
        }
        block::GLASS | block::STAINED_GLASS_FIRST..=block::STAINED_GLASS_LAST => {
            let (name, color) = if id == block::GLASS {
                ("玻璃", [202, 232, 245])
            } else {
                let swatch = Dye::ALL[(id - block::STAINED_GLASS_FIRST) as usize].swatch();
                (swatch.glass, swatch.rgb)
            };
            BlockDef {
                transparent: true,
                opacity: 0,
                ..BlockDef::full(id, name, 0.5, color)
            }
        }
        block::WATER => BlockDef {
            solid: false,
            transparent: true,
            liquid: true,
            hard: f32::INFINITY,
            drop: Some(0),
            opacity: 1,
            ..BlockDef::full(id, "水", f32::INFINITY, [48, 118, 214])
        },
        block::BEDROCK => BlockDef::full(id, "基岩", f32::INFINITY, [48, 48, 52]),
        block::COAL_ORE => BlockDef {
            drop: Some(item::COAL),
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "煤矿石", 4.0, [88, 90, 94])
        },
        block::IRON_ORE => BlockDef {
            drop: Some(item::RAW_IRON),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "铁矿石", 4.5, [156, 136, 122])
        },
        block::GOLD_ORE => BlockDef {
            drop: Some(item::RAW_GOLD),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "金矿石", 4.5, [186, 168, 92])
        },
        block::DIAMOND_ORE => BlockDef {
            drop: Some(item::DIAMOND),
            mat: Some(Stone),
            min_tier: 3,
            ..BlockDef::full(id, "钻石矿石", 5.0, [94, 186, 198])
        },
        block::WOOL => BlockDef::full(id, "羊毛", 0.8, [236, 236, 234]),
        block::FURNACE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "熔炉", 3.5, [110, 112, 118])
        },
        block::LAMP_OFF => BlockDef::full(id, "红石灯", 0.8, [118, 86, 56]),
        block::LAMP_ON => BlockDef {
            drop: Some(block::LAMP_OFF as u16),
            light: 15,
            ..BlockDef::full(id, "亮红石灯", 0.8, [242, 212, 132])
        },
        block::CROP1 | block::CROP2 | block::CROP3 => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: if id == block::CROP1 {
                0.35
            } else if id == block::CROP2 {
                0.65
            } else {
                0.95
            },
            drop: Some(0),
            opacity: 0,
            ..BlockDef::full(
                id,
                "小麦作物",
                0.05,
                if id == block::CROP3 {
                    [214, 184, 72]
                } else {
                    [82, 152, 54]
                },
            )
        },
        block::SNOW => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "雪块", 0.5, [238, 245, 250])
        },
        block::CACTUS => BlockDef {
            transparent: true,
            cross: true,
            opacity: 0,
            ..BlockDef::full(id, "仙人掌", 0.4, [66, 136, 56])
        },
        block::CUTTER => BlockDef {
            mat: Some(Wood),
            ..BlockDef::full(id, "切割机", 2.5, [151, 104, 61])
        },
        block::CROP_MILL => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "作物碾磨机", 3.0, [142, 134, 104])
        },
        block::CRAFTING_TABLE => BlockDef {
            mat: Some(Wood),
            top_color: [164, 116, 68],
            side_color: [148, 102, 58],
            bottom_color: [176, 140, 88],
            ..BlockDef::full(id, "工作台", 2.5, [156, 110, 62])
        },
        block::FARMLAND => BlockDef {
            mat: Some(Dirt),
            top_color: [96, 64, 38],
            side_color: [134, 96, 67],
            bottom_color: [134, 96, 67],
            ..BlockDef::full(id, "耕地", 0.6, [96, 64, 38])
        },
        block::TALL_GRASS => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: 0.7,
            opacity: 0,
            ..BlockDef::full(id, "杂草", 0.02, [84, 152, 58])
        },
        _ if crate::block_ids::is_flower_block(id) => {
            let &(_, name, dye) = FLOWERS.iter().find(|&&(bid, _, _)| bid == id).unwrap();
            BlockDef {
                solid: false,
                transparent: true,
                cross: true,
                cross_height: 0.75,
                opacity: 0,
                ..BlockDef::full(id, name, 0.02, dye.swatch().rgb)
            }
        }
        block::TORCH => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: 0.7,
            opacity: 0,
            light: 15,
            ..BlockDef::full(id, "火把", 0.1, [248, 198, 72])
        },
        block::STONE_BRICKS => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "石砖", 3.5, [128, 130, 134])
        },
        block::OAK_SLAB => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Slab),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木台阶", 2.0, [176, 140, 88])
        },
        block::OAK_STAIRS => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Stairs),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木楼梯", 2.0, [176, 140, 88])
        },
        block::OAK_FENCE => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Fence),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木栅栏", 2.0, [168, 132, 82])
        },
        block::OAK_FENCE_GATE => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(FenceGate),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木栅栏门", 2.0, [168, 132, 82])
        },
        block::OAK_DOOR => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Door),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木门", 2.0, [156, 114, 66])
        },
        block::OAK_TRAPDOOR => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Trapdoor),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木活板门", 2.0, [156, 114, 66])
        },
        block::CHEST => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Chest),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "箱子", 2.5, [166, 120, 56])
        },
        block::BARREL => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Barrel),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "橡木桶", 2.5, [142, 104, 60])
        },
        block::SIGN => BlockDef {
            solid: false,
            transparent: true,
            partial: true,
            shape: Some(Sign),
            mat: Some(Wood),
            opacity: 0,
            ..BlockDef::full(id, "告示牌", 1.0, [174, 136, 84])
        },
        block::BOOKSHELF => BlockDef {
            mat: Some(Wood),
            ..BlockDef::full(id, "书架", 2.5, [152, 116, 72])
        },
        block::IRON_BLOCK => BlockDef {
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "铁块", 5.0, [218, 220, 224])
        },
        block::IRON_BARS => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Bars),
            mat: Some(Stone),
            min_tier: 1,
            opacity: 0,
            ..BlockDef::full(id, "铁栏杆", 5.0, [152, 158, 166])
        },
        block::IRON_DOOR => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Door),
            mat: Some(Stone),
            min_tier: 1,
            opacity: 0,
            ..BlockDef::full(id, "铁门", 5.0, [206, 210, 216])
        },
        block::IRON_TRAPDOOR => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(Trapdoor),
            mat: Some(Stone),
            min_tier: 1,
            opacity: 0,
            ..BlockDef::full(id, "铁活板门", 5.0, [206, 210, 216])
        },
        block::ICE => BlockDef {
            mat: Some(Stone),
            ..BlockDef::full(id, "冰", 0.8, [148, 198, 240])
        },
        block::DEEPSLATE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "深板岩", 4.5, [76, 78, 86])
        },
        block::LAVA => BlockDef {
            solid: false,
            transparent: true,
            partial: true,
            liquid: true,
            hard: f32::INFINITY,
            drop: Some(0),
            opacity: 15,
            light: 15,
            ..BlockDef::full(id, "岩浆", f32::INFINITY, [238, 102, 26])
        },
        block::MAGMA_BLOCK => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            light: 6,
            ..BlockDef::full(id, "岩浆块", 1.5, [158, 62, 28])
        },
        block::DEEPSLATE_COAL_ORE => BlockDef {
            drop: Some(item::COAL),
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "深层煤矿石", 4.5, [58, 60, 66])
        },
        block::DEEPSLATE_IRON_ORE => BlockDef {
            drop: Some(item::RAW_IRON),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "深层铁矿石", 5.0, [118, 104, 96])
        },
        block::DEEPSLATE_GOLD_ORE => BlockDef {
            drop: Some(item::RAW_GOLD),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "深层金矿石", 5.0, [154, 136, 74])
        },
        block::DEEPSLATE_DIAMOND_ORE => BlockDef {
            drop: Some(item::DIAMOND),
            mat: Some(Stone),
            min_tier: 3,
            ..BlockDef::full(id, "深层钻石矿石", 5.5, [72, 152, 168])
        },
        block::SNOW_LAYER => BlockDef {
            transparent: true,
            partial: true,
            shape: Some(SnowLayer),
            mat: Some(Dirt),
            opacity: 0,
            ..BlockDef::full(id, "顶层雪", 0.15, [238, 245, 250])
        },
        block::OBSIDIAN => BlockDef {
            mat: Some(Stone),
            min_tier: 4,
            ..BlockDef::full(id, "黑曜石", 12.0, [32, 24, 46])
        },
        block::GRAVEL => BlockDef {
            mat: Some(Dirt),
            falling: true,
            ..BlockDef::full(id, "沙砾", 0.6, [136, 132, 128])
        },
        block::BLACKSTONE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "黑石", 3.0, [48, 44, 50])
        },
        block::BASALT => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "玄武岩", 2.5, [86, 86, 94])
        },
        block::GRANITE => BlockDef {
            mat: Some(Stone),
            min_tier: 1,
            ..BlockDef::full(id, "花岗岩", 3.5, [154, 112, 98])
        },
        block::MANGROVE_ROOTS => BlockDef {
            mat: Some(Wood),
            ..BlockDef::full(id, "红树根", 1.0, [94, 72, 48])
        },
        block::ROOTED_DIRT => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "缠根泥土", 0.9, [123, 86, 54])
        },
        block::SILT => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "淤泥", 0.55, [93, 78, 64])
        },
        block::CLAY => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "粘土", 0.85, [155, 164, 178])
        },
        block::WATER_HYACINTH | block::LOTUS_LEAF | block::LOTUS_FLOWER => {
            let (name, color, height) = match id {
                block::LOTUS_LEAF => ("莲叶", [62, 153, 83], 0.0),
                block::LOTUS_FLOWER => ("莲花", [255, 150, 188], 0.31),
                _ => ("水浮莲", [111, 172, 65], 0.51),
            };
            BlockDef {
                solid: false,
                transparent: true,
                cross: true,
                cross_height: height,
                opacity: 0,
                ..BlockDef::full(id, name, 0.04, color)
            }
        }
        block::WATER_GRASS | block::KELP | block::CORAL | block::FAN_CORAL | block::LOTUS_ROOT => {
            let (name, color, height) = match id {
                block::LOTUS_ROOT => ("莲藕", [225, 191, 133], 0.897),
                block::KELP => ("海带", [115, 144, 42], 1.0),
                block::CORAL => ("鹿角珊瑚", [242, 95, 71], 0.87),
                block::FAN_CORAL => ("扇珊瑚", [190, 92, 209], 0.95),
                _ => ("水草", [37, 153, 97], 0.79),
            };
            BlockDef {
                solid: false,
                transparent: true,
                cross: true,
                cross_height: height,
                liquid: true,
                opacity: 1,
                ..BlockDef::full(id, name, 0.06, color)
            }
        }
        block::MUD => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "泥巴", 0.75, [68, 62, 66])
        },
        block::RED_SAND => BlockDef {
            mat: Some(Dirt),
            falling: true,
            ..BlockDef::full(id, "红沙", 0.75, [196, 110, 62])
        },
        block::SAVANNA_GRASS => BlockDef {
            mat: Some(Dirt),
            top_color: [152, 146, 72],
            side_color: [134, 108, 66],
            bottom_color: [134, 96, 67],
            ..BlockDef::full(id, "热带草原草方块", 0.9, [152, 146, 72])
        },
        block::PODZOL => BlockDef {
            mat: Some(Dirt),
            top_color: [122, 86, 48],
            side_color: [128, 92, 58],
            bottom_color: [134, 96, 67],
            ..BlockDef::full(id, "灰化土", 0.85, [122, 86, 48])
        },
        block::PERMAFROST => BlockDef {
            mat: Some(Dirt),
            ..BlockDef::full(id, "冻土", 1.4, [118, 128, 134])
        },
        block::TUNDRA_MOSS => BlockDef {
            mat: Some(Dirt),
            top_color: [112, 128, 86],
            side_color: [116, 126, 112],
            bottom_color: [118, 128, 134],
            ..BlockDef::full(id, "苔原苔藓土", 1.0, [112, 128, 86])
        },
        block::FERN => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: 0.75,
            opacity: 0,
            ..BlockDef::full(id, "蕨", 0.02, [68, 132, 54])
        },
        block::DEAD_BUSH => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: 0.7,
            opacity: 0,
            ..BlockDef::full(id, "枯萎的灌木", 0.02, [132, 102, 58])
        },
        block::REED => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: 0.95,
            opacity: 0,
            ..BlockDef::full(id, "芦苇", 0.05, [122, 158, 72])
        },
        block::COPPER_ORE => BlockDef {
            drop: Some(item::RAW_COPPER),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "铜矿石", 4.2, [164, 120, 96])
        },
        block::ALUMINUM_ORE => BlockDef {
            drop: Some(item::RAW_ALUMINUM),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "铝矿石", 4.5, [162, 168, 178])
        },
        block::DEEPSLATE_COPPER_ORE => BlockDef {
            drop: Some(item::RAW_COPPER),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "深层铜矿石", 4.8, [124, 92, 78])
        },
        block::DEEPSLATE_ALUMINUM_ORE => BlockDef {
            drop: Some(item::RAW_ALUMINUM),
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "深层铝矿石", 5.0, [122, 128, 138])
        },
        block::COPPER_BLOCK => BlockDef {
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "铜块", 4.5, [196, 114, 78])
        },
        block::ALUMINUM_BLOCK => BlockDef {
            mat: Some(Stone),
            min_tier: 2,
            ..BlockDef::full(id, "铝块", 4.8, [202, 212, 222])
        },
        _ if is_log_block(id) => {
            let (name, side, top) = match id {
                block::JUNGLE_LOG => ("丛林原木", [92, 76, 42], [156, 122, 78]),
                block::ACACIA_LOG => ("金合欢原木", [108, 102, 92], [174, 96, 56]),
                block::MANGROVE_LOG => ("红树原木", [84, 68, 52], [128, 66, 54]),
                block::DARK_OAK_LOG => ("深色橡木原木", [66, 48, 30], [108, 82, 52]),
                block::POPLAR_LOG => ("杨木原木", [148, 142, 126], [192, 166, 122]),
                block::BIRCH_LOG => ("白桦原木", [216, 214, 206], [194, 174, 132]),
                block::SPRUCE_LOG => ("云杉原木", [64, 46, 30], [136, 102, 66]),
                _ => ("松树原木", [92, 66, 44], [158, 124, 82]),
            };
            BlockDef {
                mat: Some(Wood),
                top_color: top,
                side_color: side,
                bottom_color: top,
                ..BlockDef::full(id, name, 3.0, side)
            }
        }
        _ if is_leaves_block(id) => {
            let (name, col) = match id {
                block::JUNGLE_LEAVES => ("丛林树叶", [44, 134, 42]),
                block::ACACIA_LEAVES => ("金合欢树叶", [112, 136, 52]),
                block::MANGROVE_LEAVES => ("红树树叶", [72, 128, 48]),
                block::DARK_OAK_LEAVES => ("深色橡树叶", [42, 96, 34]),
                block::POPLAR_LEAVES => ("杨树叶", [92, 152, 56]),
                block::POPLAR_LEAVES_GOLD => ("金黄杨树叶", [216, 178, 54]),
                block::POPLAR_LEAVES_AMBER => ("橙红杨树叶", [204, 118, 42]),
                block::BIRCH_LEAVES => ("白桦树叶", [102, 158, 68]),
                block::SPRUCE_LEAVES => ("云杉树叶", [44, 92, 58]),
                _ => ("松树叶", [54, 106, 62]),
            };
            BlockDef {
                foliage: true,
                opacity: 1,
                ..BlockDef::full(id, name, 0.35, col)
            }
        }
        _ if is_sapling_block(id) => BlockDef {
            solid: false,
            transparent: true,
            cross: true,
            cross_height: 1.0,
            opacity: 0,
            ..BlockDef::full(
                id,
                match id {
                    block::JUNGLE_SAPLING => "丛林树苗",
                    block::ACACIA_SAPLING => "金合欢树苗",
                    block::MANGROVE_SAPLING => "红树树苗",
                    block::DARK_OAK_SAPLING => "深色橡木树苗",
                    block::POPLAR_SAPLING => "杨树树苗",
                    block::BIRCH_SAPLING => "白桦树苗",
                    block::SPRUCE_SAPLING => "云杉树苗",
                    block::PINE_SAPLING => "松树树苗",
                    _ => "橡树树苗",
                },
                0.1,
                [74, 146, 52],
            )
        },
        _ => BlockDef::full(id, "未知方块", 1.0, [255, 0, 255]),
    }
}

pub fn item_def(id: u16) -> Option<ItemDef> {
    use ArmorSlot::*;
    use ToolKind::*;
    let d = match id {
        item::PORK => ItemDef {
            food: 4,
            ..ItemDef::simple(id, "生猪排", [232, 148, 144])
        },
        item::BEEF => ItemDef {
            food: 4,
            ..ItemDef::simple(id, "生牛肉", [198, 76, 68])
        },
        item::ROTTEN_FLESH => ItemDef {
            food: 2,
            ..ItemDef::simple(id, "腐肉", [122, 92, 56])
        },
        item::RAW_IRON => ItemDef::simple(id, "粗铁", [201, 152, 118]),
        item::RAW_GOLD => ItemDef::simple(id, "粗金", [247, 188, 58]),
        item::RAW_COPPER => ItemDef::simple(id, "粗铜", [196, 107, 75]),
        item::RAW_ALUMINUM => ItemDef::simple(id, "粗铝", [172, 177, 198]),
        item::SHEARS => ItemDef {
            tool: Some(Shears),
            tier: 3,
            durability: 238,
            ..ItemDef::simple(id, "剪刀", [189, 211, 225])
        },
        item::COAL => ItemDef::simple(id, "煤", [44, 44, 48]),
        item::IRON_INGOT => ItemDef::simple(id, "铁锭", [214, 218, 222]),
        item::GOLD_INGOT => ItemDef::simple(id, "金锭", [244, 206, 72]),
        item::DIAMOND => ItemDef::simple(id, "钻石", [88, 224, 232]),
        item::STICK => ItemDef::simple(id, "木棍", [144, 106, 62]),
        item::COPPER_INGOT => ItemDef::simple(id, "铜锭", [212, 126, 84]),
        item::ALUMINUM_INGOT => ItemDef::simple(id, "铝锭", [204, 214, 224]),
        item::TERRAIN_SCANNER => ItemDef::simple(id, "地形剖面仪", [85, 216, 202]),
        item::WEATHER_FORECASTER => ItemDef::simple(id, "天气预报仪", [110, 190, 255]),

        // Pickaxes
        item::FLINT_PICKAXE => ItemDef {
            tool: Some(Pickaxe),
            tier: 1,
            durability: 59,
            ..ItemDef::simple(id, "燧石镐", [82, 96, 108])
        },
        item::STONE_PICKAXE => ItemDef {
            tool: Some(Pickaxe),
            tier: 2,
            durability: 131,
            ..ItemDef::simple(id, "石镐", [138, 140, 144])
        },
        item::IRON_PICKAXE => ItemDef {
            tool: Some(Pickaxe),
            tier: 3,
            durability: 250,
            ..ItemDef::simple(id, "铁镐", [212, 216, 222])
        },
        item::DIAMOND_PICKAXE => ItemDef {
            tool: Some(Pickaxe),
            tier: 4,
            durability: 1561,
            ..ItemDef::simple(id, "钻石镐", [82, 220, 228])
        },
        // Axes
        item::FLINT_AXE => ItemDef {
            tool: Some(Axe),
            tier: 1,
            durability: 59,
            ..ItemDef::simple(id, "燧石斧", [82, 96, 108])
        },
        item::STONE_AXE => ItemDef {
            tool: Some(Axe),
            tier: 2,
            durability: 131,
            ..ItemDef::simple(id, "石斧", [138, 140, 144])
        },
        item::IRON_AXE => ItemDef {
            tool: Some(Axe),
            tier: 3,
            durability: 250,
            ..ItemDef::simple(id, "铁斧", [212, 216, 222])
        },
        item::DIAMOND_AXE => ItemDef {
            tool: Some(Axe),
            tier: 4,
            durability: 1561,
            ..ItemDef::simple(id, "钻石斧", [82, 220, 228])
        },
        // Shovels
        item::FLINT_SHOVEL => ItemDef {
            tool: Some(Shovel),
            tier: 1,
            durability: 59,
            ..ItemDef::simple(id, "燧石铲", [82, 96, 108])
        },
        item::STONE_SHOVEL => ItemDef {
            tool: Some(Shovel),
            tier: 2,
            durability: 131,
            ..ItemDef::simple(id, "石铲", [138, 140, 144])
        },
        item::IRON_SHOVEL => ItemDef {
            tool: Some(Shovel),
            tier: 3,
            durability: 250,
            ..ItemDef::simple(id, "铁铲", [212, 216, 222])
        },
        item::DIAMOND_SHOVEL => ItemDef {
            tool: Some(Shovel),
            tier: 4,
            durability: 1561,
            ..ItemDef::simple(id, "钻石铲", [82, 220, 228])
        },
        // Swords
        item::FLINT_SWORD => ItemDef {
            tool: Some(Sword),
            tier: 1,
            durability: 59,
            damage: 4,
            ..ItemDef::simple(id, "燧石剑", [82, 96, 108])
        },
        item::STONE_SWORD => ItemDef {
            tool: Some(Sword),
            tier: 2,
            durability: 131,
            damage: 5,
            ..ItemDef::simple(id, "石剑", [138, 140, 144])
        },
        item::IRON_SWORD => ItemDef {
            tool: Some(Sword),
            tier: 3,
            durability: 250,
            damage: 6,
            ..ItemDef::simple(id, "铁剑", [212, 216, 222])
        },
        item::DIAMOND_SWORD => ItemDef {
            tool: Some(Sword),
            tier: 4,
            durability: 1561,
            damage: 7,
            ..ItemDef::simple(id, "钻石剑", [82, 220, 228])
        },
        // Hoes
        item::FLINT_HOE => ItemDef {
            tool: Some(Hoe),
            tier: 1,
            durability: 59,
            ..ItemDef::simple(id, "燧石锄", [82, 96, 108])
        },
        item::STONE_HOE => ItemDef {
            tool: Some(Hoe),
            tier: 2,
            durability: 131,
            ..ItemDef::simple(id, "石锄", [138, 140, 144])
        },
        item::IRON_HOE => ItemDef {
            tool: Some(Hoe),
            tier: 3,
            durability: 250,
            ..ItemDef::simple(id, "铁锄", [212, 216, 222])
        },
        item::DIAMOND_HOE => ItemDef {
            tool: Some(Hoe),
            tier: 4,
            durability: 1561,
            ..ItemDef::simple(id, "钻石锄", [82, 220, 228])
        },

        // Crops & Food
        item::SEEDS => ItemDef::simple(id, "麦种", [122, 168, 72]),
        item::WHEAT => ItemDef::simple(id, "小麦", [216, 188, 76]),
        item::BREAD => ItemDef {
            food: 6,
            ..ItemDef::simple(id, "面包", [198, 146, 76])
        },
        item::COOKED_PORK => ItemDef {
            food: 8,
            ..ItemDef::simple(id, "熟猪排", [192, 118, 72])
        },
        item::STEAK => ItemDef {
            food: 8,
            ..ItemDef::simple(id, "牛排", [148, 74, 48])
        },
        item::MUTTON => ItemDef {
            food: 4,
            ..ItemDef::simple(id, "生羊肉", [218, 112, 112])
        },
        item::COOKED_MUTTON => ItemDef {
            food: 8,
            ..ItemDef::simple(id, "熟羊肉", [162, 92, 54])
        },
        item::CHICKEN => ItemDef {
            food: 3,
            ..ItemDef::simple(id, "鸡肉", [238, 186, 168])
        },
        item::COOKED_CHICKEN => ItemDef {
            food: 6,
            ..ItemDef::simple(id, "熟鸡肉", [198, 132, 72])
        },
        item::DUCK => ItemDef {
            food: 3,
            ..ItemDef::simple(id, "鸭肉", [224, 162, 144])
        },
        item::COOKED_DUCK => ItemDef {
            food: 7,
            ..ItemDef::simple(id, "熟鸭肉", [186, 112, 58])
        },
        item::GOOSE => ItemDef {
            food: 4,
            ..ItemDef::simple(id, "鹅肉", [214, 148, 134])
        },
        item::COOKED_GOOSE => ItemDef {
            food: 8,
            ..ItemDef::simple(id, "熟鹅肉", [176, 98, 52])
        },
        item::FEATHER => ItemDef::simple(id, "羽毛", [242, 242, 246]),
        item::EGG => ItemDef {
            food: 2,
            ..ItemDef::simple(id, "鸡蛋", [236, 224, 198])
        },
        item::DUCK_EGG => ItemDef {
            food: 2,
            ..ItemDef::simple(id, "鸭蛋", [214, 232, 226])
        },
        item::TURTLE_EGG => ItemDef {
            food: 3,
            ..ItemDef::simple(id, "海龟蛋", [239, 231, 192])
        },
        item::FISH => ItemDef {
            food: 2,
            ..ItemDef::simple(id, "鲜鱼", [107, 175, 199])
        },
        item::FISH_BUCKET_FIRST..=item::FISH_BUCKET_LAST => {
            use crate::mobs::{mob_spec, FishSpecies::*, MobKind};
            let fish = crate::mobs::FishSpecies::from_bucket(id)?;
            let name = match fish {
                Arowana => "金龙鱼桶",
                Discus => "七彩神仙鱼桶",
                Carp => "鲤鱼桶",
                Perch => "河鲈桶",
                Grayling => "茴鱼桶",
                Char => "北极红点鲑桶",
                Clownfish => "小丑鱼桶",
                Tang => "蓝倒吊桶",
                Mackerel => "鲭鱼桶",
                SeaBass => "海鲈桶",
                Cod => "鳕鱼桶",
                Herring => "鲱鱼桶",
            };
            ItemDef {
                bucket: true,
                ..ItemDef::simple(id, name, mob_spec(MobKind::Fish(fish)).color)
            }
        }
        item::GOOSE_EGG => ItemDef {
            food: 3,
            ..ItemDef::simple(id, "鹅蛋", [244, 240, 228])
        },
        item::FLINT => ItemDef::simple(id, "燧石", [66, 66, 72]),

        // Misc & Buckets
        item::INK_SAC => ItemDef::simple(id, "墨囊", [45, 37, 66]),
        item::DYE_FIRST..=item::DYE_LAST => {
            let swatch = Dye::from_item(id)?.swatch();
            ItemDef::simple(id, swatch.dye, swatch.rgb)
        }
        item::BONE => ItemDef::simple(id, "骨头", [232, 228, 214]),
        item::BONE_MEAL => ItemDef::simple(id, "骨粉", [244, 244, 240]),
        item::LEATHER => ItemDef::simple(id, "皮革", [158, 92, 52]),
        item::BOOK => ItemDef::simple(id, "书", [132, 78, 46]),
        item::BOAT => ItemDef::simple(id, "橡木船", [166, 126, 74]),
        item::BOWL => ItemDef::simple(id, "木碗", [158, 118, 68]),
        item::IRON_NUGGET => ItemDef::simple(id, "铁粒", [198, 202, 208]),

        item::WOOD_BUCKET => ItemDef {
            bucket: true,
            can_hold_lava: false,
            bucket_water_id: Some(item::WOOD_BUCKET_WATER),
            ..ItemDef::simple(id, "木桶", [154, 114, 68])
        },
        item::WOOD_BUCKET_WATER => ItemDef {
            bucket: true,
            bucket_liquid: Some(block::WATER),
            bucket_empty: Some(item::WOOD_BUCKET),
            ..ItemDef::simple(id, "木桶（水）", [72, 138, 216])
        },
        item::IRON_BUCKET => ItemDef {
            bucket: true,
            can_hold_lava: true,
            bucket_water_id: Some(item::IRON_BUCKET_WATER),
            bucket_lava_id: Some(item::IRON_BUCKET_LAVA),
            ..ItemDef::simple(id, "铁桶", [196, 200, 208])
        },
        item::IRON_BUCKET_WATER => ItemDef {
            bucket: true,
            bucket_liquid: Some(block::WATER),
            bucket_empty: Some(item::IRON_BUCKET),
            ..ItemDef::simple(id, "铁桶（水）", [64, 132, 224])
        },
        item::IRON_BUCKET_LAVA => ItemDef {
            bucket: true,
            bucket_liquid: Some(block::LAVA),
            bucket_empty: Some(item::IRON_BUCKET),
            ..ItemDef::simple(id, "铁桶（岩浆）", [242, 112, 32])
        },

        // Armor
        item::IRON_HELMET => ItemDef {
            armor_slot: Some(Helmet),
            defense: 2,
            durability: 165,
            ..ItemDef::simple(id, "铁头盔", [210, 214, 220])
        },
        item::IRON_CHESTPLATE => ItemDef {
            armor_slot: Some(Chest),
            defense: 6,
            durability: 240,
            ..ItemDef::simple(id, "铁胸甲", [210, 214, 220])
        },
        item::IRON_LEGGINGS => ItemDef {
            armor_slot: Some(Legs),
            defense: 5,
            durability: 225,
            ..ItemDef::simple(id, "铁护腿", [210, 214, 220])
        },
        item::IRON_BOOTS => ItemDef {
            armor_slot: Some(Boots),
            defense: 2,
            durability: 195,
            ..ItemDef::simple(id, "铁靴子", [210, 214, 220])
        },
        _ => return None,
    };
    Some(d)
}

// Lighting and meshing consult this table millions of times per region.
pub(crate) static BLOCKS: std::sync::LazyLock<[BlockDef; 256]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|i| block_def(i as u8)));

#[inline]
pub fn light_opacity(id: u8) -> u8 {
    BLOCKS[id as usize].opacity
}

#[inline]
pub fn light_emit(id: u8) -> u8 {
    BLOCKS[id as usize].light
}

#[inline]
pub fn tool_durability(id: u16) -> u32 {
    item_def(id).map(|d| d.durability).unwrap_or(0)
}

#[inline]
pub fn max_stack_size(id: u16) -> u32 {
    if let Some(d) = item_def(id) {
        if d.tool.is_some() || d.armor_slot.is_some() || d.bucket || item::is_tablet(id) {
            return 1;
        }
    }
    64
}

pub fn display_name(id: u16) -> &'static str {
    if let Some(d) = item_def(id) {
        d.name
    } else if id <= u8::MAX as u16 {
        block_def(id as u8).name
    } else {
        "未知物品"
    }
}

pub fn display_color(id: u16) -> [u8; 3] {
    if let Some(d) = item_def(id) {
        d.color
    } else if id <= u8::MAX as u16 {
        block_def(id as u8).top_color
    } else {
        [255, 0, 255]
    }
}
