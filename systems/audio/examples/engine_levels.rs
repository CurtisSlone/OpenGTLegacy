//! `cargo run --release -p audio --example engine_levels -- ROOT...`: how loud every engine of an install is.
//! Each set of recordings is played once as the player's own car from behind, at full throttle and load, at eight
//! speeds from 40 % to 100 % of its range, through the mixer without reverb. Per title: the middle, the quietest and the
//! loudest, in dB of full scale. With `--list` every set; with `--plain`
//! without the boost each gets (`audio::bank::boost_db`). Read only.

use std::collections::BTreeMap;
use std::path::Path;

use audio::CarInput;
use audio::bank::{CarBanks, Shelf};
use audio::engine::EnginePlayer;
use engine_audio::{Command, Mixer};
use ovol::io::read::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;

const RATE: u32 = 48_000;
/// The mix is measured this far under the limiter, so that it never turns anything down.
const ROOM: f32 = 1.0 / 16.0;

fn db(v: f32) -> f32 {
    20.0 * v.max(1e-6).log10()
}

/// (power's root, highest peak) of a set's eight speeds, full scale = 1.
fn measure(b: &CarBanks) -> Option<(f32, f32)> {
    let top = [&b.engine, &b.exhaust].into_iter().flatten().flat_map(|b| &b.recordings).map(|r| r.ref_rpm).max()?;
    let (mut sum, mut n, mut peak) = (0.0f64, 0usize, 0.0f32);
    for k in 0..8 {
        let rpm = f32::from(top) * (0.4 + 0.6 * k as f32 / 7.0);
        let car = CarInput { rpm, load: 1.0, throttle: 1.0, ..CarInput::default() };
        let mut player = EnginePlayer::new(b.clone());
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Master(ROOM));
        for c in player.frame(Some(&car)) {
            mixer.apply(c);
        }
        let mut out = vec![[0.0f32; 2]; RATE as usize / 2];
        mixer.render(&mut out);
        // (the first tenth of a second is the levels coming up)
        for f in &out[RATE as usize / 10..] {
            let v = f[0] / ROOM;
            sum += f64::from(v * v);
            n += 1;
            peak = peak.max(v.abs());
        }
    }
    Some(((sum / n as f64).sqrt() as f32, peak))
}

fn main() -> Result<(), String> {
    let (flags, roots): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let list = flags.iter().any(|f| f == "--list");
    let plain = flags.iter().any(|f| f == "--plain");
    for root in &roots {
        let path = Path::new(root);
        let o = Ovol::open(path).map_err(|e| format!("{root}: {e}"))?;
        let mut ids = Vec::new();
        for (_, v) in &o.volumes {
            let idx = &v.index;
            for i in 0..idx.len() {
                let r = idx.row(i);
                if Kind::from_tag(r.kind) == Some(Kind::Car) {
                    let c: Car = v.read_record_row(&r).map_err(|e| e.to_string())?;
                    if let Some(s) = &c.engine_sound {
                        ids.push((s.part.clone(), c.id.clone()));
                    }
                }
            }
        }
        // one car for each set
        let sets: BTreeMap<String, String> = ids.into_iter().rev().collect();
        let mut all = Vec::new();
        for (set, car) in &sets {
            let Some(mut b) = Shelf::default().load(path, car, 0)? else { continue };
            if plain {
                b.boost_db = 0.0;
            }
            if let Some((rms, peak)) = measure(&b) {
                if list {
                    println!("{set}\t{car}\t{:.1}\t{:.1}\tboost {:.1}", db(rms), db(peak), b.boost_db);
                }
                all.push((db(rms), db(peak)));
            }
        }
        let print = |what: &str, of: fn(&(f32, f32)) -> f32| {
            let mut v: Vec<f32> = all.iter().map(of).collect();
            v.sort_by(f32::total_cmp);
            let at = |p: usize| v.get((v.len().saturating_sub(1)) * p / 100).copied().unwrap_or(f32::NAN);
            println!("{root}: {} sets, {what}: least {:.1}, 10 % {:.1}, middle {:.1}, 90 % {:.1}, most {:.1} dB", v.len(), at(0), at(10), at(50), at(90), at(100));
        };
        print("level", |x| x.0);
        print("peak", |x| x.1);
    }
    Ok(())
}
