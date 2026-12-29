//! What a scene read from a file may ask for in all. A node or a mesh written once can be used many times: a file of a
//! few kilobytes could otherwise ask for a walk without end or gigabytes of vertices.

use std::cell::Cell;

/// Values a scene may hand over in all, counted for each use of a mesh: 16 M values are 64 MB, far above a real tile
pub(super) const MAX_VALUES: usize = 1 << 24;
/// Values a vertex counts for: its position and its texture coordinates
pub(super) const VALUES_PER_VERTEX: usize = 5;
/// Values a use of a primitive counts for beside its vertices: about what its own description takes in memory, so that
/// empty primitives are bounded too
pub(super) const VALUES_PER_PRIMITIVE: usize = 64;

/// The values left to a scene being read
pub(super) struct Budget {
    left: Cell<usize>,
    /// The kind of file, for the message of its error
    format: &'static str,
}

impl Budget {
    /// `values` to spend, in a file of kind `format`
    pub(super) const fn new(values: usize, format: &'static str) -> Self {
        Self {
            left: Cell::new(values),
            format,
        }
    }

    /// Takes `count` values, before they are made
    ///
    /// # Errors
    ///
    /// More than are left
    pub(super) fn spend(&self, count: usize) -> Result<(), String> {
        self.left.set(self.after(count)?);

        Ok(())
    }

    /// What `count` values would leave (nothing spent)
    ///
    /// # Errors
    ///
    /// More than are left
    pub(super) fn after(&self, count: usize) -> Result<usize, String> {
        self.left
            .get()
            .checked_sub(count)
            .ok_or_else(|| format!("{} too large", self.format))
    }
}
