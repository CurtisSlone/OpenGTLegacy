//! Every installed song decoded and measured: `song_levels OUT.tsv WAVDIR OVOL-ROOT...`. A line a song:
//! title, use, name, seconds told, seconds decoded, level over the whole song and of its loudest 3 seconds (dB of full
//! scale, RMS over both sides), peak, samples at full scale, and the milliseconds it took. The first 20 seconds of each title's first
//! song of each use go to WAVDIR.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use audio::songs::{Reader, Songs, Use};

fn db(square: f64) -> f64 {
    10.0 * (square.max(1.0) / (32768.0 * 32768.0)).log10()
}

fn wav(path: &Path, rate: u32, frames: &[[i16; 2]]) -> std::io::Result<()> {
    let n = frames.len() as u32 * 4;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(rate.to_le_bytes());
    b.extend((rate * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend(n.to_le_bytes());
    b.extend(frames.iter().flatten().flat_map(|v| v.to_le_bytes()));
    std::fs::write(path, b)
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [out, dir, roots @ ..] = &a[..] else { return Err("song_levels OUT.tsv WAVDIR OVOL-ROOT...".into()) };
    let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    let t = Instant::now();
    let songs = Songs::read(&roots);
    println!("lists read in {} ms", t.elapsed().as_millis());
    songs.said.iter().for_each(|s| println!("{s}"));
    let mut tsv = String::new();
    for t in &songs.titles {
        let mut heard = [false; 2];
        for (k, s) in t.songs.iter().enumerate() {
            let started = Instant::now();
            let mut r = match Reader::open(s) {
                Ok(r) => r,
                Err(e) => {
                    println!("{}: {e}", s.shown());
                    continue;
                }
            };
            let mut all = Vec::new();
            while r.read(&mut all)? {}
            let ms = started.elapsed().as_millis();
            let square = |f: &[[i16; 2]]| {
                f.iter().flatten().map(|v| f64::from(*v).powi(2)).sum::<f64>() / (f.len() * 2).max(1) as f64
            };
            let loudest = all.chunks(r.rate() as usize * 3).map(square).fold(0.0, f64::max);
            let peak = all.iter().flatten().map(|v| v.unsigned_abs()).max().unwrap_or(0);
            let full = all.iter().flatten().filter(|v| **v == i16::MAX || **v == i16::MIN).count();
            let seconds = all.len() as f32 / r.rate() as f32;
            let _ = writeln!(
                tsv,
                "{:?}\t{:?}\t{}\t{:.1}\t{seconds:.1}\t{:.1}\t{:.1}\t{peak}\t{full}\t{ms}",
                t.title,
                s.plays,
                s.shown(),
                s.seconds,
                db(square(&all)),
                db(loudest),
            );
            if !std::mem::replace(&mut heard[usize::from(s.plays == Use::Menu)], true) {
                let n = all.len().min(r.rate() as usize * 20);
                let path = Path::new(dir).join(format!("{:?}-{k}-{:?}.wav", t.title, s.plays));
                wav(&path, r.rate(), &all[..n]).map_err(|e| e.to_string())?;
            }
        }
    }
    std::fs::write(out, tsv).map_err(|e| e.to_string())
}
