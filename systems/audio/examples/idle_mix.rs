//! `cargo run --release -p audio --example idle_mix -- ROOT CAR VARIANT OUT_DIR [RPM LOAD THROTTLE]`: the player's
//! engine held at one state (default GT2's grid idle: 600 rpm, intake byte 48, exhaust byte 32 of 128) through the
//! engine player and the mixer at 48 kHz, as the window plays it, in four takes: the chase and the inside view's
//! mix, each without and with GT2's boot reverb (REVERB). Each take is 4 s (the first second
//! settles the ramps and fills the reverb); it writes `OUT_DIR/<chase|inside>-<dry|reverb>.wav` (16-bit stereo) and
//! prints each take's peak. Read only.

use std::path::{Path, PathBuf};

use audio::CarInput;
use audio::engine::EnginePlayer;
use engine_audio::{Command, Mixer};

const RATE: u32 = 48_000;
const TICKS: usize = 120;

fn wav(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [root, car, variant, out, ..] = a.as_slice() else {
        return Err("idle_mix ROOT CAR VARIANT OUT_DIR [RPM LOAD THROTTLE]".into());
    };
    let num = |i: usize, d: f32| -> Result<f32, String> {
        a.get(i)
            .map_or(Ok(d), |s| s.parse().map_err(|_| format!("{s:?}: not a number")))
    };
    let (rpm, load, throttle) = (num(4, 600.0)?, num(5, 48.0)?, num(6, 32.0)?);
    let variant: u8 = variant.parse().map_err(|_| format!("{variant:?}: not a variant"))?;
    let banks = audio::bank::load(Path::new(root), car, variant)?.ok_or_else(|| format!("{car}: no engine sound"))?;
    println!("{car} plays {} (exhaust {:?})", banks.id, banks.exhaust_role);
    let (reverb, from) = audio::reverb::boot(&[PathBuf::from(root)]);
    println!("reverb from {from:?}");
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    for inside in [false, true] {
        for wet in [false, true] {
            let mut m = Mixer::new(RATE);
            if wet {
                m.apply(Command::Reverb(Some(reverb.clone())));
            }
            let mut p = EnginePlayer::new(banks.clone());
            let c = CarInput {
                rpm,
                load: load / 128.0,
                throttle: throttle / 128.0,
                inside,
                ..CarInput::default()
            };
            let mut samples = Vec::new();
            for _ in 0..TICKS {
                for cmd in p.frame(Some(&c)) {
                    m.apply(cmd);
                }
                let mut f = vec![[0.0f32; 2]; (RATE / 30) as usize];
                m.render(&mut f);
                for x in f {
                    for ch in x {
                        samples.push((ch.clamp(-1.0, 1.0) * 32767.0).round() as i16);
                    }
                }
            }
            let name = format!(
                "{}-{}.wav",
                if inside { "inside" } else { "chase" },
                if wet { "reverb" } else { "dry" }
            );
            let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            let path = out.join(&name);
            std::fs::write(&path, wav(&samples)).map_err(|e| format!("{}: {e}", path.display()))?;
            println!(
                "{name}: peak {peak} ({:.1} dBFS)",
                20.0 * (f64::from(peak.max(1)) / 32768.0).log10()
            );
        }
    }
    Ok(())
}
