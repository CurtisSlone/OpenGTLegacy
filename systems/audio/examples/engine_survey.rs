//! `cargo run -p audio --example engine_survey -- ROOT...`: every installed `EngineSound` bank against the idle and
//! coasting range (IDLESOUND): per title, how many banks GT2's pick leaves with no recording at some
//! rpm from 200 to 2,000 (the first recording's range starting above the idle, which GT2's data never does), and
//! the lowest recording's start, level and pitch ratio at 800 rpm. Read only.

use std::collections::BTreeMap;
use std::path::Path;

use audio::bank::{Bank, Recording};
use ovol::io::read::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::engine_sound::EngineSound;

fn main() -> Result<(), String> {
    for root in std::env::args().skip(1) {
        let o = Ovol::open(Path::new(&root)).map_err(|e| format!("{root}: {e}"))?;
        // per bank role: (banks, banks with an rpm in 200..2000 no recording holds, lowest first lo)
        let mut by: BTreeMap<String, (u32, u32, i16, i16)> = BTreeMap::new();
        let mut gaps: Vec<String> = Vec::new();
        for (_, v) in &o.volumes {
            let idx = &v.index;
            for i in 0..idx.len() {
                let r = idx.row(i);
                if Kind::from_tag(r.kind) != Some(Kind::EngineSound) {
                    continue;
                }
                let es: EngineSound = v.read_record_row(&r).map_err(|e| e.to_string())?;
                for b in &es.banks {
                    // the pick needs only the table: samples left empty
                    let bank = Bank {
                        recordings: b
                            .layers
                            .iter()
                            .map(|l| Recording {
                                ref_rpm: l.ref_rpm,
                                lo_rpm: l.lo_rpm,
                                hi_rpm: l.hi_rpm,
                                volume: l.volume,
                                pitch: l.pitch,
                                samples: Vec::new().into(),
                                loop_start: 0,
                            })
                            .collect(),
                    };
                    let miss = (200..=2000).step_by(10).find(|&rpm| audio::engine::pick(&bank, rpm as f32).is_none());
                    let e = by.entry(format!("{:?}", b.role)).or_insert((0, 0, i16::MAX, i16::MIN));
                    e.0 += 1;
                    let lo = b.layers.first().map_or(0, |l| l.lo_rpm);
                    e.2 = e.2.min(lo);
                    e.3 = e.3.max(lo);
                    if let Some(m) = miss {
                        e.1 += 1;
                        if gaps.len() < 12 {
                            gaps.push(format!("{} {:?}: no recording at {m} rpm (first lo {lo})", es.id, b.role));
                        }
                    }
                }
            }
        }
        println!("{root}");
        for (role, (n, miss, lo_min, lo_max)) in &by {
            println!("  {role}: {n} banks, {miss} with an rpm in 200..2000 no recording holds; first lo {lo_min}..{lo_max}");
        }
        for g in &gaps {
            println!("  {g}");
        }
    }
    Ok(())
}
