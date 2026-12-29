//! The race overlay's camera constants: what the game's race
//! cameras (the `camera` crate) take from GT2. Game data: read at load from the player's own files, never shipped
//! (as [`crate::classic::ClassicTables`]).

/// A chase camera's offset in its own axes: `up` (y) and `back` (z), course units (65,536 = 1 m).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChaseOffset {
    pub up: i32,
    pub back: i32,
}

impl ChaseOffset {
    /// (up, back) in meters.
    pub fn meters(&self) -> (f64, f64) {
        (self.up as f64 / 65536.0, self.back as f64 / 65536.0)
    }
}

/// One on-board view (`8002F324`, 24-byte rows): the eye offset in the car's axes after turning by `turn`, then
/// the final turn `tilt` (yaw, pitch, roll each).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnboardRow {
    pub offset: [i32; 3],
    pub turn: [i16; 3],
    pub tilt: [i16; 3],
}

/// The camera tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraTables {
    /// `8002F2FC` / `8002F304`: chase near, far (one view).
    pub chase: [ChaseOffset; 2],
    /// `8002F30C` / `8002F314`: chase near, far (split screen).
    pub split_chase: [ChaseOffset; 2],
    /// `8002F31C`: the projection distance H by the save's field-of-view option (277, 216, 190).
    pub fov_h: [u16; 3],
    /// `8002F324`: the 13 on-board views (rows 8..11 take their x from the car's half width at run time).
    pub onboard: [OnboardRow; 13],
}
