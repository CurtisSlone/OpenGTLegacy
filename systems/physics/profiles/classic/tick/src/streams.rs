//! The input streams:
//! GT2's replay / ghost stream objects, the input record builder `8003C1FC` that records or plays them,
//! and the time trial's lap ring (the ghost of the best lap, `8001286C` / `8003FB1C` / `8003F6D0`).
//!
//! * [`InputStream`]: one stream object (a 25-byte head and the run-length coded entries): recorded by `80016658`
//!   (`80016524` writes an entry, `8001675C` closes the stream), played by `800163B4`, reset by `80016344`.
//! * [`input_record`]: `8003C1FC` for one car: player 1 (`80013EF0`), player 2 (`80014030`), the ghost
//!   (`80014074` under the play state), the AI (an empty record); `80013C90` records the pad's command or plays the
//!   stream's.
//! * [`InputStreams`]: the race's stream state the tick reads and writes (the pads' commands of the frame, the
//!   stream objects by place, each car's stream, the time trial's lap ring and its two books `800A8A68` /
//!   `800A8DAA`, the restart flag `8002F464`, the new-best flag `8002F45C`).
//!
//! Places, not addresses: a stream lives in a car slot's replay block (the race stream after the lap table, or
//! one of the time trial's four lap entries); the bridge maps the places to RAM.

use crate::input::{InputRecord, PadCommand};

/// A stream object's head (bytes before the entries).
pub const HEAD_BYTES: u16 = 25;
/// The time trial's lap ring holds four laps per car slot (`80012570`).
pub const RING_LAPS: i16 = 4;
/// A ring entry's stream capacity (`80016344(stream, _, 4096)`).
pub const RING_CAPACITY: i16 = 4096;
/// The car motion image the lap ring keeps (GT2 copies car+0x488 .. +0x7C4: the car index, the control type, the
/// ghost flag and the motion state; `8003FB1C`, `8003F6D0`). Opaque here: the bridge reads and restores it.
pub const MOTION_IMAGE_BYTES: usize = 828;
/// A lap record's start state (`800350A8`: the 104-byte block from car+0x62C, then four 28-byte wheel blocks).
pub const LAP_START_BYTES: usize = 216;

/// A window of a stream's entries: byte `k` of the data is `bytes[k - at]`. The bridge hands in the bytes the tick
/// can touch (the next entry, or the whole stream in a time trial); a byte outside the window panics (the bridge's
/// tick then falls back).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamData {
    pub at: u16,
    pub bytes: Vec<u8>,
}

impl StreamData {
    fn index(&self, k: u16) -> usize {
        match k.checked_sub(self.at) {
            Some(i) if (i as usize) < self.bytes.len() => i as usize,
            _ => panic!(
                "stream byte {k} outside the window {}..{}",
                self.at,
                self.at as usize + self.bytes.len()
            ),
        }
    }
    pub fn get(&self, k: u16) -> u8 {
        self.bytes[self.index(k)]
    }
    pub fn set(&mut self, k: u16, v: u8) {
        let i = self.index(k);
        self.bytes[i] = v;
    }
}

/// One stream object (GT2: +0 ticks recorded, +4 ticks left to play, +8 the current entry's run (-1 before the
/// first), +0xC ended, +0xE the read / write position, +0x10 the length written, +0x12 the capacity, +0x14 the
/// current entry's flag byte, +0x15..+0x18 the current values; the entries from +0x19).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputStream {
    pub recorded: i32,
    pub left: i32,
    pub run: i32,
    pub ended: u16,
    pub pos: u16,
    pub len: u16,
    pub capacity: i16,
    pub entry: u8,
    /// flags, buttons, steering byte, the pedal steps (throttle | brake << 4).
    pub values: [u8; 4],
    pub data: StreamData,
}

/// The 5-byte command as the stream code passes it (`80013C90`'s buffer: flags, buttons, steer, throttle step,
/// brake step).
fn packet(c: &PadCommand) -> [u8; 5] {
    [c.flags, c.buttons, c.steer, c.throttle_step, c.brake_step]
}

impl InputStream {
    /// `80016344(stream, keep, capacity)`: `keep` 0 clears the head (28 bytes from +0: the first three data bytes
    /// too); otherwise the values, the ended flag and the position are cleared and the play count is the recorded
    /// count again (rewind). Both set the capacity and the run to -1.
    pub fn reset(&mut self, keep: bool, capacity: i16) {
        if !keep {
            self.recorded = 0;
            self.left = 0;
            self.ended = 0;
            self.pos = 0;
            self.len = 0;
            self.entry = 0;
            self.values = [0; 4];
            for k in 0..3 {
                self.data.set(k, 0);
            }
        } else {
            self.entry = 0;
            self.values = [0; 4];
            self.ended = 0;
            self.pos = 0;
            self.left = self.recorded;
        }
        self.capacity = capacity;
        self.run = -1;
    }

    /// `80016524`: the current entry written at the position: the flag byte (the values that changed, bits 3..6;
    /// the run's low three bits; bit 7 when the run is 8 or more), the changed values, the run's high bits as a
    /// big-endian varint (1 to 4 bytes). The stream ends when the position comes within 17 bytes of the capacity.
    pub fn flush(&mut self) {
        let run = self.run;
        let mut k = self.pos;
        let mut f = (self.entry & 0xF8) | (run & 7) as u8;
        if run >= 8 {
            f |= 0x80;
        }
        let mut put = |s: &mut Self, v: u8| {
            s.data.set(k, v);
            k += 1;
        };
        put(self, f);
        for (j, bit) in [8u8, 16, 32, 64].into_iter().enumerate() {
            if f & bit != 0 {
                let v = self.values[j];
                put(self, v);
            }
        }
        if f & 0x80 != 0 {
            let n = run >> 3;
            if n > 0x1F_FFFF {
                put(self, ((n >> 24) | 0xE0) as u8);
                put(self, (n >> 16) as u8);
                put(self, (n >> 8) as u8);
            } else if n >= 16384 {
                put(self, ((n >> 16) | 0xC0) as u8);
                put(self, (n >> 8) as u8);
            } else if n >= 128 {
                put(self, ((n >> 8) | 0x80) as u8);
            }
            put(self, n as u8);
        }
        self.pos = k;
        self.len = k;
        if (k as i32) >= self.capacity as u16 as i32 - 17 {
            self.ended = 1;
        }
    }

    /// `80016658`: one tick's command recorded (nothing once the stream has ended): the first command opens an
    /// entry with all four values; a command equal to the entry's values lengthens its run; a changed one writes the
    /// entry ([`Self::flush`]) and opens the next with the values that changed.
    pub fn record(&mut self, c: &PadCommand) {
        if self.ended != 0 {
            return;
        }
        self.recorded = self.recorded.wrapping_add(1);
        let p = packet(c);
        let v = [p[0], p[1], p[2], p[3] | (p[4] << 4)];
        let f = if self.run < 0 {
            120
        } else {
            let mut f = 0u8;
            for (j, bit) in [8u8, 16, 32, 64].into_iter().enumerate() {
                if v[j] != self.values[j] {
                    f |= bit;
                }
            }
            if f == 0 {
                self.run += 1;
                return;
            }
            self.flush();
            f
        };
        self.entry = f;
        self.values = v;
        self.run = 0;
    }

    /// `8001675C(stream, keep)`: the stream ended; with `keep` 0 an open entry is written first.
    pub fn finish(&mut self, keep: bool) {
        let open = self.ended == 0;
        self.ended = 1;
        if open && !keep && self.run >= 0 {
            self.flush();
        }
    }

    /// `800163B4`: the next tick's command, or `None` when the stream has ended (and the tick that uses up the last
    /// count ends it: the stream's last tick is never played).
    pub fn play(&mut self) -> Option<PadCommand> {
        if self.ended != 0 {
            return None;
        }
        self.left = self.left.wrapping_sub(1);
        if self.left == 0 {
            self.ended = 1;
            self.run = 0;
            return None;
        }
        if self.run > 0 {
            self.run -= 1;
        } else {
            let mut k = self.pos;
            let mut next = |s: &Self| {
                let v = s.data.get(k);
                k += 1;
                v
            };
            let f = next(self);
            self.entry = f;
            for (j, bit) in [8u8, 16, 32, 64].into_iter().enumerate() {
                if f & bit != 0 {
                    self.values[j] = next(self);
                }
            }
            let mut n: i32 = 0;
            if f & 0x80 != 0 {
                n = next(self) as i32;
                if n & 0x80 != 0 {
                    n = ((n & 0x7F) << 8) | next(self) as i32;
                    if n & 0x4000 != 0 {
                        n = ((n & 0x3FFF) << 8) | next(self) as i32;
                        if n & 0x20_0000 != 0 {
                            n = ((n & 0x1F_FFFF) << 8) | next(self) as i32;
                        }
                    }
                }
                n <<= 3;
            }
            self.run = n | (f & 7) as i32;
            self.pos = k;
        }
        let v = self.values;
        Some(PadCommand {
            flags: v[0],
            buttons: v[1],
            steer: v[2],
            throttle_step: v[3] & 15,
            brake_step: v[3] >> 4,
        })
    }
}

/// A race stream's capacity (`80016344`'s third argument for a race: 0x4400 bytes; the recorder stops 17 bytes short).
pub const RACE_CAPACITY: i16 = 0x4400;

/// A whole recording as GT2 makes it: `commands` recorded one per tick (`80016658`) into a fresh race stream
/// (`80016344(stream, 0, 0x4400)`), then an idle tick (the tick playback never plays) and the finish (`8001675C`,
/// the open entry written). Returns the recorded tick count (commands + 1) and the entries; `None` when they do not
/// fit the race stream (the recorder would have stopped).
pub fn record_all(commands: &[PadCommand]) -> Option<(i32, Vec<u8>)> {
    let mut s = InputStream {
        data: StreamData {
            at: 0,
            bytes: vec![0; RACE_CAPACITY as usize],
        },
        ..Default::default()
    };
    s.reset(false, RACE_CAPACITY);
    for c in commands.iter().chain(std::iter::once(&PadCommand::default())) {
        if s.ended != 0 {
            return None;
        }
        s.record(c);
    }
    if s.ended != 0 {
        return None;
    }
    s.finish(false);
    let n = s.len as usize;
    Some((s.recorded, s.data.bytes[..n].to_vec()))
}

/// Where a stream object lives: car slot `slot`'s replay block, the race stream after its lap table (`entry`
/// `None`) or the time trial's lap entry `k` (`Some(k)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamPlace {
    pub slot: u8,
    pub entry: Option<u8>,
}

/// One of the time trial's two books (`800A8A68`: the lap being recorded; `800A8DAA`: the ghost being played):
/// two state bytes, the count of commands since the lap line, a halfword GT2 copies along, the car's motion image.
/// The play book's state byte 1 is the ghost's hold (`8003FA98`: 0 not loaded, 3 / 0x203 waiting).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamBook {
    pub state: u8,
    pub state2: u8,
    pub count: u16,
    pub word: u16,
}

/// A lap record of the time trial (`800122D0`: the ring entry's, `80012304`: the ghost's): the lap's start
/// fraction of the line (s16 +0), the tick's clock remainder (u8 +2), the clock offset (s8 +3), the lap time (+4)
/// and the car's start state (+8, [`LAP_START_BYTES`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RingLap {
    pub fraction: i16,
    pub remainder: u8,
    pub offset: i8,
    pub lap_time: i32,
    pub start: Vec<u8>,
}

/// The race's input stream state (the tick's part of the replay / ghost system).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputStreams {
    /// The pads' commands this frame (`80013C90` live from the pad objects; player 1, player 2).
    pub pads: [PadCommand; 2],
    /// The stream objects the tick may touch, by place.
    pub streams: Vec<(StreamPlace, InputStream)>,
    /// Each car's stream (GT2 car+0x1C; `None`: no stream).
    pub car_stream: Vec<Option<StreamPlace>>,
    /// Each car's car slot for its replay block (car+0xC).
    pub car_slot: Vec<i16>,
    /// The time trial's replay: each car's lap entry shown (car+0x20) and the viewer's step this frame (car+0x21).
    pub lap_entry: Vec<i8>,
    pub lap_step: Vec<i8>,
    /// `8002F464` (set to 1: the race frame restarts the ghost, `8003F93C`), `8002F45C` (set to 1: a new best
    /// lap).
    pub restart: i32,
    pub new_best: u8,
    /// The two books (time trial).
    pub record_book: StreamBook,
    pub play_book: StreamBook,
    /// The time trial's lap ring per car slot (block +252: laps filled, +254: the entry being recorded; `None`
    /// outside a time trial, where those bytes are the race stream's).
    pub rings: Vec<Option<(i16, i16)>>,
    /// The time trial's lap records by (slot, entry) (the ring entries' and the ghost's).
    pub lap_records: Vec<((u8, u8), RingLap)>,
    /// The replay flag ctx+0x1C as it is (set in a replay and in the demo's playback).
    pub replay_flag: bool,
    /// The ghost display's deferred restart (`800A90F0` +186 countdown, +188 the lap).
    pub restart_countdown: i16,
    pub restart_lap: i16,
    /// Set when `8003F6D0` restarted the ghost this tick (the bridge writes the display's snapshot 0 from car 1).
    pub display_reset: bool,
}

impl InputStreams {
    pub fn stream_mut(&mut self, p: StreamPlace) -> Option<&mut InputStream> {
        self.streams.iter_mut().find(|(q, _)| *q == p).map(|(_, s)| s)
    }
    pub fn stream(&self, p: StreamPlace) -> Option<&InputStream> {
        self.streams.iter().find(|(q, _)| *q == p).map(|(_, s)| s)
    }
    fn car_stream_mut(&mut self, i: usize) -> Option<&mut InputStream> {
        let p = self.car_stream.get(i).copied().flatten()?;
        Some(
            self.stream_mut(p)
                .unwrap_or_else(|| panic!("car {i}'s stream {p:?} not read")),
        )
    }
    fn ring(&self, slot: i16) -> (i16, i16) {
        self.rings
            .get(slot as usize)
            .copied()
            .flatten()
            .unwrap_or_else(|| panic!("the lap ring of slot {slot} not read"))
    }
}

/// What [`input_record`] reads besides the stream state.
#[derive(Clone, Copy, Debug)]
pub struct InputContext<'a> {
    /// GT2's driver kind car+0x18 (0 AI, 1 ghost, 2 player 1, 3 player 2).
    pub driver_kind: i16,
    /// The replay flag ctx+0x1C (a replay plays the players' streams).
    pub replay: bool,
    /// Race kind 3 (license: recording stops 60 fields after the jingle, else 300) and 6 (time trial).
    pub licence: bool,
    pub time_trial: bool,
    /// The jingle timer ctx+0x22 (recording stops at the limit).
    pub jingle: u16,
    pub pedal_steps: &'a [i16; 16],
}

/// `80013C90`: the car's command, recorded into its stream (live: the pad's command; past the jingle limit the
/// stream is closed instead) or played from it; the 12-byte record from the command, and whether the stream has
/// ended (playback only: no stream counts as ended).
fn stream_command(
    s: &mut InputStreams,
    i: usize,
    pad: PadCommand,
    playback: bool,
    cx: &InputContext,
) -> (InputRecord, bool) {
    if !playback {
        let limit = if cx.licence { 60 } else { 300 };
        if let Some(st) = s.car_stream_mut(i) {
            if cx.jingle >= limit {
                st.finish(false);
            } else {
                st.record(&pad);
            }
        }
        (pad.record(cx.pedal_steps), false)
    } else {
        let (cmd, ended) = match s.car_stream_mut(i) {
            Some(st) => {
                let c = st.play().unwrap_or_default();
                (c, st.ended != 0)
            }
            None => (PadCommand::default(), true),
        };
        (cmd.record(cx.pedal_steps), ended)
    }
}

/// `800132D0`: the time trial replay's lap entry `k` of the car's slot as its stream (rewound), or `true` when the
/// ring holds no such lap.
fn select_lap(s: &mut InputStreams, i: usize, k: i32) -> bool {
    let slot = s.car_slot[i];
    let (filled, _) = s.ring(slot);
    if k >= filled as i32 {
        return true;
    }
    s.lap_entry[i] = k as i8;
    let p = StreamPlace {
        slot: slot as u8,
        entry: Some(k as u8),
    };
    s.car_stream[i] = Some(p);
    s.stream_mut(p)
        .unwrap_or_else(|| panic!("lap stream {p:?} not read"))
        .reset(true, RING_CAPACITY);
    false
}

/// What [`input_record`] did besides the record: the replay's end (GT2's exit code 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputOutcome {
    pub replay_over: bool,
}

/// `8003C1FC`: car `i`'s 12-byte input record of this tick.
pub fn input_record(s: &mut InputStreams, i: usize, cx: &InputContext) -> (InputRecord, InputOutcome) {
    let mut out = InputOutcome::default();
    let rec = match cx.driver_kind {
        2 => {
            // 80013EF0: player 1 (the time trial replay steps through its laps)
            let step = std::mem::replace(&mut s.lap_step[i], 0) as i32;
            let mut k = s.lap_entry[i] as i32;
            let mut rec = InputRecord::default();
            let mut select = None;
            if cx.replay && cx.time_trial {
                let (filled, _) = s.ring(s.car_slot[i]);
                let y = (k + step).max(0);
                let y = if y < filled as i32 { y } else { filled as i32 - 1 };
                if k != y {
                    k = y;
                    select = Some(k);
                }
            }
            let mut over = false;
            match select {
                Some(k) => {
                    s.restart = 1;
                    over = select_lap(s, i, k);
                }
                None => {
                    let (r, ended) = stream_command(s, i, s.pads[0], cx.replay, cx);
                    rec = r;
                    if ended {
                        if cx.time_trial {
                            s.restart = 1;
                            over = select_lap(s, i, k + 1);
                        } else {
                            over = true;
                        }
                    }
                }
            }
            out.replay_over = over;
            s.record_book.count = s.record_book.count.wrapping_add(1);
            rec
        }
        3 => {
            // 80014030: player 2 (the second pad object; its replay plays the car's stream)
            let (r, ended) = stream_command(s, i, s.pads[1], cx.replay, cx);
            out.replay_over = ended;
            r
        }
        1 => {
            // the ghost: played while the play book allows (8001252C: a replay, or car 1's stream present and not ended)
            let play = &s.play_book;
            let go = play.state2 == 1
                || (play.state != 3
                    && (cx.replay
                        || match s.car_stream.get(1).copied().flatten() {
                            None => false,
                            Some(p) => {
                                s.stream(p)
                                    .unwrap_or_else(|| panic!("the ghost stream {p:?} not read"))
                                    .ended
                                    == 0
                            }
                        }));
            if go {
                s.play_book.count = s.play_book.count.wrapping_add(1);
                stream_command(s, i, PadCommand::default(), true, cx).0
            } else {
                InputRecord::default()
            }
        }
        _ => InputRecord::default(),
    };
    (rec, out)
}

// The time trial's lap ring (race kind 6) is not taken over at G2: GT2 copies raw car-record bytes (the motion
// image) there; it waits for a typed motion state (question 10).

#[cfg(test)]
mod tests;
