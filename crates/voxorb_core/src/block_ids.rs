//! Block IDs (`u8`) and Item IDs (`u16`) used across Voxorb terrain, crafting, and saves.

pub mod block {
    pub const AIR: u8 = 0;
    pub const GRASS: u8 = 1;
    pub const DIRT: u8 = 2;
    pub const STONE: u8 = 3;
    pub const COBBLE: u8 = 4;
    pub const SAND: u8 = 5;
    pub const LOG: u8 = 6;
    pub const LEAVES: u8 = 7;
    pub const PLANKS: u8 = 8;
    pub const GLASS: u8 = 9;
    pub const WATER: u8 = 10;
    pub const BEDROCK: u8 = 11;
    pub const COAL_ORE: u8 = 12;
    pub const IRON_ORE: u8 = 13;
    pub const GOLD_ORE: u8 = 14;
    pub const DIAMOND_ORE: u8 = 15;
    pub const WOOL: u8 = 16;
    pub const FURNACE: u8 = 17;
    pub const LAMP_OFF: u8 = 18;
    pub const LAMP_ON: u8 = 19;
    pub const CROP1: u8 = 20;
    pub const CROP2: u8 = 21;
    pub const CROP3: u8 = 22;
    pub const SNOW: u8 = 23;
    pub const CACTUS: u8 = 24;
    pub const CRAFTING_TABLE: u8 = 25;
    pub const FARMLAND: u8 = 26;
    pub const SAPLING: u8 = 27;
    pub const TALL_GRASS: u8 = 28;
    pub const FLOWER_YELLOW: u8 = 29;
    pub const FLOWER_RED: u8 = 30;
    pub const TORCH: u8 = 31;
    pub const STONE_BRICKS: u8 = 32;
    pub const OAK_SLAB: u8 = 33;
    pub const OAK_STAIRS: u8 = 34;
    pub const OAK_FENCE: u8 = 35;
    pub const OAK_FENCE_GATE: u8 = 36;
    pub const OAK_DOOR: u8 = 37;
    pub const OAK_TRAPDOOR: u8 = 38;
    pub const CHEST: u8 = 39;
    pub const BARREL: u8 = 40;
    pub const SIGN: u8 = 41;
    pub const BOOKSHELF: u8 = 42;
    pub const IRON_BLOCK: u8 = 43;
    pub const IRON_BARS: u8 = 44;
    pub const IRON_DOOR: u8 = 45;
    pub const IRON_TRAPDOOR: u8 = 46;
    pub const ICE: u8 = 47;
    pub const DEEPSLATE: u8 = 48;
    pub const LAVA: u8 = 49;
    pub const MAGMA_BLOCK: u8 = 50;
    pub const DEEPSLATE_COAL_ORE: u8 = 51;
    pub const DEEPSLATE_IRON_ORE: u8 = 52;
    pub const DEEPSLATE_GOLD_ORE: u8 = 53;
    pub const DEEPSLATE_DIAMOND_ORE: u8 = 54;
    pub const SNOW_LAYER: u8 = 55;
    pub const OBSIDIAN: u8 = 56;
    pub const GRAVEL: u8 = 57;
    pub const BLACKSTONE: u8 = 58;
    pub const BASALT: u8 = 59;
    pub const GRANITE: u8 = 60;

    // Climate logs
    pub const JUNGLE_LOG: u8 = 61;
    pub const ACACIA_LOG: u8 = 62;
    pub const MANGROVE_LOG: u8 = 63;
    pub const DARK_OAK_LOG: u8 = 64;
    pub const POPLAR_LOG: u8 = 65;
    pub const BIRCH_LOG: u8 = 66;
    pub const SPRUCE_LOG: u8 = 67;
    pub const PINE_LOG: u8 = 68;

    // Climate leaves
    pub const JUNGLE_LEAVES: u8 = 69;
    pub const ACACIA_LEAVES: u8 = 70;
    pub const MANGROVE_LEAVES: u8 = 71;
    pub const DARK_OAK_LEAVES: u8 = 72;
    pub const POPLAR_LEAVES: u8 = 73;
    pub const BIRCH_LEAVES: u8 = 74;
    pub const SPRUCE_LEAVES: u8 = 75;
    pub const PINE_LEAVES: u8 = 76;

    // Climate terrain & plants
    pub const MANGROVE_ROOTS: u8 = 77;
    pub const MUD: u8 = 78;
    pub const RED_SAND: u8 = 79;
    pub const SAVANNA_GRASS: u8 = 80;
    pub const PODZOL: u8 = 81;
    pub const PERMAFROST: u8 = 82;
    pub const TUNDRA_MOSS: u8 = 83;
    pub const FERN: u8 = 84;
    pub const DEAD_BUSH: u8 = 85;
    pub const REED: u8 = 86;
    pub const POPLAR_LEAVES_GOLD: u8 = 87;
    pub const POPLAR_LEAVES_AMBER: u8 = 88;

    // Climate saplings
    pub const JUNGLE_SAPLING: u8 = 89;
    pub const ACACIA_SAPLING: u8 = 90;
    pub const MANGROVE_SAPLING: u8 = 91;
    pub const DARK_OAK_SAPLING: u8 = 92;
    pub const POPLAR_SAPLING: u8 = 93;
    pub const BIRCH_SAPLING: u8 = 94;
    pub const SPRUCE_SAPLING: u8 = 95;
    pub const PINE_SAPLING: u8 = 96;

    pub const ROOTED_DIRT: u8 = 97;

    pub const CUTTER: u8 = 98;
    pub const CROP_MILL: u8 = 99;

    // Extended ores & metal blocks
    pub const COPPER_ORE: u8 = 164;
    pub const ALUMINUM_ORE: u8 = 165;
    pub const DEEPSLATE_COPPER_ORE: u8 = 166;
    pub const DEEPSLATE_ALUMINUM_ORE: u8 = 167;
    pub const COPPER_BLOCK: u8 = 168;
    pub const ALUMINUM_BLOCK: u8 = 169;

    pub const SILT: u8 = 170;
    pub const CLAY: u8 = 171;
    pub const WATER_GRASS: u8 = 172;
    pub const KELP: u8 = 173;
    pub const CORAL: u8 = 174;
    pub const FAN_CORAL: u8 = 175;
    pub const WATER_HYACINTH: u8 = 176;
    pub const LOTUS_ROOT: u8 = 177;
    pub const LOTUS_LEAF: u8 = 178;
    pub const LOTUS_FLOWER: u8 = 179;

    pub const CONCRETE: u8 = 180;
    pub const DYED_CONCRETE_FIRST: u8 = 181;
    pub const DYED_CONCRETE_LAST: u8 = 196;

    // Atlas slots 197..=209 are alternate faces and lotus details.
    pub const LIMESTONE: u8 = 210;
    pub const CEMENT: u8 = 211;
    pub const FLOWER_WHITE: u8 = 212;
    pub const FLOWER_ORANGE: u8 = 213;
    pub const FLOWER_MAGENTA: u8 = 214;
    pub const FLOWER_LIGHT_BLUE: u8 = 215;
    pub const FLOWER_LIME: u8 = 216;
    pub const FLOWER_PINK: u8 = 217;
    pub const FLOWER_CYAN: u8 = 218;
    pub const FLOWER_PURPLE: u8 = 219;
    pub const FLOWER_BLUE: u8 = 220;

    // One atlas row per material, in Dye order.
    pub const STAINED_GLASS_FIRST: u8 = 224;
    pub const STAINED_GLASS_LAST: u8 = 239;
    pub const DYED_CEMENT_FIRST: u8 = 240;
    pub const DYED_CEMENT_LAST: u8 = 255;
}

pub mod item {
    pub const PORK: u16 = 100;
    pub const BEEF: u16 = 101;
    pub const ROTTEN_FLESH: u16 = 102;
    pub const COAL: u16 = 104;
    pub const IRON_INGOT: u16 = 105;
    pub const GOLD_INGOT: u16 = 106;
    pub const DIAMOND: u16 = 107;
    pub const STICK: u16 = 108;

    pub const FLINT_PICKAXE: u16 = 110;
    pub const STONE_PICKAXE: u16 = 111;
    pub const IRON_PICKAXE: u16 = 112;
    pub const DIAMOND_PICKAXE: u16 = 113;
    pub const FLINT_AXE: u16 = 114;
    pub const STONE_AXE: u16 = 115;
    pub const FLINT_SHOVEL: u16 = 116;
    pub const STONE_SHOVEL: u16 = 117;
    pub const IRON_AXE: u16 = 118;
    pub const IRON_SHOVEL: u16 = 119;
    pub const SEEDS: u16 = 120;
    pub const WHEAT: u16 = 121;
    pub const BREAD: u16 = 122;
    pub const DIAMOND_AXE: u16 = 123;
    pub const DIAMOND_SHOVEL: u16 = 124;
    pub const COOKED_PORK: u16 = 125;
    pub const STEAK: u16 = 126;
    pub const MUTTON: u16 = 127;
    pub const COOKED_MUTTON: u16 = 128;
    pub const FLINT_SWORD: u16 = 129;
    pub const STONE_SWORD: u16 = 130;
    pub const IRON_SWORD: u16 = 131;
    pub const DIAMOND_SWORD: u16 = 132;
    pub const FLINT_HOE: u16 = 133;
    pub const STONE_HOE: u16 = 134;
    pub const IRON_HOE: u16 = 135;
    pub const DIAMOND_HOE: u16 = 136;

    pub const BONE: u16 = 137;
    pub const BONE_MEAL: u16 = 138;
    pub const LEATHER: u16 = 139;
    pub const BOOK: u16 = 140;
    pub const BOAT: u16 = 141;
    pub const BOWL: u16 = 142;
    pub const WOOD_BUCKET: u16 = 143;
    pub const WOOD_BUCKET_WATER: u16 = 144;
    pub const IRON_BUCKET: u16 = 145;
    pub const IRON_BUCKET_WATER: u16 = 146;
    pub const IRON_NUGGET: u16 = 147;

    pub const IRON_HELMET: u16 = 148;
    pub const IRON_CHESTPLATE: u16 = 149;
    pub const IRON_LEGGINGS: u16 = 150;
    pub const IRON_BOOTS: u16 = 151;

    pub const CHICKEN: u16 = 152;
    pub const COOKED_CHICKEN: u16 = 153;
    pub const DUCK: u16 = 154;
    pub const COOKED_DUCK: u16 = 155;
    pub const GOOSE: u16 = 156;
    pub const COOKED_GOOSE: u16 = 157;
    pub const FEATHER: u16 = 158;
    pub const EGG: u16 = 159;
    pub const DUCK_EGG: u16 = 160;
    pub const GOOSE_EGG: u16 = 161;
    pub const IRON_BUCKET_LAVA: u16 = 162;
    pub const FLINT: u16 = 163;

    pub const COPPER_INGOT: u16 = 256;
    pub const ALUMINUM_INGOT: u16 = 257;
    pub const TERRAIN_SCANNER: u16 = 258;
    pub const WEATHER_FORECASTER: u16 = 259;
    pub const TURTLE_EGG: u16 = 260;
    pub const FISH: u16 = 261;
    pub const FISH_BUCKET_FIRST: u16 = 262;
    pub const FISH_BUCKET_LAST: u16 = 273;
    pub const INK_SAC: u16 = 274;
    pub const DYE_FIRST: u16 = 275;
    pub const DYE_LAST: u16 = 290;

    pub const RAW_IRON: u16 = 291;
    pub const RAW_GOLD: u16 = 292;
    pub const RAW_COPPER: u16 = 293;
    pub const RAW_ALUMINUM: u16 = 294;
    pub const SHEARS: u16 = 295;

    pub fn is_tablet(id: u16) -> bool {
        matches!(id, TERRAIN_SCANNER | WEATHER_FORECASTER)
    }
}

pub const MAX_ITEM_ID: u16 = item::SHEARS;

pub const LOG_BLOCKS: [u8; 9] = [
    block::LOG,
    block::JUNGLE_LOG,
    block::ACACIA_LOG,
    block::MANGROVE_LOG,
    block::DARK_OAK_LOG,
    block::POPLAR_LOG,
    block::BIRCH_LOG,
    block::SPRUCE_LOG,
    block::PINE_LOG,
];

pub const LEAVES_BLOCKS: [u8; 11] = [
    block::LEAVES,
    block::JUNGLE_LEAVES,
    block::ACACIA_LEAVES,
    block::MANGROVE_LEAVES,
    block::DARK_OAK_LEAVES,
    block::POPLAR_LEAVES,
    block::POPLAR_LEAVES_GOLD,
    block::POPLAR_LEAVES_AMBER,
    block::BIRCH_LEAVES,
    block::SPRUCE_LEAVES,
    block::PINE_LEAVES,
];

pub const SAPLING_BLOCKS: [u8; 9] = [
    block::SAPLING,
    block::JUNGLE_SAPLING,
    block::ACACIA_SAPLING,
    block::MANGROVE_SAPLING,
    block::DARK_OAK_SAPLING,
    block::POPLAR_SAPLING,
    block::BIRCH_SAPLING,
    block::SPRUCE_SAPLING,
    block::PINE_SAPLING,
];

pub const PLANT_BLOCKS: [u8; 15] = [
    block::TALL_GRASS,
    block::FLOWER_YELLOW,
    block::FLOWER_RED,
    block::FLOWER_WHITE,
    block::FLOWER_ORANGE,
    block::FLOWER_MAGENTA,
    block::FLOWER_LIGHT_BLUE,
    block::FLOWER_LIME,
    block::FLOWER_PINK,
    block::FLOWER_CYAN,
    block::FLOWER_PURPLE,
    block::FLOWER_BLUE,
    block::FERN,
    block::DEAD_BUSH,
    block::REED,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TreeSpeciesId {
    Oak,
    Jungle,
    Acacia,
    Mangrove,
    DarkOak,
    Poplar,
    Birch,
    Spruce,
    Pine,
}

#[inline]
pub fn is_ore_block(id: u8) -> bool {
    matches!(
        id,
        block::COAL_ORE..=block::DIAMOND_ORE
            | block::DEEPSLATE_COAL_ORE..=block::DEEPSLATE_DIAMOND_ORE
            | block::COPPER_ORE..=block::DEEPSLATE_ALUMINUM_ORE
    )
}

#[inline]
pub fn is_log_block(id: u8) -> bool {
    id == block::LOG
        || id == block::MANGROVE_ROOTS
        || (block::JUNGLE_LOG..=block::PINE_LOG).contains(&id)
}

#[inline]
pub fn is_leaves_block(id: u8) -> bool {
    id == block::LEAVES
        || (block::JUNGLE_LEAVES..=block::PINE_LEAVES).contains(&id)
        || id == block::POPLAR_LEAVES_GOLD
        || id == block::POPLAR_LEAVES_AMBER
}

#[inline]
pub fn is_sapling_block(id: u8) -> bool {
    id == block::SAPLING || (block::JUNGLE_SAPLING..=block::PINE_SAPLING).contains(&id)
}

#[inline]
pub fn is_glass_block(id: u8) -> bool {
    id == block::GLASS || (block::STAINED_GLASS_FIRST..=block::STAINED_GLASS_LAST).contains(&id)
}

#[inline]
pub fn is_flower_block(id: u8) -> bool {
    matches!(
        id,
        block::FLOWER_YELLOW | block::FLOWER_RED | block::FLOWER_WHITE..=block::FLOWER_BLUE
    )
}

#[inline]
pub fn is_plant_block(id: u8) -> bool {
    PLANT_BLOCKS.contains(&id)
}

#[inline]
pub fn waterlogged(id: u8) -> bool {
    matches!(
        id,
        block::WATER_GRASS | block::KELP | block::CORAL | block::FAN_CORAL | block::LOTUS_ROOT
    )
}

#[inline]
pub fn is_floating_plant(id: u8) -> bool {
    matches!(
        id,
        block::WATER_HYACINTH | block::LOTUS_LEAF | block::LOTUS_FLOWER
    )
}

#[inline]
pub fn is_water(id: u8) -> bool {
    id == block::WATER || waterlogged(id)
}

#[inline]
pub fn is_grass_like_block(id: u8) -> bool {
    matches!(
        id,
        block::GRASS | block::SAVANNA_GRASS | block::PODZOL | block::TUNDRA_MOSS
    )
}

#[inline]
pub fn is_tree_soil_block(id: u8) -> bool {
    is_grass_like_block(id) || matches!(id, block::DIRT | block::MUD | block::ROOTED_DIRT)
}

#[inline]
pub fn sapling_to_species(id: u8) -> Option<TreeSpeciesId> {
    match id {
        block::SAPLING => Some(TreeSpeciesId::Oak),
        block::JUNGLE_SAPLING => Some(TreeSpeciesId::Jungle),
        block::ACACIA_SAPLING => Some(TreeSpeciesId::Acacia),
        block::MANGROVE_SAPLING => Some(TreeSpeciesId::Mangrove),
        block::DARK_OAK_SAPLING => Some(TreeSpeciesId::DarkOak),
        block::POPLAR_SAPLING => Some(TreeSpeciesId::Poplar),
        block::BIRCH_SAPLING => Some(TreeSpeciesId::Birch),
        block::SPRUCE_SAPLING => Some(TreeSpeciesId::Spruce),
        block::PINE_SAPLING => Some(TreeSpeciesId::Pine),
        _ => None,
    }
}

#[inline]
pub fn leaves_to_sapling(id: u8) -> Option<u8> {
    match id {
        block::LEAVES => Some(block::SAPLING),
        block::JUNGLE_LEAVES => Some(block::JUNGLE_SAPLING),
        block::ACACIA_LEAVES => Some(block::ACACIA_SAPLING),
        block::MANGROVE_LEAVES => Some(block::MANGROVE_SAPLING),
        block::DARK_OAK_LEAVES => Some(block::DARK_OAK_SAPLING),
        block::POPLAR_LEAVES | block::POPLAR_LEAVES_GOLD | block::POPLAR_LEAVES_AMBER => {
            Some(block::POPLAR_SAPLING)
        }
        block::BIRCH_LEAVES => Some(block::BIRCH_SAPLING),
        block::SPRUCE_LEAVES => Some(block::SPRUCE_SAPLING),
        block::PINE_LEAVES => Some(block::PINE_SAPLING),
        _ => None,
    }
}

#[inline]
pub fn is_block_id(id: u16) -> bool {
    id <= block::CROP_MILL as u16
        || (164..=block::DYED_CONCRETE_LAST as u16).contains(&id)
        || (block::LIMESTONE as u16..=block::FLOWER_BLUE as u16).contains(&id)
        || (block::STAINED_GLASS_FIRST as u16..=block::DYED_CEMENT_LAST as u16).contains(&id)
}

#[inline]
pub fn is_item_id(id: u16) -> bool {
    matches!(id, 100..=102 | 104..=108 | 110..=163 | 256..=MAX_ITEM_ID)
}
