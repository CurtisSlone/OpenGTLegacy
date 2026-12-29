//! The reports of Sony's controllers: what one says ([`read`]) and how the motors are told ([`motors`]).
//!
//! The layouts are facts from public sources: the Linux kernel's `hid-playstation` driver (written by Sony) and SDL's drivers
//! for these controllers. The code is this crate's own. The tests check it against the documents, not against a
//! device.
//!
//! * By cable every report is `01` and 64 bytes long.
//! * By Bluetooth they start with a short `01` of 10 bytes. Once something asked for the calibration they send the long one:
//!   `31` (DualSense) or `11` (DualShock 4), 78 bytes with a checksum. Windows may hand over either with zeros behind it.

use crate::PadSnapshot;
use crate::rumble::Motors;

/// Sony's vendor id.
pub(crate) const SONY: u16 = 0x054C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Model {
    DualSense,
    DualSenseEdge,
    DualShock4,
}

impl Model {
    pub(crate) fn of(vendor: u16, product: u16) -> Option<Model> {
        match (vendor, product) {
            (SONY, 0x0CE6) => Some(Model::DualSense),
            (SONY, 0x0DF2) => Some(Model::DualSenseEdge),
            (SONY, 0x05C4 | 0x09CC) => Some(Model::DualShock4),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Model::DualSense => "DualSense",
            Model::DualSenseEdge => "DualSense Edge",
            Model::DualShock4 => "DualShock 4",
        }
    }

    /// The feature report whose reading turns the long Bluetooth reports on (the calibration).
    pub(crate) const CALIBRATION: u8 = 0x05;

    /// The feature report with the firmware's version (DualSense).
    pub(crate) const FIRMWARE: u8 = 0x20;

    /// Whether the motors are told the newer way, which feels as older controllers' motors do: the Edge, and a DualSense with
    /// firmware 2.24 or later. `firmware` is the feature report; without it the older way, which every one knows.
    pub(crate) fn newer_motors(self, firmware: Option<&[u8]>) -> bool {
        let version = || Some(u16::from_le_bytes([*firmware?.get(44)?, *firmware?.get(45)?]));
        match self {
            Model::DualSense => version().is_some_and(|v| v >= 0x0224),
            Model::DualSenseEdge => true,
            Model::DualShock4 => false,
        }
    }

    /// The feature report with the controller's own address.
    pub(crate) fn pairing(self) -> u8 {
        match self {
            Model::DualShock4 => 0x12,
            _ => 0x09,
        }
    }
}

/// How the controller is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    Usb,
    Bluetooth,
}

impl Link {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Link::Usb => "USB",
            Link::Bluetooth => "Bluetooth",
        }
    }
}

/// Which kind of report it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Full,
    /// Bluetooth's short one.
    Short,
}

/// A report that cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bad {
    Empty,
    /// Not one of this controller's.
    Unknown(u8),
    /// Cut off.
    Length { id: u8, has: usize, needs: usize },
    Checksum { has: u32, needs: u32 },
}

impl std::fmt::Display for Bad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Bad::Empty => write!(f, "an empty report"),
            Bad::Unknown(id) => write!(f, "an unknown report {id:02x}"),
            Bad::Length { id, has, needs } => write!(f, "report {id:02x} has {has} bytes of {needs}"),
            Bad::Checksum { has, needs } => write!(f, "a checksum is {has:08x}, not {needs:08x}"),
        }
    }
}

const USB_LEN: usize = 64;
const SHORT_LEN: usize = 10;
const BLUETOOTH_LEN: usize = 78;
/// The byte the checksum starts with before the report itself: for what comes in, and what goes out.
const SEED_IN: u8 = 0xA1;
const SEED_OUT: u8 = 0xA2;

/// The usual CRC-32 (as zip's) of `seed` and `bytes`.
fn crc32(seed: u8, bytes: &[u8]) -> u32 {
    let step = |crc: u32, b: &u8| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 })
    };
    !std::iter::once(&seed).chain(bytes).fold(u32::MAX, step)
}

/// The first `N` bytes of `r` (longer is fine).
fn whole<const N: usize>(r: &[u8]) -> Result<&[u8; N], Bad> {
    let id = *r.first().ok_or(Bad::Empty)?;
    r.first_chunk().ok_or(Bad::Length { id, has: r.len(), needs: N })
}

/// The checksum at the end of a long Bluetooth report.
fn checked(r: &[u8; BLUETOOTH_LEN]) -> Result<(), Bad> {
    let (body, sum) = r.split_at(BLUETOOTH_LEN - 4);
    let has = u32::from_le_bytes([sum[0], sum[1], sum[2], sum[3]]);
    let needs = crc32(SEED_IN, body);
    if has == needs { Ok(()) } else { Err(Bad::Checksum { has, needs }) }
}

/// A report as it came, its id first. None: a good one that says nothing about the controls.
pub(crate) fn read(model: Model, link: Link, r: &[u8]) -> Result<Option<(PadSnapshot, Kind)>, Bad> {
    let id = *r.first().ok_or(Bad::Empty)?;
    Ok(match (model, link, id) {
        // (the DualShock 4's short one is the start of its long one)
        (Model::DualShock4, Link::Usb, 0x01) => {
            let r: &[u8; USB_LEN] = whole(r)?;
            Some((controls([r[1], r[2], r[3], r[4], r[5], r[6], r[8], r[9]]), Kind::Full))
        }
        (_, Link::Bluetooth, 0x01) => {
            let r: &[u8; SHORT_LEN] = whole(r)?;
            Some((controls([r[1], r[2], r[3], r[4], r[5], r[6], r[8], r[9]]), Kind::Short))
        }
        (_, Link::Usb, 0x01) => {
            let r: &[u8; USB_LEN] = whole(r)?;
            Some((controls([r[1], r[2], r[3], r[4], r[8], r[9], r[5], r[6]]), Kind::Full))
        }
        (Model::DualShock4, _, 0x11) => {
            let r = whole(r)?;
            checked(r)?;
            // (its second byte says whether the controls are in it)
            (r[1] & 0x80 != 0).then(|| (controls([r[3], r[4], r[5], r[6], r[7], r[8], r[10], r[11]]), Kind::Full))
        }
        // (the other long ones carry sound)
        (Model::DualShock4, Link::Bluetooth, 0x12..=0x19) => None,
        (Model::DualSense | Model::DualSenseEdge, _, 0x31) => {
            let r = whole(r)?;
            checked(r)?;
            Some((controls([r[2], r[3], r[4], r[5], r[9], r[10], r[6], r[7]]), Kind::Full))
        }
        _ => return Err(Bad::Unknown(id)),
    })
}

/// The sticks (left x, y, right x, y; down is more), the two button bytes, L2 and R2.
fn controls([lx, ly, rx, ry, one, two, l2, r2]: [u8; 8]) -> PadSnapshot {
    // the D-pad: 0 up, then round by the clock in eighths, 8 and up nothing
    let hat = one & 0x0F;
    let on = |b: u8, bit: u8| b & bit != 0;
    PadSnapshot {
        up: matches!(hat, 7 | 0 | 1),
        right: matches!(hat, 1..=3),
        down: matches!(hat, 3..=5),
        left: matches!(hat, 5..=7),
        x: on(one, 0x10),
        a: on(one, 0x20),
        b: on(one, 0x40),
        y: on(one, 0x80),
        lb: on(two, 0x01),
        rb: on(two, 0x02),
        // (0x04 and 0x08 are L2 and R2 as buttons; their travel says it)
        back: on(two, 0x10),
        start: on(two, 0x20),
        l3: on(two, 0x40),
        r3: on(two, 0x80),
        lt: l2,
        rt: r2,
        lx: stick(lx),
        ly: stick(ly).saturating_neg(),
        rx: stick(rx),
        ry: stick(ry).saturating_neg(),
    }
}

/// 0 to 255 with 128 in the middle, as -32768 to 32767 with 0 there.
fn stick(v: u8) -> i16 {
    let d = i32::from(v) - 128;
    (if d < 0 { d * 256 } else { d * 32767 / 127 }) as i16
}

/// The report that sets the motors; `count` goes up by one with each (the DualSense wants it by Bluetooth).
///
/// Only the motors are marked as given, so the lights, the sound and the triggers stay as they are. The DualSense's
/// triggers have their places here too: the bytes from 10 (R2) and 21 (L2) of its block, 11 each, with the marks 0x04 and
/// 0x08 in the block's first byte.
///
/// `newer`: [`Model::newer_motors`]. The DualSense's older way is about twice as strong, so it gets half (as SDL does).
pub(crate) fn motors(model: Model, link: Link, newer: bool, m: Motors, count: u8) -> Vec<u8> {
    // (0x02: these levels, not the sound's vibration; 0x01: the older way; the newer one is a mark in the byte 38 of the block)
    let (way, newest, half) = if newer { (0x02, 0x04, m) } else { (0x03, 0, Motors { strong: m.strong.div_ceil(2), weak: m.weak.div_ceil(2) }) };
    match (model, link) {
        (Model::DualShock4, Link::Usb) => {
            let mut r = vec![0; 32];
            r[0] = 0x05;
            r[1..6].copy_from_slice(&[0x01, 0, 0, m.weak, m.strong]);
            r
        }
        (Model::DualShock4, Link::Bluetooth) => {
            let mut r = vec![0; BLUETOOTH_LEN];
            // (0x80: controls, 0x40: with a checksum, 4: the controller's reports every 4 ms, as they come)
            r[..2].copy_from_slice(&[0x11, 0xC4]);
            r[3..8].copy_from_slice(&[0x01, 0, 0, m.weak, m.strong]);
            signed(r)
        }
        (_, Link::Usb) => {
            let mut r = vec![0; 48];
            r[..5].copy_from_slice(&[0x02, way, 0, half.weak, half.strong]);
            r[1 + 38] = newest;
            r
        }
        (_, Link::Bluetooth) => {
            let mut r = vec![0; BLUETOOTH_LEN];
            r[..3].copy_from_slice(&[0x31, count << 4, 0x10]);
            r[3..7].copy_from_slice(&[way, 0, half.weak, half.strong]);
            r[3 + 38] = newest;
            signed(r)
        }
    }
}

/// `r` with the checksum in its last four bytes.
fn signed(mut r: Vec<u8>) -> Vec<u8> {
    let at = r.len() - 4;
    let sum = crc32(SEED_OUT, &r[..at]);
    r[at..].copy_from_slice(&sum.to_le_bytes());
    r
}

/// The controller's own address: from its pairing report, or from the serial number Windows has for a Bluetooth one. The
/// same controller by cable and by Bluetooth has the same.
pub(crate) fn address(pairing: &[u8]) -> Option<[u8; 6]> {
    let mut a: [u8; 6] = pairing.get(1..7)?.try_into().ok()?;
    a.reverse();
    (a != [0; 6]).then_some(a)
}

pub(crate) fn address_in(serial: &str) -> Option<[u8; 6]> {
    let hex: Vec<u8> = serial.chars().filter(|c| !matches!(c, ':' | '-')).map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let hex: [u8; 12] = hex.try_into().ok()?;
    let a = std::array::from_fn(|i| hex[2 * i] << 4 | hex[2 * i + 1]);
    (a != [0; 6]).then_some(a)
}

#[cfg(test)]
mod tests;
