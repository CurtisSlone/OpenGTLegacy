//! GT2's side of the pad (G2b): what the pad library and the career's controller set-up make of a controller's
//! report before `80013C90` builds the frame's record ([`PadCommand::from_pad`]). The PS buttons (wire bits) to the
//! internal word (resident `8008395C`), the stick dead zone (`800857A0`), the neGcon calibration (`800830CC`,
//! `80083160`), the set-up row a pad kind reads (ovl0 `80014BB4`) and the row's slot map.
//!
//! Nothing here knows a host device: the game's own pad module turns a gamepad or the keyboard into a
//! [`PadReport`].

use crate::input::{LogicalPad, PadCommand};
use crate::session::FrameRecord;

/// The PS pad's buttons, wire bits (active-high here).
pub mod wire {
    pub const SELECT: u16 = 1 << 0;
    pub const L3: u16 = 1 << 1;
    pub const R3: u16 = 1 << 2;
    pub const START: u16 = 1 << 3;
    pub const UP: u16 = 1 << 4;
    pub const RIGHT: u16 = 1 << 5;
    pub const DOWN: u16 = 1 << 6;
    pub const LEFT: u16 = 1 << 7;
    pub const L2: u16 = 1 << 8;
    pub const R2: u16 = 1 << 9;
    pub const L1: u16 = 1 << 10;
    pub const R1: u16 = 1 << 11;
    pub const TRIANGLE: u16 = 1 << 12;
    pub const CIRCLE: u16 = 1 << 13;
    pub const CROSS: u16 = 1 << 14;
    pub const SQUARE: u16 = 1 << 15;
    /// The buttons a neGcon has (Start, the d-pad, R = R1, B = Triangle, A = Circle).
    pub const NEGCON: u16 = START | UP | RIGHT | DOWN | LEFT | R1 | TRIANGLE | CIRCLE;
}

/// The pad library's wire-to-internal bit pairs (`8008395C`).
const WIRE_TO_INTERNAL: [(u8, u8); 16] = [
    (4, 0),
    (6, 1),
    (7, 2),
    (5, 3),
    (10, 4),
    (8, 5),
    (1, 6),
    (12, 8),
    (14, 9),
    (15, 10),
    (13, 11),
    (11, 12),
    (9, 13),
    (2, 14),
    (3, 16),
    (0, 17),
];

/// The internal button word of a wire word.
pub fn internal(wire: u16) -> u32 {
    WIRE_TO_INTERNAL
        .iter()
        .filter(|(s, _)| wire >> s & 1 != 0)
        .fold(0, |o, (_, d)| o | 1 << d)
}

/// The pad library's stick dead zone and scale (`800857A0`): 0..90 to 0..126, 91..164 the center 128, 165..255 to
/// 128..254.
pub fn stick_dead_zone(v: u8) -> u8 {
    let v = i32::from(v);
    (if v < 91 {
        (v << 7) / 91
    } else if v < 165 {
        128
    } else {
        128 + ((v - 165) << 7) / 91
    }) as u8
}

/// A player's neGcon calibration (the save's set-up block +0x3E: twist low, center low, center high, high; then low
/// and high for I, II and L).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NegconCalibration {
    pub twist: [u8; 4],
    pub press: [[u8; 2]; 3],
}

impl Default for NegconCalibration {
    /// The ROM default (and every card seen): twist 40h 78h 88h C0h, I / II / L 10h F0h.
    fn default() -> Self {
        NegconCalibration {
            twist: [0x40, 0x78, 0x88, 0xC0],
            press: [[0x10, 0xF0]; 3],
        }
    }
}

impl NegconCalibration {
    /// The twist byte scaled (`800830CC`).
    pub fn twist(&self, v: u8) -> u8 {
        let [lo, clo, chi, hi] = self.twist.map(i32::from);
        let v = i32::from(v);
        (if v < lo {
            0
        } else if v < clo {
            ((v - lo) << 7) / (clo - lo).max(1)
        } else if v < chi {
            128
        } else if v < hi {
            128 + ((v - chi) << 7) / (hi - chi).max(1)
        } else {
            255
        })
        .clamp(0, 255) as u8
    }

    /// Pressure `k` (0 I, 1 II, 2 L) scaled (`80083160`).
    pub fn press(&self, k: usize, v: u8) -> u8 {
        let [lo, hi] = self.press[k.min(2)].map(i32::from);
        let v = i32::from(v);
        (if v < lo {
            0
        } else if v >= hi {
            255
        } else {
            ((v - lo) << 8) / (hi - lo).max(1)
        })
        .clamp(0, 255) as u8
    }
}

/// A set-up row: the eleven slots' codes (< 80h a button, `code & 31` of the internal word; 80h.. an axis,
/// `code & 1F` the axis, `(code >> 5) & 3` whole / low half / high half / folded).
pub type SetupRow = [u8; 11];

/// A player's controller set-up: the four rows (digital, analog, neGcon, JogCon) and the neGcon calibration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControllerSetup {
    pub rows: [SetupRow; 4],
    pub negcon: NegconCalibration,
}

/// The size of a player's set-up block in a save (four rows, vibration, the editor's bytes, the calibration).
pub const SETUP_BLOCK: usize = 82;

impl Default for ControllerSetup {
    /// GT2's default rows (every card seen).
    fn default() -> Self {
        ControllerSetup {
            rows: [
                [0x02, 0x03, 0x09, 0x0A, 0x0B, 0x08, 0x0D, 0x05, 0x0C, 0x04, 0x00],
                [0x82, 0x82, 0x09, 0x0A, 0x0B, 0x08, 0x0D, 0x05, 0x0C, 0x04, 0x00],
                [0x80, 0x80, 0x81, 0x82, 0x0B, 0x08, 0x00, 0x01, 0x0C, 0x04, 0x00],
                [0x80, 0x80, 0x09, 0x0A, 0x0B, 0x08, 0x0D, 0x05, 0x0C, 0x04, 0x01],
            ],
            negcon: NegconCalibration::default(),
        }
    }
}

impl ControllerSetup {
    /// From a save's 82-byte block (rows at 0, 11, 22, 33; calibration u16s at 62).
    pub fn from_block(b: &[u8; SETUP_BLOCK]) -> ControllerSetup {
        let mut rows = [[0u8; 11]; 4];
        for (k, r) in rows.iter_mut().enumerate() {
            r.copy_from_slice(&b[11 * k..11 * k + 11]);
        }
        let w = |i: usize| b[62 + 2 * i];
        ControllerSetup {
            rows,
            negcon: NegconCalibration {
                twist: [w(0), w(1), w(2), w(3)],
                press: [[w(4), w(5)], [w(6), w(7)], [w(8), w(9)]],
            },
        }
    }

    /// The row a report's kind reads (`80014BB4`): analog sticks the analog row, a neGcon its row, else digital.
    pub fn row(&self, kind: ReportKind) -> &SetupRow {
        &self.rows[match kind {
            ReportKind::Digital => 0,
            ReportKind::Sticks => 1,
            ReportKind::Negcon => 2,
        }]
    }

    /// The row as text (`82 82 09 ...`).
    pub fn row_text(row: &SetupRow) -> String {
        row.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }
}

/// How the pad library reads a report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReportKind {
    /// Buttons only (a digital pad, a DualShock in digital mode): no analog axes.
    #[default]
    Digital,
    /// A DualShock in analog mode: four stick bytes (`RX RY LX LY`) through the dead zone.
    Sticks,
    /// A neGcon: twist, I, II, L through the calibration.
    Negcon,
}

/// A controller's report for a frame: the buttons held (wire bits) and the four analog bytes as the pad sends them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadReport {
    pub kind: ReportKind,
    pub wire: u16,
    pub bytes: [u8; 4],
}

/// The logical pad of one frame (`80014BB4`): the internal held word through the row; an axis slot takes its
/// channel when its axis is live (`analog`: a bit per axis).
pub fn map_row(held: u32, analog: u16, axes: [u8; 4], row: &SetupRow) -> LogicalPad {
    let mut l = LogicalPad::default();
    for (i, &c) in row.iter().enumerate() {
        if c < 0x80 {
            l.held |= (held >> (c & 31) & 1) << i;
            continue;
        }
        let a = usize::from(c & 0x1F);
        if a >= 4 || analog & (1 << a) == 0 {
            continue;
        }
        l.analog |= 1 << i;
        let v = i32::from(axes[a]);
        let v = match (c >> 5) & 3 {
            0 => v,
            m => {
                let h = match m {
                    1 => 127 - v,
                    2 => v - 128,
                    _ => {
                        if v < 128 {
                            127 - v
                        } else {
                            v - 128
                        }
                    }
                };
                h.clamp(0, 127) << 1
            }
        };
        if i < 4 {
            l.channels[i] = v as u16;
        }
    }
    l
}

/// A frame's record from a report through the player's set-up: the internal word (a neGcon's L past 80h is the L
/// button), the axes (dead zone or calibration), the row, `80013C90`; the race pad word is the internal word.
pub fn frame_record(r: &PadReport, setup: &ControllerSetup) -> FrameRecord {
    let mut held = internal(r.wire);
    let (analog, axes) = match r.kind {
        ReportKind::Digital => (0, [128; 4]),
        ReportKind::Sticks => (0x0F, r.bytes.map(stick_dead_zone)),
        ReportKind::Negcon => {
            let c = &setup.negcon;
            let axes = [
                c.twist(r.bytes[0]),
                c.press(0, r.bytes[1]),
                c.press(1, r.bytes[2]),
                c.press(2, r.bytes[3]),
            ];
            if axes[3] > 0x80 {
                held |= 1 << 4;
            }
            (0x0F, axes)
        }
    };
    let logical = map_row(held, analog, axes, setup.row(r.kind));
    FrameRecord {
        command: PadCommand::from_pad(&logical),
        race_held: held,
    }
}

/// The logical slot GT2's camera reads for the view change (slot 8, pressed; R1 on the default rows).
pub const VIEW_CHANGE_SLOT: usize = 8;

/// The logical slot GT2's camera reads for looking back (slot 9, held; L1 on the default rows).
pub const LOOK_BACK_SLOT: usize = 9;

/// Whether a report holds the view-change control through the player's set-up (`80014BB4`'s map, logical slot 8; the
/// camera takes its press, `800102D8`). The record the physics reads carries no camera slots, so the camera gets it
/// apart from [`frame_record`].
pub fn view_change_held(r: &PadReport, setup: &ControllerSetup) -> bool {
    slot_held(r, setup, VIEW_CHANGE_SLOT)
}

/// Whether a report holds the look-back control ([`LOOK_BACK_SLOT`]; the camera's, as the view change).
pub fn look_back_held(r: &PadReport, setup: &ControllerSetup) -> bool {
    slot_held(r, setup, LOOK_BACK_SLOT)
}

fn slot_held(r: &PadReport, setup: &ControllerSetup, slot: usize) -> bool {
    map_row(internal(r.wire), 0, [128; 4], setup.row(r.kind)).held >> slot & 1 != 0
}

#[cfg(test)]
mod tests;
