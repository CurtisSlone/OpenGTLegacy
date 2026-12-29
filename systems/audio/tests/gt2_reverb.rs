//! REVERB: GT2's boot reverb read from an install's stored executable equals PsyQ's Studio C table (the fallback),
//! and the race effects GT Legacy plays (the blow-off, tone 10, and the squeal, tone 11, of `sound/se01.ins`) have
//! their reverb flag clear, as `audio::reverb::EFFECT_SENDS` says. Needs a GT2 install: `GT2_SOUND_INSTALLED`
//! (default `~/.cache/gt-legacy/ovol/gt2`).
//!
//! `cargo test --release -p audio --test gt2_reverb -- --ignored --nocapture`

use std::path::PathBuf;

use ovol::io::read::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::engine_sound::{EffectRole, EngineSound};

fn root() -> PathBuf {
    std::env::var_os("GT2_SOUND_INSTALLED")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol/gt2")
        })
}

fn key(id: &str, kind: Kind, sub: u32) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub,
    }
}

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize
}

#[test]
#[ignore = "needs a GT2 install (GT2_SOUND_INSTALLED)"]
fn the_disc_s_studio_c_and_the_effects_flags() {
    let root = root();
    let (p, part) = audio::reverb::from_install(&root)
        .expect("the executable reads")
        .expect("a GT2 install");
    assert_eq!(p.registers, audio::reverb::STUDIO_C, "{part}");
    assert_eq!(p.work_bytes, 28_640);
    let (s, from) = audio::reverb::boot(&[&root]);
    assert_eq!(from, audio::reverb::PresetFrom::Disc(part.clone()));
    assert_eq!(s.depth, [4095, 4095]);
    println!("{part}: Studio C, {} bytes", p.work_bytes);

    // the effects' bank, through the first car's record (every record carries the same two tones)
    let o = Ovol::open(&root).expect("the install");
    let mut ids: Vec<String> = std::fs::read_dir(root.join("gt2/cars"))
        .expect("cars folder")
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".ovf").map(String::from))
        .collect();
    ids.sort();
    let es = ids
        .iter()
        .find_map(|id| {
            let r = o.read_record::<Car>(&key(id, Kind::Car, 0))?.ok()?.engine_sound?;
            o.read_record::<EngineSound>(&key(&r.part, Kind::EngineSound, r.file))?
                .ok()
        })
        .expect("a car with an engine sound");
    let e = es.effect(EffectRole::BlowOff).expect("the blow-off");
    let bank = o
        .unpacked(&key(&e.source.part, Kind::Source, e.source.file))
        .expect("the bank")
        .expect("reads");
    assert_eq!(&bank[..4], b"INST");
    let (n, table) = (u32_at(&bank, 0x18), u32_at(&bank, 0x1C));
    let flags: Vec<u8> = (0..n).map(|t| bank[table + 20 * t + 0xA]).collect();
    println!("sound/se01.ins reverb flags by tone: {flags:?}");
    for tone in [10, 11] {
        assert_eq!(flags[tone] & 1 != 0, audio::reverb::EFFECT_SENDS, "tone {tone}");
    }
}
