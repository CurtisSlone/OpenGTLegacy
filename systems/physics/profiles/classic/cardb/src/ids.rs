//! Car ids and database modes.

use ovol::models::records::codes::{code_chars, pack_code_padded};

/// A car in the car database: the 5-character code packed 6 bits per character
/// Physics re-exports it as `physics::classic::ids::CarId`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CarId(pub u32);

impl CarId {
    /// The generic car `00000`: the parts every car can fit (ASC, TCS, the generic engine parts, ...).
    pub const GENERIC: CarId = CarId(0x0104_1041);

    /// The id of a code (`"t2mgn"`); shorter codes are padded with `-` as the game's `80060834` does.
    pub fn from_code(code: &str) -> Option<CarId> {
        pack_code_padded(&code.to_ascii_lowercase()).map(CarId)
    }

    /// The 5-character code, or `None` when the number is not one.
    pub fn code(self) -> Option<String> {
        if self.0 >> 30 != 0 {
            return None;
        }
        code_chars(self.0)
    }

    /// The code, or `0x........` for a number that is not a code.
    pub fn label(self) -> String {
        self.code().unwrap_or_else(|| format!("0x{:08X}", self.0))
    }
}

/// Which database the car rows were read from (the game's database mode `80092570`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DbMode {
    /// `usa_arcade_data.dat` (mode 1).
    Arcade,
    /// `usa_gtmode_data.dat` (mode 2): the only mode whose set-ups carry the GT-mode flag and the maker byte.
    GtMode,
    /// `usa_license_data.dat` (mode 3).
    Licence,
}

impl DbMode {
    pub fn file_name(self) -> &'static str {
        match self {
            DbMode::Arcade => "usa_arcade_data.dat",
            DbMode::GtMode => "usa_gtmode_data.dat",
            DbMode::Licence => "usa_license_data.dat",
        }
    }
}

#[cfg(test)]
mod tests;
