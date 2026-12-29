//! CARSOUND: one GT2 car's engine banks from an install, through its `EngineSound` record, read and decoded (PS
//! ADPCM), and its blow-off and tarmac squeal (tones 10 and 11 of `sound/se01.ins`). Needs a GT2 install made with
//! items version 10 or later: `GT2_SOUND_INSTALLED` (default `~/.cache/gt-legacy/ovol/gt2`).
//!
//! `cargo test --release -p audio --test gt2_bank -- --ignored --nocapture`

use std::path::PathBuf;

use ovol::io::read::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::engine_sound::{BankRole, EffectRole, EngineSound};
use ovol::models::records::origin::Origin;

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

/// The first GT2 car (by content ID) whose record names a set.
#[test]
#[ignore = "needs a GT2 install with engine sound records (GT2_SOUND_INSTALLED)"]
fn a_gt2_car_s_banks_decode() {
    let root = root();
    let o = Ovol::open(&root).expect("the install");
    let cars = std::fs::read_dir(root.join("gt2/cars")).expect("cars folder");
    let mut ids: Vec<String> = cars
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".ovf").map(String::from))
        .collect();
    ids.sort();
    let (car, r) = ids
        .iter()
        .find_map(|id| {
            let c = o.read_record::<Car>(&key(id, Kind::Car, 0))?.ok()?;
            let r = c.engine_sound.clone()?;
            Some((c, r))
        })
        .expect("a car with an engine sound");
    let es = o
        .read_record::<EngineSound>(&key(&r.part, Kind::EngineSound, r.file))
        .unwrap()
        .unwrap();
    assert_eq!(es.banks.len(), 9, "{}: GT2 sets have nine banks", es.id);
    // each bank's source number names the file its set number and role say (the part's origin lists the files)
    for b in &es.banks {
        let origin = o
            .read_record::<Origin>(&key(&b.source.part, Kind::Origin, 0))
            .unwrap()
            .unwrap();
        let name = &origin.inputs[b.source.file as usize].name;
        let want = match b.role {
            BankRole::Engine => format!("engine/{:05}.es", es.set),
            r => {
                let i = BankRole::ALL.iter().position(|x| *x == r).unwrap();
                let (k, n) = if i <= 4 { ("n", i - 1) } else { ("t", i - 5) };
                format!("engine/{:05}_{k}{n}.es", es.set)
            }
        };
        assert_eq!(name, &want, "{:?}", b.role);
    }
    let e = es.effect(EffectRole::BlowOff).expect("GT2 sets carry the blow-off");
    let origin = o
        .read_record::<Origin>(&key(&e.source.part, Kind::Origin, 0))
        .unwrap()
        .unwrap();
    assert_eq!(origin.inputs[e.source.file as usize].name, "sound/se01.ins");
    let banks = audio::bank::load(&root, &car.id, 0).unwrap().expect("the car's banks");
    for (what, bank) in [("engine", &banks.engine), ("exhaust", &banks.exhaust)] {
        let bank = bank.as_ref().unwrap();
        assert!(!bank.recordings.is_empty());
        for (k, r) in bank.recordings.iter().enumerate() {
            assert!(r.samples.len() >= 2 * 28 && r.samples.len() % 28 == 0, "{what} {k}");
            assert!(r.loop_start < r.samples.len(), "{what} {k}");
            let peak = r.samples.iter().map(|s| i32::from(*s).abs()).max().unwrap();
            let rms = (r.samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / r.samples.len() as f64).sqrt();
            // a recorded engine: loud, not clipped flat, not silence
            assert!(
                peak > 2000 && rms > 300.0 && rms < 28000.0,
                "{what} {k}: peak {peak} rms {rms:.0}"
            );
            println!(
                "{} {what} {k}: {} rpm ({}..{}), level {}, pitch {}, {} samples, loop at {}, peak {peak}, rms {rms:.0}",
                es.id,
                r.ref_rpm,
                r.lo_rpm,
                r.hi_rpm,
                r.volume,
                r.pitch,
                r.samples.len(),
                r.loop_start
            );
        }
    }
    let b = banks.blow_off.as_ref().expect("the blow-off decodes");
    let peak = b.samples.iter().map(|s| i32::from(*s).abs()).max().unwrap();
    assert!(
        b.loop_start.is_none() && peak > 1000,
        "blow-off: loop {:?}, peak {peak}",
        b.loop_start
    );
    println!(
        "blow-off: {} samples ({:.2} s at pitch {}), level {}, peak {peak}",
        b.samples.len(),
        b.samples.len() as f64 / (44100.0 * f64::from(b.pitch) / 4096.0),
        b.pitch,
        b.volume
    );
    assert!(es.effect(EffectRole::Squeal).is_some(), "GT2 sets carry the squeal");
    let q = banks.squeal.as_ref().expect("the squeal decodes");
    let peak = q.samples.iter().map(|s| i32::from(*s).abs()).max().unwrap();
    assert!(peak > 1000, "squeal: peak {peak}");
    println!(
        "squeal: {} samples, loop {:?}, pitch {}, level {}, peak {peak}",
        q.samples.len(),
        q.loop_start,
        q.pitch,
        q.volume
    );
    println!(
        "{}: {} ({})",
        car.id,
        es.id,
        banks.exhaust_role.map_or("none".into(), |r| format!("{r:?}"))
    );
}
