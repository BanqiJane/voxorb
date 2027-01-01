//! Dye items, stained glass, cement and concrete share the same color order.
use crate::block_ids::{block, item};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Dye {
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    LightGray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    Red,
    Black,
}

pub struct Swatch {
    pub rgb: [u8; 3],
    pub color_name: &'static str,
    pub dye: &'static str,
    pub glass: &'static str,
    pub cement: &'static str,
    pub concrete: &'static str,
}

impl Dye {
    pub const ALL: [Self; 16] = [
        Self::White,
        Self::Orange,
        Self::Magenta,
        Self::LightBlue,
        Self::Yellow,
        Self::Lime,
        Self::Pink,
        Self::Gray,
        Self::LightGray,
        Self::Cyan,
        Self::Purple,
        Self::Blue,
        Self::Brown,
        Self::Green,
        Self::Red,
        Self::Black,
    ];

    pub fn swatch(self) -> Swatch {
        macro_rules! color {
            ($name:literal, $rgb:expr) => {
                Swatch {
                    rgb: $rgb,
                    color_name: $name,
                    dye: concat!($name, "染色剂"),
                    glass: concat!($name, "玻璃"),
                    cement: concat!($name, "水泥"),
                    concrete: concat!($name, "混凝土"),
                }
            };
        }
        match self {
            Self::White => color!("白色", [239, 241, 238]),
            Self::Orange => color!("橙色", [243, 131, 34]),
            Self::Magenta => color!("品红色", [204, 66, 180]),
            Self::LightBlue => color!("浅蓝色", [89, 187, 232]),
            Self::Yellow => color!("黄色", [245, 205, 45]),
            Self::Lime => color!("黄绿色", [151, 208, 55]),
            Self::Pink => color!("粉色", [249, 141, 180]),
            Self::Gray => color!("灰色", [83, 90, 103]),
            Self::LightGray => color!("浅灰色", [171, 178, 184]),
            Self::Cyan => color!("青色", [24, 163, 166]),
            Self::Purple => color!("紫色", [130, 72, 198]),
            Self::Blue => color!("蓝色", [58, 95, 201]),
            Self::Brown => color!("棕色", [131, 81, 49]),
            Self::Green => color!("绿色", [62, 139, 58]),
            Self::Red => color!("红色", [217, 53, 57]),
            Self::Black => color!("黑色", [35, 36, 46]),
        }
    }

    pub fn from_item(id: u16) -> Option<Self> {
        Self::ALL
            .get(id.checked_sub(item::DYE_FIRST)? as usize)
            .copied()
    }

    pub fn item(self) -> u16 {
        item::DYE_FIRST + self as u16
    }

    pub fn glass(self) -> u8 {
        block::STAINED_GLASS_FIRST + self as u8
    }

    pub fn cement(self) -> u8 {
        block::DYED_CEMENT_FIRST + self as u8
    }

    pub fn concrete(self) -> u8 {
        block::DYED_CONCRETE_FIRST + self as u8
    }

    /// Ignore unrelated targets and repeated clicks on the same color.
    pub fn apply(self, target: u8) -> Option<u8> {
        let result = match target {
            block::GLASS | block::STAINED_GLASS_FIRST..=block::STAINED_GLASS_LAST => self.glass(),
            block::CEMENT | block::DYED_CEMENT_FIRST..=block::DYED_CEMENT_LAST => self.cement(),
            _ => return None,
        };
        (target != result).then_some(result)
    }
}

pub fn concrete_for_cement(id: u8) -> Option<u8> {
    match id {
        block::CEMENT => Some(block::CONCRETE),
        block::DYED_CEMENT_FIRST..=block::DYED_CEMENT_LAST => {
            Some(Dye::ALL[(id - block::DYED_CEMENT_FIRST) as usize].concrete())
        }
        _ => None,
    }
}

/// Ground flowers eligible for wild growth, replanting and dye extraction.
pub const FLOWERS: [(u8, &str, Dye); 11] = [
    (block::FLOWER_YELLOW, "蒲公英", Dye::Yellow),
    (block::FLOWER_RED, "虞美人", Dye::Red),
    (block::FLOWER_WHITE, "白雏菊", Dye::White),
    (block::FLOWER_ORANGE, "橙色郁金香", Dye::Orange),
    (block::FLOWER_MAGENTA, "品红秋英", Dye::Magenta),
    (block::FLOWER_LIGHT_BLUE, "勿忘我", Dye::LightBlue),
    (block::FLOWER_LIME, "绿菊", Dye::Lime),
    (block::FLOWER_PINK, "粉色石竹", Dye::Pink),
    (block::FLOWER_CYAN, "青色风铃草", Dye::Cyan),
    (block::FLOWER_PURPLE, "薰衣草", Dye::Purple),
    (block::FLOWER_BLUE, "矢车菊", Dye::Blue),
];
