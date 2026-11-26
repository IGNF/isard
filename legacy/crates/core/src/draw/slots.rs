//! Things kept by handle, their slots given again only once no list can name them: a layer's batches or tiles (what
//! its draw list names) and a backend's GPU objects (what the layers' handles name, `draw::gpu`) alike, so that a
//! list encoded between two frames (a picking pass) finds nothing under a handle removed, never another's thing.

use super::Handle;

/// Things by handle. A handle removed is not given again before `release`, called once the lists that could name it
/// are made again
pub struct Slots<T> {
    items: Vec<Option<T>>,
    /// The slots free, and those removed since the last `release`
    free: Vec<u32>,
    removed: Vec<u32>,
}

impl<T> Default for Slots<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            free: Vec::new(),
            removed: Vec::new(),
        }
    }
}

impl<T> Slots<T> {
    /// Keeps `item`, under a handle of its own
    pub fn insert(&mut self, item: T) -> Handle {
        if let Some(slot) = self.free.pop() {
            self.items[slot as usize] = Some(item);
            Handle(slot)
        } else {
            self.items.push(Some(item));
            Handle(self.items.len() as u32 - 1)
        }
    }

    /// Lets go of what `handle` names; nothing if it names nothing (removed already)
    pub fn remove(&mut self, handle: Handle) -> Option<T> {
        let item = self.items.get_mut(handle.0 as usize)?.take();

        if item.is_some() {
            self.removed.push(handle.0);
        }

        item
    }

    /// The live items, each with its handle
    pub fn iter(&self) -> impl Iterator<Item = (Handle, &T)> {
        (0..)
            .zip(&self.items)
            .filter_map(|(k, item)| Some((Handle(k), item.as_ref()?)))
    }

    /// What `handle` names, if it still does
    #[must_use]
    pub fn get(&self, handle: Handle) -> Option<&T> {
        self.items.get(handle.0 as usize)?.as_ref()
    }

    /// The same, to change
    pub fn get_mut(&mut self, handle: Handle) -> Option<&mut T> {
        self.items.get_mut(handle.0 as usize)?.as_mut()
    }

    /// What it holds
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.items.iter().flatten()
    }

    /// The same, to change
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut().flatten()
    }

    /// The handles removed given again from now on: no list names them any longer
    pub fn release(&mut self) {
        self.free.append(&mut self.removed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_removed_names_nothing_until_released() {
        let mut slots = Slots::default();
        let a = slots.insert("a");
        let b = slots.insert("b");

        assert_eq!(slots.remove(a), Some("a"));
        // Removed twice: given back once
        assert_eq!(slots.remove(a), None);

        // Not given again before the lists are made again: a list still naming `a` finds nothing there
        let c = slots.insert("c");

        assert_ne!(c, a);
        assert_eq!(slots.get(a), None);
        assert_eq!(slots.get(b), Some(&"b"));

        slots.release();
        assert_eq!(slots.insert("d"), a);
        assert_eq!(slots.get(c), Some(&"c"));
        // Once only: the next one takes a new slot
        assert_eq!(slots.insert("e"), Handle(3));
        assert_eq!(slots.values().count(), 4);
    }
}
