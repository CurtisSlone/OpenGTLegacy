//! GT2's stored set-up (132 bytes, the garage car's tune as GT2's save and memory card hold it) to a [`Tune`]
//! (G2b). The save import's codec and what a fit
//! writes: every byte has a field, so decode then encode gives the same bytes.

use super::tune::{FrontRear, PartKind, PartStages, SetupFlags, Tune, TuneSettings, TuneWriteBack};

/// The stored set-up's size.
pub const SETUP_SIZE: usize = 0x84;

/// A stored set-up as a [`Tune`].
pub fn decode(b: &[u8; SETUP_SIZE]) -> Tune {
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let fr8 = |o: usize| FrontRear::new(b[o], b[o + 1]);
    let arr6 = |o: usize| -> [u8; 6] { std::array::from_fn(|i| b[o + i]) };
    let mut parts = PartStages::default();
    for (i, k) in PartKind::ALL.iter().enumerate() {
        parts.set(*k, u16at(4 + 2 * i));
    }
    Tune {
        wheel: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        parts,
        power_multiplier: u16at(0x3A),
        settings: TuneSettings {
            gear_ratios: std::array::from_fn(|i| u16at(0x3C + 2 * i)),
            final_drive: u16at(0x4C),
            auto_gear_level: b[0x4E],
            awd_split: b[0x4F],
            brake_balance: fr8(0x50),
            downforce: fr8(0x52),
            turbo: arr6(0x54),
            camber: fr8(0x5A),
            ride_height: fr8(0x5C),
            toe: fr8(0x5E),
            spring: fr8(0x60),
            damper_scale: fr8(0x62),
            dampers: std::array::from_fn(|i| b[0x64 + i]),
            stabilizer: fr8(0x6C),
            lsd_initial: fr8(0x6E),
            lsd_accel: fr8(0x70),
            lsd_decel: fr8(0x72),
            asc: b[0x74],
            tcs: b[0x75],
        },
        write_back: TuneWriteBack {
            engine_sound: u16at(0x76),
            muffler_sound: b[0x78],
            maker: b[0x79],
            flags: SetupFlags(b[0x7A]),
            fit_auto_level: b[0x7B],
            fit_final_drive: u16at(0x7C),
            fit_tire_stage: FrontRear::new(u16at(0x7E), u16at(0x80)),
            unknown_82: u16at(0x82),
        },
    }
}

/// A [`Tune`] as a stored set-up.
pub fn encode(t: &Tune) -> [u8; SETUP_SIZE] {
    let mut b = [0u8; SETUP_SIZE];
    let mut at = 0;
    let mut put = |x: &[u8]| {
        b[at..at + x.len()].copy_from_slice(x);
        at += x.len();
    };
    let fr = |v: FrontRear<u8>| [v.front, v.rear];
    put(&t.wheel.to_le_bytes());
    for k in PartKind::ALL {
        put(&t.parts.get(k).to_le_bytes());
    }
    put(&t.power_multiplier.to_le_bytes());
    let s = &t.settings;
    for r in s.gear_ratios {
        put(&r.to_le_bytes());
    }
    put(&s.final_drive.to_le_bytes());
    put(&[s.auto_gear_level, s.awd_split]);
    put(&fr(s.brake_balance));
    put(&fr(s.downforce));
    put(&s.turbo);
    for v in [s.camber, s.ride_height, s.toe, s.spring, s.damper_scale] {
        put(&fr(v));
    }
    put(&s.dampers);
    for v in [s.stabilizer, s.lsd_initial, s.lsd_accel, s.lsd_decel] {
        put(&fr(v));
    }
    put(&[s.asc, s.tcs]);
    let w = &t.write_back;
    put(&w.engine_sound.to_le_bytes());
    put(&[w.muffler_sound, w.maker, w.flags.0, w.fit_auto_level]);
    put(&w.fit_final_drive.to_le_bytes());
    put(&w.fit_tire_stage.front.to_le_bytes());
    put(&w.fit_tire_stage.rear.to_le_bytes());
    put(&w.unknown_82.to_le_bytes());
    b
}

#[cfg(test)]
mod tests;
