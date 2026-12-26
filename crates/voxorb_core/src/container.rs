//! Chest, barrel, and double-chest container logic (27 / 54 slots).

use crate::blocks::{max_stack_size, ItemStack};
use crate::inventory::Inventory;
use serde::{Deserialize, Serialize};

pub const CONTAINER_SLOTS: usize = 27;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Container {
    pub slots: Vec<Option<ItemStack>>,
}

impl Default for Container {
    fn default() -> Self {
        Self::new()
    }
}

impl Container {
    pub fn new() -> Self {
        Self {
            slots: vec![None; CONTAINER_SLOTS],
        }
    }
}

/// Interactive slot click helper (0=left, 2=right) operating on a held cursor stack.
pub fn click_slot(slot: &mut Option<ItemStack>, held: &mut Option<ItemStack>, right_click: bool) {
    if !right_click {
        match (held.take(), slot.take()) {
            (None, Some(s)) => *held = Some(s),
            (Some(h), None) => *slot = Some(h),
            (Some(mut h), Some(mut s)) => {
                if h.id == s.id {
                    let max_s = max_stack_size(h.id);
                    let space = max_s.saturating_sub(s.count);
                    let mv = space.min(h.count);
                    s.count += mv;
                    h.count -= mv;
                    *slot = Some(s);
                    if h.count > 0 {
                        *held = Some(h);
                    }
                } else {
                    *slot = Some(h);
                    *held = Some(s);
                }
            }
            (None, None) => {}
        }
    } else {
        match (held.as_mut(), slot.as_mut()) {
            (Some(h), None) => {
                *slot = Some(h.clone_with_count(1));
                h.count -= 1;
                if h.count == 0 {
                    *held = None;
                }
            }
            (Some(h), Some(s)) => {
                if h.id == s.id && s.count < max_stack_size(h.id) {
                    s.count += 1;
                    h.count -= 1;
                    if h.count == 0 {
                        *held = None;
                    }
                }
            }
            (None, Some(s)) => {
                let take = s.count.div_ceil(2);
                *held = Some(s.clone_with_count(take));
                s.count -= take;
                if s.count == 0 {
                    *slot = None;
                }
            }
            (None, None) => {}
        }
    }
}

/// Shift-click transfer from a container slot to player inventory.
pub fn quick_move_to_inventory(slot: &mut Option<ItemStack>, inv: &mut Inventory) {
    if let Some(s) = slot.take() {
        let rem = inv.add(s.id, s.count, s.dur);
        if rem > 0 {
            *slot = Some(s.clone_with_count(rem));
        }
    }
}

/// Shift-click transfer from an inventory slot into 1 or 2 containers (single or double chest).
pub fn quick_move_to_containers(slot: &mut Option<ItemStack>, containers: &mut [&mut Container]) {
    let Some(mut s) = slot.take() else {
        return;
    };
    let max_s = max_stack_size(s.id);
    // Pass 1: merge
    if max_s > 1 {
        for ct in containers.iter_mut() {
            for dst in &mut ct.slots {
                if s.count == 0 {
                    break;
                }
                if let Some(d) = dst {
                    if d.id == s.id && d.count < max_s {
                        let mv = (max_s - d.count).min(s.count);
                        d.count += mv;
                        s.count -= mv;
                    }
                }
            }
        }
    }
    // Pass 2: empty slot
    if s.count > 0 {
        'outer: for ct in containers.iter_mut() {
            for dst in &mut ct.slots {
                if dst.is_none() {
                    *dst = Some(s.clone());
                    s.count = 0;
                    break 'outer;
                }
            }
        }
    }
    if s.count > 0 {
        *slot = Some(s);
    }
}
