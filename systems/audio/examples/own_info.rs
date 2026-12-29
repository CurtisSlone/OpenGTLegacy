//! `cargo run -p audio --example own_info -- ROOT...`: each install's race effects: length, loop,
//! pitch, level and how loud the recording is, dB of full scale, with its own level. Read only.

use audio::bank::{Effect, PITCH_RATE, Shelf};

fn rms_db(s: &[i16], volume: i16) -> f64 {
    let mean = s.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / s.len().max(1) as f64;
    20.0 * (mean.sqrt() / 32768.0 * f64::from(volume) / 16384.0).max(1e-9).log10()
}

fn show(name: &str, e: &Effect) {
    let body = &e.samples[e.loop_start.unwrap_or(0).min(e.samples.len())..];
    let peak = e.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let ratio = f64::from(e.pitch) / 4096.0;
    println!(
        "  {name:13} {:.2} s at {ratio:.3}, loop {:?}, level {:.3}, peak {:.2}, {:.1} dB",
        e.samples.len() as f64 / f64::from(PITCH_RATE) / ratio,
        e.loop_start,
        f64::from(e.volume) / 16384.0,
        f64::from(peak) / 32768.0,
        rms_db(body, e.volume)
    );
}

fn main() -> Result<(), String> {
    let roots: Vec<std::path::PathBuf> = std::env::args().skip(1).map(Into::into).collect();
    for root in &roots {
        println!("{}", root.display());
        let shelf = Shelf::new(&roots);
        if let Some(l) = shelf.loops(root)? {
            for (n, l) in ["whine", "kerb", "dirt"].iter().zip(l.iter()) {
                if let Some(l) = l {
                    show(n, &l.effect)
                }
            }
        }
        let t = shelf.tires(root)?;
        if let Some(w) = &t.why {
            println!("  {w}")
        }
        if let Some(s) = &t.squeal {
            show("squeal", s)
        }
        if let Some(b) = &t.blow_off {
            show("blow-off", b)
        }
        if let Some(c) = shelf.crash(root)? {
            show("clash", &c.wall);
            show("clash2", &c.car)
        }
        let Some(own) = &t.own else { continue };
        for r in own.wind.iter().flat_map(|b| &b.recordings) {
            let e = Effect { volume: r.volume, pitch: r.pitch, samples: r.samples.clone(), loop_start: Some(r.loop_start) };
            show(&format!("wind {}", r.ref_rpm), &e)
        }
        let (road, cabin) = (("road", &own.road), ("cabin", &own.cabin));
        let effects = [("rumble", &own.rumble), ("loose", &own.loose), ("dirt", &own.dirt), road, cabin];
        for (n, e) in effects {
            if let Some(e) = e {
                show(n, e)
            }
        }
    }
    Ok(())
}
