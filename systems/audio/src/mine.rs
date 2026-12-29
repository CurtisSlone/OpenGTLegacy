//! My Music: the player's own songs, the files in the folder `music` beside the game. MP3, OGG Vorbis, FLAC
//! and WAV, in subfolders too, read with symphonia.
//!
//! * [`list`] walks the folder and reads every file's tags, on a worker of the caller's.
//! * [`FileReader`] decodes one a piece at a time, for the song's own thread.
//! * [`level`] makes a song about as loud as the games' race songs: from its ReplayGain tag, else measured over a few seconds
//!   of it just before it plays.
//!
//! A file that cannot be read is an error with its name. The decoder is kept in a net for panics as well: these files are
//! whatever the player has.

use std::ffi::OsStr;
use std::fs::File;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::common::Limit;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTag, Tag};
use symphonia::core::units::Time;

use crate::songs::{Song, Sound, Use};

/// The files taken, by the end of their names.
const ENDS: [&str; 4] = ["mp3", "ogg", "flac", "wav"];
/// Folders in folders, and files: more than anyone has, and an end to a folder that has none.
const DEEPEST: usize = 12;
pub const MOST: usize = 50_000;
/// The longest name or artist kept, characters.
const LONGEST: usize = 120;
/// A song shorter than this is none, seconds.
const SHORTEST_S: f32 = 1.0;

/// The songs of `folder` in the order of their paths, and what to write to the log. A folder that is not there has none.
pub fn list(folder: &Path) -> (Vec<Song>, Vec<String>) {
    let began = Instant::now();
    let (mut files, mut said) = (Vec::new(), Vec::new());
    walk(folder, 0, &mut files, &mut said);
    files.sort_by_cached_key(|p| (p.to_string_lossy().to_lowercase(), p.clone()));
    files.truncate(MOST);
    let found = files.len();
    let mut songs = Vec::new();
    for path in files {
        match netted(|| song(&path)) {
            Ok(s) => songs.push(s),
            Err(e) => said.push(format!("music: My Music: {} left out: {e}", path.display())),
        }
    }
    if found > 0 {
        said.push(format!("music: My Music: {} songs ({:.1} s)", songs.len(), began.elapsed().as_secs_f32()));
    }
    (songs, said)
}

fn walk(folder: &Path, deep: usize, files: &mut Vec<PathBuf>, said: &mut Vec<String>) {
    let entries = match std::fs::read_dir(folder) {
        Ok(e) => e,
        Err(e) if deep == 0 && e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => return said.push(format!("music: My Music: {}: {e}", folder.display())),
    };
    for e in entries.flatten() {
        let path = e.path();
        let hidden = e.file_name().as_encoded_bytes().starts_with(b".");
        // (a link to a folder is not followed: it may lead back; `is_file` follows one to a file, and no pipe is one)
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if deep < DEEPEST && !hidden && files.len() < MOST {
                walk(&path, deep + 1, files, said);
            }
        } else if !hidden && path.extension().is_some_and(taken) && path.is_file() {
            files.push(path);
        }
    }
}

fn taken(end: &OsStr) -> bool {
    ENDS.iter().any(|e| end.eq_ignore_ascii_case(e))
}

/// `f`, with a panic of the decoder's as an error.
pub(crate) fn netted<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("the decoder failed on it".into()))
}

/// What a file says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
struct Told {
    name: String,
    artist: String,
    /// ReplayGain's for the track, dB.
    gain: Option<f32>,
}

impl Told {
    /// Takes what is not told yet from `tags`.
    fn take(&mut self, tags: &[Tag]) {
        let put = |to: &mut String, t: &str| {
            if to.is_empty() {
                *to = shown(t);
            }
        };
        for t in tags.iter().filter_map(|t| t.std.as_ref()) {
            match t {
                StandardTag::TrackTitle(t) => put(&mut self.name, t),
                StandardTag::Artist(t) => put(&mut self.artist, t),
                StandardTag::ReplayGainTrackGain(t) => self.gain = self.gain.or_else(|| replay_gain(t)),
                _ => {}
            }
        }
    }
}

/// A tag's text for a line on the screen.
fn shown(t: &str) -> String {
    // (several values are kept apart with a NUL)
    let first = t.split('\0').map(str::trim).find(|t| !t.is_empty()).unwrap_or("");
    // (the menus' letters have no typographic marks)
    let plain = |c: char| match c {
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{2033}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        c if c.is_control() || c.is_whitespace() => ' ',
        c => c,
    };
    let line: String = first.replace('\u{2026}', "...").chars().map(plain).take(LONGEST).collect();
    line.trim().to_string()
}

/// `-7.35 dB`.
fn replay_gain(t: &str) -> Option<f32> {
    let n = t.trim().trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == ' ');
    n.parse::<f32>().ok().filter(|g| g.abs() < 60.0)
}

/// Name and artist from a file's name: `03 - An Artist - A Song`, `An Artist - A Song`, `03. A Song`, `A_Song`.
fn from_name(path: &Path) -> (String, String) {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = if stem.contains(' ') { stem } else { stem.replace('_', " ") };
    let stem = shown(&stem);
    // (a number before it: `99 Songs` is a name, `03 Songs` is not)
    let digits = stem.bytes().take_while(u8::is_ascii_digit).count();
    let after = stem[digits..].trim_start();
    let rest = match after.chars().next() {
        Some('.' | '-' | ')') => after[1..].trim_start(),
        _ if stem.starts_with('0') && after.len() < stem.len() - digits => after,
        _ => &stem[..],
    };
    let name = if (1..=3).contains(&digits) && !rest.is_empty() { rest } else { &stem[..] };
    match name.split_once(" - ").map(|(a, n)| (a.trim(), n.trim())) {
        Some((artist, name)) if !artist.is_empty() && !name.is_empty() => (name.into(), artist.into()),
        _ => (name.to_string(), String::new()),
    }
}

/// The file as the list has it.
fn song(path: &Path) -> Result<Song, String> {
    let mut r = FileReader::open(path)?;
    let seconds = r.seconds();
    if seconds.is_some_and(|s| s < SHORTEST_S) {
        return Err("shorter than a second".into());
    }
    let told = r.told();
    let (name, artist) = from_name(path);
    // (a tagged song without an artist has none: its file's name may say anything)
    let (name, artist) = if told.name.is_empty() {
        (name, if told.artist.is_empty() { artist } else { told.artist })
    } else {
        (told.name, told.artist)
    };
    let sound = Sound::Own(path.to_path_buf());
    Ok(Song { name, artist, seconds: seconds.unwrap_or(0.0), plays: Use::Race, sound })
}

/// About how much sound one [`FileReader::read`] adds, seconds.
const PIECE_S: f32 = 0.25;
/// Packets in a row that may fail before a file is given up.
const BAD_PACKETS: u32 = 400;

/// One of the player's files being read.
pub struct FileReader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    rate: u32,
    path: PathBuf,
    /// Frames decoded.
    frames: usize,
    samples: Vec<f32>,
}

impl FileReader {
    pub fn open(path: &Path) -> Result<FileReader, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut hint = Hint::new();
        if let Some(e) = path.extension().and_then(OsStr::to_str) {
            hint.with_extension(e);
        }
        let source = MediaSourceStream::new(Box::new(file), Default::default());
        // (no pictures)
        let tags = MetadataOptions::default().limit_visual_bytes(Limit::Maximum(0));
        let probe = symphonia::default::get_probe();
        let format = probe.probe(&hint, source, FormatOptions::default(), tags).map_err(|e| e.to_string())?;
        let track = format.default_track(TrackType::Audio).ok_or("no sound in it")?;
        let sound = track.codec_params.as_ref().and_then(|c| c.audio()).ok_or("no sound in it")?;
        let rate = sound.sample_rate.filter(|r| (4_000..=768_000).contains(r)).ok_or("its sample rate is not known")?;
        let id = track.id;
        let made = symphonia::default::get_codecs().make_audio_decoder(sound, &AudioDecoderOptions::default());
        let decoder = made.map_err(|e| e.to_string())?;
        Ok(FileReader { format, decoder, track: id, rate, path: path.to_path_buf(), frames: 0, samples: Vec::new() })
    }

    /// Frames a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Its length, when the file says it.
    fn seconds(&self) -> Option<f32> {
        let t = self.format.tracks().iter().find(|t| t.id == self.track)?;
        Some(t.num_frames? as f32 / self.rate as f32)
    }

    fn told(&mut self) -> Told {
        let mut all = Vec::new();
        let mut log = self.format.metadata();
        while let Some(r) = log.pop() {
            all.push(r);
        }
        all.extend(log.current().cloned());
        // (the short tag at a file's end cuts its names off: last)
        all.sort_by_key(|r| r.info.short_name == "id3v1");
        let mut told = Told::default();
        for r in &all {
            told.take(&r.media.tags);
            r.per_track.iter().for_each(|t| told.take(&t.metadata.tags));
        }
        told
    }

    /// Adds the next frames to `out`; false: these were the last.
    pub fn read(&mut self, out: &mut Vec<[i16; 2]>) -> Result<bool, String> {
        let (from, want) = (out.len(), (self.rate as f32 * PIECE_S) as usize);
        let mut bad = 0;
        while out.len() - from < want {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(Error::ResetRequired) => return self.end(out.len() - from),
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return self.end(out.len() - from);
                }
                // (a file cut off or broken in its middle plays as far as it goes)
                Err(_) if self.frames + out.len() - from > self.rate as usize * 5 => return Ok(false),
                Err(e) => return Err(e.to_string()),
            };
            if packet.track_id != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(b) => {
                    let sides = b.spec().channels().count();
                    if b.spec().rate() != self.rate || sides == 0 {
                        continue;
                    }
                    b.copy_to_vec_interleaved(&mut self.samples);
                    // (one side: on both; more than two: the front ones)
                    let i16s = |v: f32| (v * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
                    out.extend(self.samples.chunks_exact(sides).map(|f| [i16s(f[0]), i16s(f[1.min(sides - 1)])]));
                    bad = 0;
                }
                Err(e) => {
                    bad += 1;
                    if bad > BAD_PACKETS || !matches!(e, Error::DecodeError(_) | Error::IoError(_)) {
                        return Err(e.to_string());
                    }
                }
            }
        }
        self.frames += out.len() - from;
        Ok(true)
    }

    /// The file's end, `n` frames after the last piece.
    fn end(&mut self, n: usize) -> Result<bool, String> {
        self.frames += n;
        if (self.frames as f32) < SHORTEST_S * self.rate as f32 { Err("no sound in it".into()) } else { Ok(false) }
    }

    /// On to `s` seconds.
    fn go(&mut self, s: f32) -> Result<(), String> {
        let time = Time::try_from_secs_f64(f64::from(s)).ok_or("no such time")?;
        let to = SeekTo::Time { time, track_id: Some(self.track) };
        self.format.seek(SeekMode::Coarse, to).map_err(|e| e.to_string())?;
        self.decoder.reset();
        Ok(())
    }

    /// The gain that makes the file about as loud as the games' race songs. Reads it: not for a reader that plays.
    fn measured(&mut self) -> f32 {
        let (mut sum, mut n, mut out) = (0.0f64, 0usize, Vec::new());
        let seconds = self.seconds().unwrap_or(0.0);
        for part in MEASURED_AT {
            // (a file that cannot be sought in is measured from its start on)
            if seconds > 4.0 * MEASURED_S {
                let _ = self.go(seconds * part);
            }
            let mut got = 0;
            while got < (MEASURED_S * self.rate as f32) as usize {
                out.clear();
                let more = self.read(&mut out);
                sum += out.iter().flatten().map(|v| (f64::from(*v) / 32_768.0).powi(2)).sum::<f64>();
                (n, got) = (n + 2 * out.len(), got + out.len());
                if !more.unwrap_or(false) {
                    break;
                }
            }
        }
        let rms = 10.0 * (sum / n.max(1) as f64).log10() as f32;
        // (silence where it was measured says nothing)
        if rms > -60.0 { TARGET_DB - rms } else { 0.0 }
    }
}

/// Where a file is measured, parts of its length, and how much of it there, seconds.
const MEASURED_AT: [f32; 4] = [0.15, 0.38, 0.6, 0.82];
const MEASURED_S: f32 = 4.0;
/// How loud the games' race songs are on average (RMS, dB of full scale).
const TARGET_DB: f32 = -10.7;
/// ReplayGain turns a song to about this, dB: 7.5 under [`TARGET_DB`].
const REPLAY_GAIN_OVER: f32 = 7.5;
/// No song is turned down or up by more, dB: a very quiet one keeps its peaks under full scale in the mix.
const GAINS_DB: (f32, f32) = (-12.0, 6.0);

/// What the song's samples are times as it plays (the games' own: 1).
pub(crate) fn level(song: &Song) -> f32 {
    let Sound::Own(path) = &song.sound else { return 1.0 };
    let db = netted(|| {
        let mut r = FileReader::open(path)?;
        Ok(r.told().gain.map_or_else(|| r.measured(), |g| g + REPLAY_GAIN_OVER))
    });
    10f32.powf(db.unwrap_or(0.0).clamp(GAINS_DB.0, GAINS_DB.1) / 20.0)
}

impl std::fmt::Debug for FileReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FileReader({})", self.path.display())
    }
}

#[cfg(test)]
mod tests;
