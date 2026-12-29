//! Entity ids for a game with a few fixed entity kinds.
//!
//! Storage is one table per kind (struct of arrays, a dense index per row), not archetypes: the game has cars,
//! views and effect particles, each a fixed set of components. An [`Entity`] names a row; the generation catches a
//! stale id after a row is reused (smoke puffs). Cars and views live for a whole drive, so their generation stays 0.

/// One row of one table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity<K> {
    pub kind: K,
    pub index: u32,
    pub generation: u32,
}

impl<K> Entity<K> {
    pub const fn new(kind: K, index: u32, generation: u32) -> Self {
        Entity {
            kind,
            index,
            generation,
        }
    }
}

/// A component column: one value per row of its table, indexed by the row's dense index. One system writes a
/// column (the single-writer rule); others get it by shared reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Column<T> {
    pub rows: Vec<T>,
}

impl<T> Default for Column<T> {
    fn default() -> Self {
        Column { rows: Vec::new() }
    }
}

impl<T> Column<T> {
    pub const fn new() -> Self {
        Column { rows: Vec::new() }
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}
