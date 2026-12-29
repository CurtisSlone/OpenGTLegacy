//! A car's engine banks loaded for play: the car's `engine_sound` names its `EngineSound`
//! record; the record names each bank's stored source file and holds its table; each recording's PS ADPCM frames
//! are read from the source entry (only the range it needs) and decoded to 16-bit samples here, at load, off the
//! window's and the sim's threads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use engine_audio::adpcm;
use ovol::io::read::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::engine_sound::{BankRole, EffectRole, EngineBank, EngineEffect, EngineSound};

use crate::disc::key;
use crate::effects::{self, Loops};
use crate::engine::{CENTER_PAN, ENGINE_MIX, EXHAUST_MIX};
use crate::own::{self, Crash, Own};
use crate::tires::{self, Skid, Tires};

/// The rate a recording's pitch 4096 plays at.
pub const PITCH_RATE: u32 = 44_100;

/// One recording, decoded.
#[derive(Clone, Debug)]
pub struct Recording {
    pub ref_rpm: u16,
    pub lo_rpm: i16,
    pub hi_rpm: i16,
    /// Level, Q14.
    pub volume: i16,
    /// Pitch at `ref_rpm` (4096 = [`PITCH_RATE`]).
    pub pitch: u32,
    /// The samples from the first frame to the loop end.
    pub samples: Arc<[i16]>,
    /// Where the loop starts in `samples`.
    pub loop_start: usize,
}

/// One bank (a layer of the car's sound), its recordings sorted by rpm.
#[derive(Clone, Debug, Default)]
pub struct Bank {
    pub recordings: Vec<Recording>,
}

/// A one-shot effect, decoded.
#[derive(Clone, Debug)]
pub struct Effect {
    /// Level, Q14.
    pub volume: i16,
    /// Pitch (4096 = [`PITCH_RATE`]).
    pub pitch: u32,
    pub samples: Arc<[i16]>,
    /// Where its loop starts (None: it plays once).
    pub loop_start: Option<usize>,
}

/// A car's two banks: the engine (GT2's layer A) and the exhaust for its variant (layer B). Either can be missing
/// (a title with no bank there).
#[derive(Clone, Debug, Default)]
pub struct CarBanks {
    /// The `EngineSound` record's ID.
    pub id: String,
    pub engine: Option<Bank>,
    pub exhaust: Option<Bank>,
    /// What the exhaust bank is (the role its variant asked for, or Normal0 when the title has none for it).
    pub exhaust_role: Option<BankRole>,
    /// The blow-off (None: the title or the record has none).
    pub blow_off: Option<Effect>,
    /// The tarmac squeal loop (None: none).
    pub squeal: Option<Effect>,
    /// How its pitch follows the slide.
    pub skid: Skid,
    /// The turbo whine (None for every car), the kerb and the dirt loop (None: the title has none, and no GT2 is installed).
    pub loops: Option<Loops>,
    /// The title's own race effects (GT3's and GT4's cars).
    pub own: Option<Arc<Own>>,
    /// The crash (None: no GT2 installed for a title with none).
    pub crash: Option<Arc<Crash>>,
    /// Why they did not read, when they should have.
    pub loops_error: Option<String>,
    /// How much louder than in its own game the engine plays, dB ([`boost_db`]).
    pub boost_db: f32,
}

/// Car `car_id`'s banks from the install at `root`, the exhaust for GT2's `variant` (the muffler stage, + 4 with a
/// turbo kit). Ok(None): the car names no engine sound (an older install, or a title with none for it).
pub fn load(root: &Path, car_id: &str, variant: u8) -> Result<Option<CarBanks>, String> {
    Shelf::default().load(root, car_id, variant)
}

/// The banks of a race's cars, so two cars of one set share its samples. Its clones are the same shelf.
#[derive(Clone, Debug, Default)]
pub struct Shelf {
    kept: Arc<Mutex<Kept>>,
    /// The installs: the first GT2 among them has the tires of a title with none of its own.
    roots: Arc<[PathBuf]>,
}

#[derive(Debug, Default)]
struct Kept {
    sets: BTreeMap<SetKey, CarBanks>,
    /// By install: the loops its cars share.
    loops: BTreeMap<PathBuf, Option<Loops>>,
    /// By install: the tires of a title whose `EngineSound` records name none.
    tires: BTreeMap<PathBuf, Tires>,
    /// By install: the crash its cars share.
    crash: BTreeMap<PathBuf, Option<Arc<Crash>>>,
}

impl Kept {
    fn loops(&mut self, root: &Path, o: &Ovol) -> Result<Option<Loops>, String> {
        if let Some(l) = self.loops.get(root) {
            return Ok(l.clone());
        }
        let l = effects::loops(o)?;
        self.loops.insert(root.to_path_buf(), l.clone());
        Ok(l)
    }

    fn crash(&mut self, root: &Path, o: &Ovol, roots: &[PathBuf]) -> Result<Option<Arc<Crash>>, String> {
        if let Some(c) = self.crash.get(root) {
            return Ok(c.clone());
        }
        let c = own::crash(o, roots)?.map(Arc::new);
        self.crash.insert(root.to_path_buf(), c.clone());
        Ok(c)
    }

    fn tires(&mut self, root: &Path, o: &Ovol, roots: &[PathBuf]) -> Result<Tires, String> {
        if let Some(t) = self.tires.get(root) {
            return Ok(t.clone());
        }
        let t = tires::load(o, roots)?;
        self.tires.insert(root.to_path_buf(), t.clone());
        Ok(t)
    }
}

/// The install, the set and the exhaust bank.
type SetKey = (PathBuf, String, Option<BankRole>);

impl Shelf {
    /// An empty shelf for the installs at `roots`.
    pub fn new(roots: &[PathBuf]) -> Shelf {
        Shelf { roots: roots.into(), ..Shelf::default() }
    }

    /// Nothing kept, for the same installs.
    pub fn emptied(&self) -> Shelf {
        Shelf { roots: self.roots.clone(), ..Shelf::default() }
    }

    /// The tires of the install at `root` ([`crate::tires`]).
    pub fn tires(&self, root: &Path) -> Result<Tires, String> {
        let o = Ovol::shared(root).map_err(|e| format!("{}: {e}", root.display()))?;
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).tires(root, &o, &self.roots)
    }

    /// The crash of the install at `root`.
    pub fn crash(&self, root: &Path) -> Result<Option<Arc<Crash>>, String> {
        let o = Ovol::shared(root).map_err(|e| format!("{}: {e}", root.display()))?;
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).crash(root, &o, &self.roots)
    }

    /// [`load`], from the shelf when a car of the same set was loaded before.
    pub fn load(&self, root: &Path, car_id: &str, variant: u8) -> Result<Option<CarBanks>, String> {
        let o = Ovol::shared(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let car = o
            .read_record::<Car>(&key(car_id, Kind::Car, 0))
            .ok_or_else(|| format!("{car_id}: no car record"))?
            .map_err(|e| format!("{car_id}: {e}"))?;
        let Some(r) = car.engine_sound else { return Ok(None) };
        let Some(es) = o.read_record::<EngineSound>(&key(&r.part, Kind::EngineSound, r.file)) else {
            return Ok(None);
        };
        let es = es.map_err(|e| format!("{}: {e}", r.part))?;
        let want = BankRole::exhaust(variant);
        let exhaust = es.bank(want).or_else(|| es.bank(BankRole::Normal0));
        let at = (root.to_path_buf(), es.id.clone(), exhaust.map(|b| b.role));
        // (held while a set is read, so another thread waits for it instead of reading it again)
        let mut shelf = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(b) = shelf.sets.get(&at) {
            return Ok(Some(b.clone()));
        }
        // (a car keeps its engine without them)
        let (loops, loops_error) = shelf.loops(root, &o).map_or_else(|e| (None, Some(e)), |l| (l, None));
        let mut b = CarBanks { loops, loops_error, ..read(&o, &es, exhaust)? };
        if b.squeal.is_none() && b.loops.is_none() {
            match shelf.tires(root, &o, &self.roots) {
                Ok(t) => t.onto(&mut b),
                Err(e) => b.loops_error = Some(e),
            }
        }
        match shelf.crash(root, &o, &self.roots) {
            Ok(c) => b.crash = c,
            Err(e) => b.loops_error = b.loops_error.or(Some(e)),
        }
        shelf.sets.insert(at, b.clone());
        Ok(Some(b))
    }

    /// The sets on the shelf and their samples' bytes.
    pub fn size(&self) -> (usize, usize) {
        let shelf = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let loops = shelf.loops.values().flatten().flat_map(|l| l.iter().flatten());
        let loops: usize = loops.map(|l| l.effect.samples.len() * size_of::<i16>()).sum();
        (shelf.sets.len(), loops + shelf.sets.values().map(CarBanks::bytes).sum::<usize>())
    }

    /// The loops of the install at `root` (Ok(None): its title has none).
    pub fn loops(&self, root: &Path) -> Result<Option<Loops>, String> {
        let o = Ovol::shared(root).map_err(|e| format!("{}: {e}", root.display()))?;
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).loops(root, &o)
    }
}

impl CarBanks {
    /// The samples' bytes (the loops are the install's, not the car's).
    pub fn bytes(&self) -> usize {
        let recordings = [&self.engine, &self.exhaust].into_iter().flatten().flat_map(|b| &b.recordings);
        let effects = [&self.blow_off, &self.squeal].into_iter().flatten();
        let n: usize = recordings.map(|r| r.samples.len()).chain(effects.map(|e| e.samples.len())).sum();
        n * size_of::<i16>()
    }
}

/// What the middle car's engine gains, dB, and that car's level at full throttle (of 383 GT4, 301 GT2, 116 GT3 and 53
/// GT1 sets).
const BOOST_DB: f32 = 6.0;
const MIDDLE_DB: f32 = -15.0;
/// The share of a car's distance to the middle that its boost takes away: a quiet car gains more, a loud one less, and
/// the loud one stays the louder.
const EVEN_OUT: f32 = 0.5;
/// The least and the most an engine gains, dB.
const BOOST_RANGE_DB: (f32, f32) = (3.0, 12.0);

/// A layer's level at full throttle: the mean power of its recordings' loops, each at its own level, for the speeds from
/// 40 % of the highest one's.
fn power(b: &Bank, top: u16) -> f32 {
    let (mut sum, mut n) = (0.0, 0.0);
    for r in b.recordings.iter().filter(|r| f32::from(r.ref_rpm) >= 0.4 * f32::from(top)) {
        let loop_ = r.samples.get(r.loop_start..).filter(|l| !l.is_empty()).unwrap_or(&r.samples);
        if loop_.is_empty() {
            continue;
        }
        let mean = loop_.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / loop_.len() as f64;
        sum += mean as f32 * (f32::from(r.volume.max(0)) / 16384.0 / 32768.0).powi(2);
        n += 1.0;
    }
    if n > 0.0 { sum / n } else { 0.0 }
}

/// How much louder than in its own game a car's engine plays, dB ("regular engine sound being too
/// low"), by how loud its recordings are from behind at full throttle. Silent recordings: 0.
pub fn boost_db(engine: Option<&Bank>, exhaust: Option<&Bank>) -> f32 {
    let top = [engine, exhaust].into_iter().flatten().flat_map(|b| &b.recordings).map(|r| r.ref_rpm).max().unwrap_or(0);
    let of = |b: Option<&Bank>, mix: f32| b.map_or(0.0, |b| power(b, top)) * (mix * CENTER_PAN).powi(2);
    let p = of(engine, ENGINE_MIX) + of(exhaust, EXHAUST_MIX);
    if p <= 0.0 {
        return 0.0;
    }
    let level = 10.0 * p.log10();
    (BOOST_DB + EVEN_OUT * (MIDDLE_DB - level)).clamp(BOOST_RANGE_DB.0, BOOST_RANGE_DB.1)
}

/// Set `es`'s banks with the exhaust bank `ex`.
fn read(o: &Ovol, es: &EngineSound, ex: Option<&EngineBank>) -> Result<CarBanks, String> {
    let engine = es.bank(BankRole::Engine).map(|b| decode(o, b)).transpose()?;
    let exhaust = ex.map(|b| decode(o, b)).transpose()?;
    let blow_off = es.effect(EffectRole::BlowOff).map(|e| effect(o, e)).transpose()?;
    let squeal = es.effect(EffectRole::Squeal).map(|e| effect(o, e)).transpose()?;
    Ok(CarBanks {
        id: es.id.clone(),
        boost_db: boost_db(engine.as_ref(), exhaust.as_ref()),
        engine,
        exhaust,
        exhaust_role: ex.map(|b| b.role),
        blow_off,
        squeal,
        skid: Skid::Still,
        loops: None,
        own: None,
        crash: None,
        loops_error: None,
    })
}

/// The PS ADPCM frames at `start..start + frames x 16` of a source entry.
fn frames(o: &Ovol, part: &str, file: u32, start: usize, frames: u32) -> Result<Vec<u8>, String> {
    let k = key(part, Kind::Source, file);
    let (_, vol) = o
        .which(&k)
        .ok_or_else(|| format!("{part} source {file}: not installed"))?;
    let len = frames as usize * adpcm::FRAME_BYTES;
    let bytes = vol
        .unpacked_range(&k, start..start + len)
        .ok_or_else(|| format!("{part} source {file}: gone"))?
        .map_err(|e| format!("{part} source {file}: {e}"))?;
    if bytes.len() != len {
        return Err(format!(
            "{part} source {file}: {} of {len} bytes at {start}",
            bytes.len()
        ));
    }
    Ok(bytes)
}

/// An effect's sample, read and decoded.
pub fn effect(o: &Ovol, e: &EngineEffect) -> Result<Effect, String> {
    let s = &e.source;
    let start = s.offset as usize + s.data as usize + e.offset as usize;
    let bytes = frames(o, &s.part, s.file, start, e.frames)?;
    Ok(Effect {
        volume: e.volume,
        pitch: e.pitch,
        samples: adpcm::decode(&bytes).into(),
        loop_start: e.loop_start.map(|l| l as usize * adpcm::SAMPLES_PER_FRAME),
    })
}

/// A bank's recordings, read and decoded.
pub fn decode(o: &Ovol, b: &EngineBank) -> Result<Bank, String> {
    let mut recordings = Vec::with_capacity(b.layers.len());
    for l in &b.layers {
        let start = b.source.offset as usize + b.source.data as usize + l.offset as usize;
        let bytes = frames(o, &b.source.part, b.source.file, start, l.frames)?;
        recordings.push(Recording {
            ref_rpm: l.ref_rpm,
            lo_rpm: l.lo_rpm,
            hi_rpm: l.hi_rpm,
            volume: l.volume,
            pitch: l.pitch,
            samples: adpcm::decode(&bytes).into(),
            loop_start: l.loop_start as usize * adpcm::SAMPLES_PER_FRAME,
        });
    }
    Ok(Bank { recordings })
}

#[cfg(test)]
mod tests;
