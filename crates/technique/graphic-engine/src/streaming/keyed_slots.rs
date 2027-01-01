//! Technique · streaming: things kept by key, whose slots are given again once they are removed. A source keeps the
//! nodes it read there, so that those let go (`Work::forgotten`) make room for the next ones. It does not know what it
//! keeps. `isard_rhi::memory::Slots` was not enough: it gives the handle of a thing removed to another thing after
//! `release`, called once no list can name the first, while a tile downloaded and waiting for its upload is still named
//! by its key after it left the tree, with no such moment to wait for.

use std::ops::{Index, IndexMut};

/// The bits of a key above its slot's number. The highest bit of a key is never set, so that a source may mark keys of
/// its own with it
const GENERATIONS: u32 = u32::MAX >> 1;

/// Things by key. A key is the number of a slot and how many times that slot was given before, so the key of a thing
/// removed names nothing, even once its slot holds another thing. The first key is 0
pub struct KeyedSlots<T> {
    slots: Vec<Slot<T>>,
    /// The slots that hold nothing
    free: Vec<u32>,
}

struct Slot<T> {
    /// How many times it was emptied
    generation: u32,
    item: Option<T>,
}

impl<T> Default for KeyedSlots<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<T> KeyedSlots<T> {
    /// Keeps `item`, and returns its key
    pub fn insert(&mut self, item: T) -> u64 {
        if let Some(number) = self.free.pop() {
            let slot = &mut self.slots[number as usize];

            slot.item = Some(item);

            return (u64::from(slot.generation) << 32) | u64::from(number);
        }

        self.slots.push(Slot {
            generation: 0,
            item: Some(item),
        });

        self.slots.len() as u64 - 1
    }

    /// Lets go of what `key` names. None when it names nothing, or no longer does
    pub fn remove(&mut self, key: u64) -> Option<T> {
        let item = self.slot_mut(key)?.item.take()?;
        let number = key as u32;
        let slot = &mut self.slots[number as usize];

        slot.generation = (slot.generation + 1) & GENERATIONS;
        self.free.push(number);

        Some(item)
    }

    /// What `key` names, if it still does
    #[must_use]
    pub fn get(&self, key: u64) -> Option<&T> {
        self.slots
            .get(key as u32 as usize)
            .filter(|slot| u64::from(slot.generation) == key >> 32)?
            .item
            .as_ref()
    }

    /// What `key` names, if it still does, to change
    pub fn get_mut(&mut self, key: u64) -> Option<&mut T> {
        self.slot_mut(key)?.item.as_mut()
    }

    /// How many things it holds
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// Whether it holds nothing
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The slots made so far, those that hold nothing included
    #[must_use]
    pub fn slots(&self) -> usize {
        self.slots.len()
    }

    fn slot_mut(&mut self, key: u64) -> Option<&mut Slot<T>> {
        self.slots
            .get_mut(key as u32 as usize)
            .filter(|slot| u64::from(slot.generation) == key >> 32)
    }
}

/// For a key known to be held, as those of the nodes in the tree are
impl<T> Index<u64> for KeyedSlots<T> {
    type Output = T;

    fn index(&self, key: u64) -> &T {
        self.get(key).expect("the key of a thing held")
    }
}

impl<T> IndexMut<u64> for KeyedSlots<T> {
    fn index_mut(&mut self, key: u64) -> &mut T {
        self.get_mut(key).expect("the key of a thing held")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_a_thing_removed_names_nothing_once_its_slot_is_given_again() {
        let mut kept = KeyedSlots::default();
        let (a, b) = (kept.insert("a"), kept.insert("b"));

        assert_eq!((a, b), (0, 1));
        assert_eq!(kept.remove(a), Some("a"));
        assert_eq!(kept.remove(a), None);

        let c = kept.insert("c");

        // In the same slot, under another key
        assert_eq!((kept.len(), kept.slots()), (2, 2));
        assert_ne!(c, a);
        assert_eq!((kept.get(a), kept.get(c), kept[b]), (None, Some(&"c"), "b"));
        // The old key removes nothing of the new thing
        assert_eq!(kept.remove(a), None);
        assert_eq!(kept[c], "c");
    }

    #[test]
    fn a_day_of_things_kept_and_let_go_takes_the_slots_of_those_held_at_once() {
        let mut kept = KeyedSlots::default();
        let mut held = std::collections::VecDeque::new();

        for thing in 0..100_000 {
            held.push_back((kept.insert(thing), thing));
            if held.len() > 50 {
                let (key, thing) = held.pop_front().expect("51 are held");

                assert_eq!(kept.remove(key), Some(thing));
            }
        }
        assert_eq!(kept.slots(), 51);
        assert!(held.iter().all(|&(key, thing)| kept[key] == thing));
    }
}
