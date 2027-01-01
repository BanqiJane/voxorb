//! Searchable inventory library. Only IDs actually present in the game are exposed.

mod terms;

use crate::block_ids::{is_block_id, is_item_id, item, MAX_ITEM_ID};
use crate::blocks::{display_name, item_def, ToolKind};
use std::cmp::Reverse;
use std::sync::OnceLock;

pub const CATEGORIES: [&str; 8] = ["全部", "方块", "工具", "装备", "食物", "材料", "木头", "铁"];

struct Entry {
    id: u16,
    category: usize,
    keys: [String; 3],
    number: String,
}

impl Entry {
    fn new(id: u16) -> Self {
        let mut alias = terms::aliases(id).to_string();
        if let Some((_, _, dye)) = crate::dyes::FLOWERS
            .iter()
            .find(|(bid, _, _)| u16::from(*bid) == id)
        {
            alias.push_str(dye.swatch().color_name);
            alias.push_str("花 野花 花朵 鲜花");
        }
        let category = match item_def(id) {
            None => 1,
            Some(_) if item::is_tablet(id) => 2,
            Some(_) if crate::mobs::FishSpecies::from_bucket(id).is_some() => 2,
            Some(d) if d.armor_slot.is_some() => {
                alias.push_str(" 装备 防具 盔甲");
                3
            }
            Some(d) if d.bucket => {
                alias.push_str(" 装水 舀水 岩浆 水桶 岩浆桶 桶");
                2
            }
            Some(d) if d.tool.is_some() => {
                alias.push_str(match d.tool.unwrap() {
                    ToolKind::Pickaxe => " 镐子 稿 稿子 挖矿",
                    ToolKind::Axe => " 斧头 砍树",
                    ToolKind::Shovel => " 铲子 挖土",
                    ToolKind::Sword => " 剑 武器 打怪",
                    ToolKind::Shears => " 剪羊毛 剪子 羊毛",
                    ToolKind::Hoe => " 锄头 犁 耕地 种田",
                });
                alias.push_str(["", "燧石", "石", "铁", "钻石"][d.tier as usize]);
                2
            }
            Some(d) if d.food > 0 => {
                alias.push_str(" 食物 吃");
                4
            }
            _ => 5,
        };
        Self {
            id,
            category,
            keys: [
                normalize(display_name(id)),
                normalize(&alias),
                CATEGORIES[category].to_owned(),
            ],
            number: id.to_string(),
        }
    }

    fn matches_category(&self, cat: usize) -> bool {
        match cat {
            0 => true,
            6 => terms::WOOD.contains(&self.id),
            7 => terms::IRON.contains(&self.id),
            _ => cat == self.category,
        }
    }

    fn score(&self, q: &str) -> i32 {
        if q.is_empty() {
            return 0;
        }
        if self.number == q {
            return 130;
        }
        if self.number.starts_with(q) {
            return 110;
        }
        self.keys
            .iter()
            .map(|k| fuzzy_score(k, q))
            .max()
            .unwrap_or(-1)
    }
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-' | '·' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

fn fuzzy_score(key: &str, q: &str) -> i32 {
    if key.is_empty() {
        return -1;
    }
    if key == q {
        return 100;
    }
    if let Some(tail) = key.strip_prefix(q) {
        return 85 - tail.chars().take(10).count() as i32;
    }
    if let Some(index) = key.find(q) {
        return 65 - key[..index].chars().count() as i32;
    }
    let mut chars = key.chars();
    let mut gap = 0;
    for ch in q.chars() {
        if let Some(n) = chars.position(|v| v == ch) {
            gap += n as i32;
        } else if q.chars().nth(1).is_some() && one_edit(key, q) {
            return 30;
        } else {
            return -1;
        }
    }
    45 - gap
}

fn one_edit(a: &str, b: &str) -> bool {
    let (len_a, len_b) = (a.chars().count(), b.chars().count());
    if len_a.abs_diff(len_b) > 1 {
        return false;
    }
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    while a.peek().is_some() && a.peek() == b.peek() {
        a.next();
        b.next();
    }
    if len_a >= len_b {
        a.next();
    }
    if len_a <= len_b {
        b.next();
    }
    a.eq(b)
}

pub fn search(category: usize, query: &str) -> Vec<u16> {
    static ITEMS: OnceLock<Vec<Entry>> = OnceLock::new();
    let entries = ITEMS.get_or_init(|| {
        (1..=MAX_ITEM_ID)
            .filter(|&id| is_block_id(id) || is_item_id(id))
            .map(Entry::new)
            .collect()
    });
    let q = normalize(query);
    let mut results: Vec<_> = entries
        .iter()
        .filter(|e| e.matches_category(category))
        .filter_map(|e| {
            let score = e.score(&q);
            (score >= 0).then_some((Reverse(score), e.id))
        })
        .collect();
    results.sort_unstable();
    results.into_iter().map(|(_, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_ids::block;

    #[test]
    fn searches_match_materials_aliases_and_sparse_ids() {
        assert_eq!(search(0, "").len(), 277);
        assert_eq!(search(5, "染色剂").len(), 16);
        assert_eq!(search(1, "彩色玻璃").len(), 16);
        assert_eq!(search(1, "彩色水泥").len(), 16);
        assert_eq!(search(1, "纯色混凝土").len(), 17);
        assert_eq!(search(1, "彩色混凝土").len(), 16);
        assert_eq!(search(1, "蓝色花")[0], block::FLOWER_BLUE as u16);
        assert_eq!(search(1, "荷叶")[0], block::LOTUS_LEAF as u16);
        assert_eq!(search(2, "平板")[0], item::TERRAIN_SCANNER);
        assert!(search(2, "平板").contains(&item::WEATHER_FORECASTER));
        assert_eq!(search(2, "天气")[0], item::WEATHER_FORECASTER);
        assert_eq!(search(0, "259"), [item::WEATHER_FORECASTER]);
        assert_eq!(search(0, "稿").len(), 4);
        assert!(search(1, "铝土矿").contains(&(block::DEEPSLATE_ALUMINUM_ORE as u16)));
        assert_eq!(search(2, "燧石剑")[0], item::FLINT_SWORD);
        assert!(!search(6, "").contains(&item::FLINT_SWORD));
        assert_eq!(search(2, "129"), [item::FLINT_SWORD]);
        assert_eq!(search(0, "256"), [item::COPPER_INGOT]);
        assert_eq!(search(7, "挖矿")[0], item::IRON_PICKAXE);
        assert!(!is_item_id(103) && !is_item_id(109));
    }
}
