//! The race's sound without a device: `--replay FILE --sound-wav OUT.wav --at A..B` plays a recording back headless
//! and writes the mixer's output for ticks A..B to a 16-bit stereo WAV at 48 kHz.
//!
//! The commands are [`audio::race`]'s, the same the window's sound sends its device, with every recording read
//! before its tick is mixed. A player's car with no recordings is silent here. `--ear X,Y,Z` (course space, m),
//! `--mute-loops` and `--solo N,N...` narrow what is heard ([`Listen`]), to measure a part of the sound alone.
//! Nothing here touches the game.

use std::path::{Path, PathBuf};

use audio::music::Music;
use audio::race::{Listen, Note, Race, Reading};
use engine_audio::{Command, Mixer};

use crate::Res;
use crate::sound_rows::{heard, scene, tick};

/// The WAV's rate (a window's device commonly runs at 48 kHz).
pub(crate) const RATE: u32 = 48_000;

/// The WAV's line for a note of the race's sound (None: nothing to say).
fn line(n: Note) -> Option<String> {
    match n {
        Note::Plays { .. } => None,
        Note::NoRecord { car } => Some(format!("{car}: no engine sound record")),
        Note::Failed { car, why } => Some(format!("{car}: {why}")),
        Note::NoCarThread { why } | Note::NoStartThread { why } => Some(format!("no loading thread ({why})")),
        Note::Start { why } => Some(why.to_string()),
        Note::Others(line) => Some(line),
    }
}

/// The race's sound mixed a tick at a time, and the ticks kept for the WAV.
pub(crate) struct WavSound {
    mixer: Mixer,
    race: Race,
    /// Where it is heard from (None: the views' own cameras).
    ear: Option<[f64; 3]>,
    /// The music (None: without).
    music: Option<Music>,
    /// The mixer's time, the kept ticks' most voices and player 1's car's places at the first and the last of them.
    spent: std::time::Duration,
    voices: usize,
    places: Option<[[f64; 3]; 2]>,
    /// By car: how near it came to the ear in the kept ticks, m, and when.
    nearest: Vec<(f64, u64)>,
    /// The ticks to keep (inclusive).
    from: u64,
    to: u64,
    /// The kept frames, interleaved left and right.
    samples: Vec<i16>,
    /// The lines worth saying, in the order they came.
    said: Vec<String>,
}

/// game.log's line for where GT2's boot reverb came from.
pub(crate) fn reverb_line(from: &audio::reverb::PresetFrom) -> String {
    match from {
        audio::reverb::PresetFrom::Disc(part) => {
            format!("sound: reverb Studio C (mode 4) from {part}, depth 4095 of 32768")
        }
        audio::reverb::PresetFrom::Table(why) => {
            format!("sound: reverb Studio C from PsyQ's table ({why}), depth 4095 of 32768")
        }
    }
}

impl WavSound {
    /// Ticks `from..=to` kept; GT2's boot reverb from the first GT2 install among `roots`. `listen`: what of the
    /// race is heard. `music`: with it.
    pub(crate) fn new(from: u64, to: u64, roots: &[PathBuf], listen: Listen, music: Option<Music>) -> WavSound {
        let mut mixer = Mixer::new(RATE);
        let (reverb, came_from) = audio::reverb::boot(roots);
        mixer.apply(Command::Reverb(Some(reverb)));
        let mut said = vec![reverb_line(&came_from)];
        let ear = listen.ear;
        let race = Race::load(roots, Reading::AT_ONCE, listen, &mut |n| said.extend(line(n)));
        WavSound {
            music,
            mixer,
            race,
            ear,
            spent: Default::default(),
            voices: 0,
            places: None,
            nearest: Vec::new(),
            from,
            to,
            samples: Vec::new(),
            said,
        }
    }

    /// One tick: the snapshot's commands into the mixer, a tick of output rendered (kept when in range).
    pub(crate) fn tick(&mut self, s: &game::Snapshot) {
        let race = heard(s);
        let first = race.and_then(|r| r.heard.cars.first());
        let said = &mut self.said;
        for c in self.race.frame(race.map(tick).as_ref(), true, &mut |n| said.extend(line(n))) {
            self.mixer.apply(c);
        }
        // one tick of output (at 30 ticks a second: 1600 frames)
        let n = (RATE as u64 / s.rate.hz()) as usize;
        if let Some(m) = &mut self.music {
            let said = &mut self.said;
            m.set_race(s.host.race_music);
            for c in m.frame(scene(s, true), s.music, &mut |l| said.push(format!("{l} at tick {}", s.tick))) {
                self.mixer.apply(c);
            }
            m.wait_for(n);
        }
        let mut out = vec![[0.0f32; 2]; n];
        let started = std::time::Instant::now();
        self.mixer.render(&mut out);
        if (self.from..=self.to).contains(&s.tick) {
            self.spent += started.elapsed();
            self.voices = self.voices.max(self.mixer.playing());
            let ear = self.ear.or(race.and_then(|r| r.heard.ears.first()).map(|e| e.place));
            if let (Some(r), Some(at)) = (race, ear) {
                self.nearest.resize(r.heard.cars.len(), (f64::MAX, 0));
                for (n, c) in self.nearest.iter_mut().zip(&r.heard.cars) {
                    let d: f64 = (0..3).map(|i| (c.place[i] - at[i]).powi(2)).sum::<f64>().sqrt();
                    if d < n.0 {
                        *n = (d, s.tick);
                    }
                }
            }
            if let Some(c) = first {
                self.places = Some([self.places.map_or(c.place, |p| p[0]), c.place]);
            }
            for f in out {
                for ch in f {
                    self.samples.push((ch.clamp(-1.0, 1.0) * 32767.0).round() as i16);
                }
            }
        }
    }

    /// Writes the kept frames to `path` (16-bit PCM, stereo, [`RATE`]); the lines worth saying.
    pub(crate) fn write(&self, path: &Path) -> Res<Vec<String>> {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(path, wav(&self.samples, RATE)).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut lines = self.said.clone();
        lines.push(format!(
            "sound WAV {}: ticks {}..{}, {:.2} s",
            path.display(),
            self.from,
            self.to,
            self.samples.len() as f64 / 2.0 / f64::from(RATE)
        ));
        let peak = self.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        let full = self.samples.iter().filter(|s| s.unsigned_abs() >= 32767).count();
        let seconds = self.samples.len() as f64 / 2.0 / f64::from(RATE);
        lines.push(format!(
            "sound WAV: peak {:.2} dBFS, turned down {:.2} dB at most, {full} samples at full scale; at most {} voices, the mixer {:.2} ms a second",
            20.0 * (f64::from(peak.max(1)) / 32767.0).log10(),
            20.0 * (1.0 / self.mixer.limited()).log10(),
            self.voices,
            self.spent.as_secs_f64() * 1e3 / seconds.max(1e-9)
        ));
        if let Some([a, b]) = self.places {
            let at = |p: [f64; 3]| p.map(|c| format!("{c:.1}")).join(",");
            lines.push(format!("sound WAV: player 1's car from {} to {}", at(a), at(b)));
        }
        let near: Vec<String> = self.nearest.iter().map(|(d, t)| format!("{d:.1} m at {t}")).collect();
        lines.push(format!("sound WAV: the cars' nearest: {}", near.join(", ")));
        Ok(lines)
    }
}

/// `X,Y,Z`.
pub(crate) fn place(t: &str) -> Res<[f64; 3]> {
    let p: Vec<f64> = t.split(',').filter_map(|c| c.trim().parse().ok()).collect();
    <[f64; 3]>::try_from(p).map_err(|_| format!("--ear: {t:?}: X,Y,Z in meters"))
}

/// A 16-bit stereo PCM WAV file of `samples` (interleaved).
fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&2u16.to_le_bytes()); // stereo
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests;
