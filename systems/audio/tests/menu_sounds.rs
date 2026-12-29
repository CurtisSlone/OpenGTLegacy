//! GT2's menu sounds from the installed GT2: every effect reads, is heard, and ends.
//!
//! `cargo test --release -p audio --test menu_sounds -- --ignored --nocapture`. `GT2_INSTALLED` (default
//! `~/.cache/gt-legacy/ovol/gt2`); `MENU_WAV=FILE` writes the nine effects after each other, two seconds each.

use std::path::PathBuf;

use engine_audio::{Command, Mixer};

/// What each effect is given to end: the longest, effect 4 (Arcade's cancel), takes 1.12 s.
const FRAMES: usize = 2 * 48_000;

#[test]
#[ignore = "needs the installed GT2 OVol"]
fn every_menu_sound_plays_and_ends() {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let root = std::env::var_os("GT2_INSTALLED").map_or_else(|| home.join(".cache/gt-legacy/ovol/gt2"), PathBuf::from);
    if !root.exists() {
        eprintln!("SKIP: {} missing", root.display());
        return;
    }
    let sounds = audio::menu::MenuSounds::load(&[root]).unwrap().expect("a GT2 install");
    let mut mixer = Mixer::new(48_000);
    mixer.apply(Command::Master(1.0));
    let mut all: Vec<i16> = Vec::new();
    for k in 0..audio::menu::PAIRS.len() {
        for c in sounds.play(k, 1.0) {
            mixer.apply(c);
        }
        let mut out = vec![[0.0f32; 2]; FRAMES];
        mixer.render(&mut out);
        let peak = |s: usize| out.iter().map(|f| f[s].abs()).fold(0.0, f32::max);
        let last = out.iter().rposition(|f| f[0].abs() + f[1].abs() > 0.001).unwrap_or(0);
        println!("effect {k}: left {:.2} right {:.2}, {:.0} ms, voices left {}", peak(0), peak(1), last as f64 / 48.0, mixer.playing());
        assert!(peak(0).max(peak(1)) > 0.02, "effect {k} is silent");
        assert_eq!(mixer.playing(), 0, "effect {k} does not end");
        all.extend(out.iter().flatten().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16));
    }
    if let Some(p) = std::env::var_os("MENU_WAV") {
        let n = all.len() as u32 * 2;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + n).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        b.extend_from_slice(&48_000u32.to_le_bytes());
        b.extend_from_slice(&192_000u32.to_le_bytes());
        b.extend_from_slice(b"\x04\0\x10\0data");
        b.extend_from_slice(&n.to_le_bytes());
        b.extend(all.iter().flat_map(|v| v.to_le_bytes()));
        std::fs::write(p, b).unwrap();
    }
}
