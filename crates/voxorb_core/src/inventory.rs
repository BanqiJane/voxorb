//! 36-slot inventory + 4 armor slots.

use crate::blocks::{item_def, max_stack_size, ItemStack};
use serde::{Deserialize, Serialize};

pub const INVENTORY_SIZE: usize = 36;
pub const HOTBAR_SIZE: usize = 9;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inventory {
    pub slots: Vec<Option<ItemStack>>,
    pub armor: [Option<ItemStack>; 4],
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            slots: vec![None; INVENTORY_SIZE],
            armor: [None, None, None, None],
        }
    }

    /// Adds up to `count` items of `id` into inventory, returning leftover count.
    pub fn add(&mut self, id: u16, count: u32, dur: Option<u32>) -> u32 {
        self.add_stack(&ItemStack::new(id, count, dur))
    }

    fn add_into(slots: &mut [Option<ItemStack>], stack: &ItemStack) -> u32 {
        let (id, count) = (stack.id, stack.count);
        if count == 0 {
            return 0;
        }
        let max_s = max_stack_size(id);
        let mut rem = count;
        // Pass 1: merge into existing stacks (hotbar first)
        if max_s > 1 {
            for slot in slots.iter_mut() {
                if rem == 0 {
                    break;
                }
                if let Some(s) = slot {
                    if s.id == id && s.count < max_s {
                        let add = (max_s - s.count).min(rem);
                        s.count += add;
                        rem -= add;
                    }
                }
            }
        }
        // Pass 2: fill empty slots
        for slot in slots {
            if rem == 0 {
                break;
            }
            if slot.is_none() {
                let put = rem.min(max_s);
                *slot = Some(stack.clone_with_count(put));
                rem -= put;
            }
        }
        rem
    }

    pub fn add_stack(&mut self, stack: &ItemStack) -> u32 {
        Self::add_into(&mut self.slots, stack)
    }

    pub fn capacity_for(&self, id: u16) -> u32 {
        let limit = max_stack_size(id);
        self.slots
            .iter()
            .map(|s| match s {
                None => limit,
                Some(stack) if stack.id == id => limit.saturating_sub(stack.count),
                _ => 0,
            })
            .sum()
    }

    /// Shift+click equips armor first, then transfers between the bag and the hotbar.
    pub fn quick_move(&mut self, index: usize) {
        let Some(mut stack) = self.slots.get_mut(index).and_then(Option::take) else {
            return;
        };
        if let Some(slot) = item_def(stack.id).and_then(|def| def.armor_slot) {
            if self.armor[slot as usize].is_none() {
                self.armor[slot as usize] = Some(stack);
                return;
            }
        }
        let (bar, bag) = self.slots.split_at_mut(HOTBAR_SIZE);
        let target = if index < HOTBAR_SIZE { bag } else { bar };
        stack.count = Self::add_into(target, &stack);
        if stack.count > 0 {
            self.slots[index] = Some(stack);
        }
    }

    pub fn unequip(&mut self, index: usize) {
        if let Some(stack) = self.armor.get_mut(index).and_then(Option::take) {
            if self.add_stack(&stack) > 0 {
                self.armor[index] = Some(stack);
            }
        }
    }

    pub fn count_of(&self, id: u16) -> u32 {
        self.slots
            .iter()
            .filter_map(|s| s.as_ref())
            .filter(|s| s.id == id)
            .map(|s| s.count)
            .sum()
    }

    pub fn consume(&mut self, id: u16, mut count: u32) -> u32 {
        for slot in &mut self.slots {
            if count == 0 {
                break;
            }
            if let Some(s) = slot {
                if s.id == id {
                    let take = s.count.min(count);
                    s.count -= take;
                    count -= take;
                    if s.count == 0 {
                        *slot = None;
                    }
                }
            }
        }
        count
    }

    pub fn normalize(&mut self) {
        let mut extras = Vec::new();
        for s in self.slots.iter_mut().flatten() {
            let max_s = max_stack_size(s.id);
            if s.count > max_s {
                extras.push(s.clone_with_count(s.count - max_s));
                s.count = max_s;
            }
        }
        for stack in extras {
            self.add_stack(&stack);
        }
    }

    pub fn clear(&mut self) {
        self.slots.fill(None);
    }

    pub fn total_defense(&self) -> u32 {
        self.armor
            .iter()
            .filter_map(|s| s.as_ref())
            .filter_map(|s| item_def(s.id))
            .map(|d| d.defense)
            .sum()
    }

    pub fn damage_armor(&mut self) {
        for slot in &mut self.armor {
            if let Some(s) = slot {
                if let Some(d) = s.dur.as_mut() {
                    if *d <= 1 {
                        *slot = None;
                    } else {
                        *d -= 1;
                    }
                }
            }
        }
    }
}
