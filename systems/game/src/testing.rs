//! The test settings: the rows of the Options page's Debug tab. Everything is at its first value
//! unless a player turns it, and then the game is as without this file.
//!
//! **A new test row** is a name in [`Test`] and its line in [`ROWS`]. The page, `game.cfg`, the flag, the recording's start
//! file and the step then have it; what it does reads [`Testing::at`] (or a reader here, as [`Testing::grid`]).

/// The test settings, in the page's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    Grid,
    Start,
}

/// One test setting: its `game.cfg` key (and flag), its name and line on the page, and its values, each a word for the file
/// and a name for the page. The first is the game as it is.
pub struct Row {
    pub key: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub values: &'static [(&'static str, &'static str)],
}

/// By [`Test`].
pub const ROWS: [Row; 2] = [
    Row {
        key: "debug-grid",
        name: "Cars on grid",
        note: "From the next race.",
        values: &[("standard", "Standard"), ("8", "8"), ("10", "10"), ("12", "12"), ("16", "16")],
    },
    Row {
        key: "debug-start",
        name: "Start",
        note: "From the next race.",
        values: &[("standing", "Standing"), ("rolling", "Rolling")],
    },
];

/// The choices: each row's value by its place in [`Row::values`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Testing([u8; ROWS.len()]);

impl Testing {
    /// The place of `t`'s value among its row's (0: the game as it is).
    pub fn at(&self, t: Test) -> usize {
        usize::from(self.0[t as usize])
    }

    /// Row `k`'s value.
    pub fn value(&self, k: usize) -> (&'static str, &'static str) {
        ROWS[k].values[usize::from(self.0[k])]
    }

    /// Row `k` at the value in place `at`.
    pub fn put(&mut self, k: usize, at: usize) {
        self.0[k] = at.min(ROWS[k].values.len() - 1) as u8;
    }

    /// One line of `game.cfg` or of a start file (None: no test setting has this key).
    pub fn set(&mut self, key: &str, word: &str) -> Option<Result<(), String>> {
        let k = ROWS.iter().position(|r| r.key == key)?;
        let words = || ROWS[k].values.iter().map(|v| v.0).collect::<Vec<_>>().join(", ");
        Some(match ROWS[k].values.iter().position(|v| v.0 == word) {
            Some(at) => {
                self.put(k, at);
                Ok(())
            }
            None => Err(format!("{key} {word:?}: one of {}", words())),
        })
    }

    /// The start file's lines: those that are not at their first value.
    pub fn to_text(self) -> String {
        let set = (0..ROWS.len()).filter(|&k| self.0[k] != 0);
        set.map(|k| format!("{} = {}\n", ROWS[k].key, self.value(k).0)).collect()
    }

    /// The cars asked for on the grid, the players' among them (None: as many as the race has).
    pub fn grid(&self) -> Option<usize> {
        self.value(Test::Grid as usize).0.parse().ok()
    }

    /// Races with a field start rolling.
    pub fn rolling(&self) -> bool {
        self.at(Test::Start) == 1
    }
}

#[cfg(test)]
mod tests;
