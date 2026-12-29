//! The recorded race red05357 (GT Mode, Rome Short Course, six cars) run by
//! the game's classic world from OVol only, with the recording's pad, against the oracle's reference dumps (the
//! kept legacy build `~/.cache/b1201l/psx-host` with `PSX_STATE_DUMP`, the `race` section: legacy's typed world as
//! its tick bridge decodes it, at every recorded hash field). The comparison is by field path: every leaf of the
//! reference's `race` section against the game's own; the fields the reference does not carry (its bridge does not
//! decode them, or legacy dropped them) are listed in [`NOT_DECODED`] and [`OURS_ONLY`].
//!
//! Inputs (copies, never the original files), all under `GTL_G6` (default `~/.cache/gt-legacy/g6`):
//!
//! * `ovol/gt2`: a GT2 install with Gt2Classic version 4 (or `GTL_OVOL_GT2`);
//! * `rec/record-20261030-05357.log` and `.card1.mcd`: the recording's input log and its start card;
//! * `oracle/dump/state-FIELD.txt`: the oracle's dumps (`oracle.sh`), every 60 fields;
//! * `frames.txt`: the oracle's pad command, race clock and pause menu of every frame (`frames.py` over the per-frame
//!   dumps of `oracle2.sh`). The input log has no mark of where in a frame GT2 read the pad, so the race is driven
//!   by the commands GT2 itself recorded; the race buttons (Start, the pause menu) come from the log at the read
//!   shift the clock and pause menu agree with. Without the file, each stretch between two dumps takes the read
//!   shift whose commands end as the reference's record stream does.
//!
//! The field seed is the oracle's (0x75AC, [`ORACLE_SEED`]): the oracle's run drifted from the recording before the
//! event was built. `GTL_G6_SEED=rec` builds the field from the recording's own seed (0x75AA) instead.
//!
//! `cargo test --release -p game --test red05357 -- --ignored --nocapture`. It skips (with a message) when an input
//! is missing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use profile_classic::load::{self, ClassicData, EntryCar, RaceOptions};
use profile_classic::resources::DriverKind;
use profile_classic::session::{FrameRecord, Runner};

/// The event (GT Mode's event index 213 in the reference's set-up).
const EVENT_INDEX: usize = 213;
/// The field seed of the opponent picks (the VBlank total when the event was built;
/// from the recording's RNG log).
const FIELD_SEED: u32 = 0x75AA;
/// The field seed of the oracle's run: its timing drifted from the recording's (its RAM hash differs from field 28,591,
/// before the event was built), so its pre-race page built the field one frame later, two fields on: the only seed
/// near the recording's whose picks are the reference's cars (found by `GTL_G6_FIND`).
const ORACLE_SEED: u32 = 0x75AC;
/// The trackside boards' seed (a time draw of the pre-race page; the reference's set-up holds it).
const BOARD_SEED: u32 = 30515;
/// The first reference dump inside the race, and its hold (fields).
const FIRST_FIELD: u64 = 30720;
const FIRST_HOLD: i32 = 504;

/// Paths of the reference the oracle's bridge leaves at a default (it does not decode them): skipped. A path
/// matches when it starts with the pattern after `*` stands for one path part.
const NOT_DECODED: &[&str] = &[
    "race.setup.entries.*.car",
    "race.setup.entries.*.color",
    "race.setup.entries.*.grid",
    "race.setup.entries.*.tune",
    "race.setup.origin",
    "race.setup.course",
    "cars.entrant.rows.*.car",
    "cars.entrant.rows.*.grid",
    // car+0x783 / +0x784: GT2's turbo bytes and the sound emitter's mix bytes share them (writer
    // conflict 2); the bridge reads them from RAM after the emitter wrote its mix there (`audio_inputs` compares
    // them)
    "cars.powertrain.rows.*.turbo_sound.0",
    "cars.powertrain.rows.*.turbo_sound.1",
    // a unit marker's type path (the crate the unit system lives in), not a value
    "*.*.rows.*._unit",
    // the bridge's own frame count (not a game value)
    "tick",
    // GT2's replay recorder (the record streams, the record book): the game's tick does not record
    "race.streams",
    "race.record_book",
    // the session's HUD toggle (a Select press in an earlier drive of the session)
    "race.pause.hud_hidden",
    // the pad driver's keep-alive: GT2 writes 2 each frame and the resident actuator (`8008362C`) counts it down
    // each VBlank, so a dump between frames reads 1; the typed world holds the value as written
    "race.pad_rumble.*.keep_alive",
    // left at one value over the whole race in every reference dump (the bridge does not decode them): the move
    // vectors, the assists' measures, the tires' slip sign and side, the race phase (`Holding`), the shift hold,
    // the pause flag (`false`; the clock and the menu's blink show the pause) and the event list's tick mark
    "cars.move_vector",
    "cars.assist_measures",
    "cars.tires.rows.*.slip_sign",
    "cars.tires.rows.*.slip_side",
    "race.phase",
    "cars.control.rows.*.shift_hold_ticks",
    "race.pause.paused",
    "events.tick_start",
    // one RAM word each in GT2, three typed fields here: the bridge reads the throttle request, the effective
    // throttle and the powertrain's throttle all from car+0x734, the clutch request from the powertrain's +0x636
    // and the brake request from the wheels' brake demand
    // (`physics_adapter.rs` `effective`); the words themselves are compared as `cars.powertrain` and
    // `cars.effective.rows.*.brake_demand`
    "cars.control.rows.*.engine_throttle_request",
    "cars.control.rows.*.clutch_request",
    "cars.control.rows.*.brake_demand_request",
    "cars.effective.rows.*.engine_throttle",
    // the tick's scratch and set-up copies the bridge leaves empty (`[]`, `None`): the wheel and suspension work,
    // the wheel probes, the damper click table, the last car's step, the prize table
    "race.wheel_work",
    "race.wheel_probes",
    "race.suspension_work",
    "race.damper_clicks",
    "race.last_car_dt",
    "race.rules.prizes",
    // the result's points: the bridge decodes six zeros during the race, the game's own are filled when the race ends
    "race.result.points",
    // legacy's own additions, not in GT_Legacy's classic world: the sound voices (GT_Legacy's sound system keeps
    // them) and the 120 Hz pose replays
    "cars.voices",
    "race.race_poses",
    "race.ghost_poses",
];

/// Paths only the game's world has (not in legacy's decoded world).
// GT_Legacy's wide math switch (BIG-COURSES; off on GT2's own courses)
// and the fitted tires' cold start scale (4096 for every GT2 tire, which leaves GT2's rule as it is)
const OURS_ONLY: &[&str] = &[
    "race.wide_math",
    // what the AI gets on an imported course (None on GT2's own)
    "race.own_ai",
    // the game's own computer driver (none here: GT2's drives)
    "race.drivers",
    // a rolling start of the game's own (none here)
    "race.rolling",
    // a race by the clock of another length (held below: none, GT2's own 2 hours)
    "race.time_limit",
    // split screen's rules (held below: one player, no catch-up)
    "race.split",
    // the lap line rule for cars the game's AI rescue puts back, and where it puts them (held below: off, no car is put
    // back here)
    "race.rescue_keeps_laps",
    "race.rescue_checks_place",
    "race.reversing_ends",
    // the cars that get away slowly (held below: off)
    "race.slow_cars",
    "race.weak_cars",
    "cars.spec.rows.*.tire_wear.cold_start",
    "cars.spec.rows.*.own",
];

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn g6() -> PathBuf {
    std::env::var_os("GTL_G6")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/g6"))
}

/// The input log's held wire word at every field from 0 to `last` (`FIELD WORD` lines, hex).
fn held_by_field(log: &str, last: u64) -> Vec<u16> {
    let mut changes: Vec<(u64, u16)> = Vec::new();
    for l in log.lines() {
        if l.starts_with('#') || l.starts_with('=') || l.starts_with('~') {
            continue;
        }
        let mut w = l.split_whitespace();
        if let (Some(f), Some(v), None) = (w.next(), w.next(), w.next())
            && let (Ok(f), Ok(v)) = (f.parse::<u64>(), u16::from_str_radix(v, 16))
        {
            changes.push((f, v));
        }
    }
    let mut out = vec![0u16; last as usize + 1];
    let mut k = 0;
    let mut cur = 0u16;
    for (f, slot) in out.iter_mut().enumerate() {
        while k < changes.len() && changes[k].0 <= f as u64 {
            cur = changes[k].1;
            k += 1;
        }
        *slot = cur;
    }
    out
}

/// A pretty `Debug` text as leaves: (path, value) in order. Containers name their parts; list items are numbered.
fn leaves(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // stack of (indent, name, next index)
    let mut stack: Vec<(usize, String, usize)> = Vec::new();
    for line in text.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() {
            continue;
        }
        let indent = t.len() - t.trim_start().len();
        let body = t.trim();
        while stack.last().is_some_and(|s| s.0 >= indent) {
            stack.pop();
        }
        if body.starts_with('}') || body.starts_with(']') || body.starts_with(')') {
            continue;
        }
        let (key, rest) = match body.split_once(": ") {
            Some((k, r)) if !k.contains(' ') && !k.contains('(') => (Some(k.to_string()), r),
            _ => (None, body),
        };
        let name = match key {
            Some(k) => k,
            None => match stack.last_mut() {
                Some(p) => {
                    let n = p.2;
                    p.2 += 1;
                    n.to_string()
                }
                None => String::new(),
            },
        };
        let path: Vec<&str> = stack.iter().map(|s| s.1.as_str()).filter(|s| !s.is_empty()).collect();
        let full = if path.is_empty() {
            name.clone()
        } else {
            format!("{}.{name}", path.join("."))
        };
        let opens = rest.ends_with('{') || rest.ends_with('[') || rest.ends_with('(');
        if opens {
            // the container's type name is a leaf of its own (an enum variant such as `Some(` or `Player(`)
            let ty = rest.trim_end_matches(['{', '[', '(']).trim();
            if !ty.is_empty() {
                out.push((format!("{full}#"), ty.to_string()));
            }
            stack.push((indent, name, 0));
        } else {
            out.push((full, rest.trim_end_matches(',').to_string()));
        }
    }
    out
}

/// Whether `path` matches a pattern (`*` one part; the pattern a prefix of the path's parts).
fn matches(path: &str, pat: &str) -> bool {
    // the `Ok(` wrapper's part
    let path = path.strip_prefix("0.").unwrap_or(path);
    let p: Vec<&str> = path.split(['.', '#']).collect();
    let q: Vec<&str> = pat.split('.').collect();
    q.len() <= p.len() && q.iter().zip(&p).all(|(a, b)| *a == "*" || a == b)
}

/// The reference's `race` section, without its `Ok(` wrapper's path part.
fn reference(dump: &Path) -> Option<String> {
    let t = std::fs::read_to_string(dump).ok()?;
    let start = t.find("\n## race\n")? + "\n## race\n".len();
    let end = t[start..].find("\n## ").map_or(t.len(), |e| start + e);
    Some(t[start..end].to_string())
}

/// The game's world as the oracle's bridge projects it: the race's static parts (course, AI lines, classic tables) left
/// out.
fn ours(w: &profile_classic::world::World<classic_core::units::Classic>) -> String {
    let mut w = w.clone();
    w.race.course = None;
    w.race.classic_tables = None;
    w.race.ai_lines = Default::default();
    format!("{:#?}", Ok::<_, ()>(w))
}

#[derive(Default)]
struct Diff {
    fields: u64,
    equal_fields: u64,
    first: Vec<String>,
    only_theirs: BTreeMap<String, u64>,
    only_ours: BTreeMap<String, u64>,
    /// Differing paths by shape: count, first field, first values.
    shapes: BTreeMap<String, (u64, u64, String)>,
}

fn compare(field: u64, ours: &str, theirs: &str, d: &mut Diff) {
    d.fields += 1;
    let a: BTreeMap<String, String> = leaves(ours).into_iter().collect();
    let b: BTreeMap<String, String> = leaves(theirs).into_iter().collect();
    let mut differ = Vec::new();
    for (k, v) in &b {
        if NOT_DECODED.iter().any(|p| matches(k, p)) {
            continue;
        }
        match a.get(k) {
            Some(x) if x == v => {}
            Some(x) => {
                let e = d.shapes.entry(generic(k)).or_insert((0, field, String::new()));
                e.0 += 1;
                if e.2.is_empty() {
                    e.2 = format!("ours {x} reference {v}");
                }
                differ.push(format!("field {field}: {k}: ours {x} reference {v}"))
            }
            None => *d.only_theirs.entry(generic(k)).or_default() += 1,
        }
    }
    for k in a.keys() {
        if !b.contains_key(k) && !OURS_ONLY.iter().chain(NOT_DECODED).any(|p| matches(k, p)) {
            *d.only_ours.entry(generic(k)).or_default() += 1;
        }
    }
    if differ.is_empty() {
        d.equal_fields += 1;
    } else if d.first.len() < 60 {
        let n = differ.len();
        d.first.push(format!("field {field}: {n} leaves differ"));
        d.first.extend(differ.into_iter().take(25));
    }
}

/// A path with its numbers as `*` (for counting shapes).
fn generic(p: &str) -> String {
    p.split('.')
        .map(|s| if s.chars().all(|c| c.is_ascii_digit()) { "*" } else { s })
        .collect::<Vec<_>>()
        .join(".")
}

/// The read shifts tried, in order (fields from `start + 2 x frame`; the first that agrees is taken).
const SHIFTS: [i64; 9] = [-3, -4, -2, -5, -1, -6, 0, -7, -8];
/// The shift of a stretch the reference cannot settle.
const DEFAULT_SHIFT: i64 = -3;

/// One frame's facts: its pad command and the race clock, pause cursor and blink after it.
type Facts = (profile_classic::input::PadCommand, (i64, i64, i64));

/// `frames.txt`: `FIELD FLAGS BUTTONS STEER THROTTLE BRAKE CLOCK CURSOR BLINK` lines (empty when missing).
fn read_frames(path: &Path) -> BTreeMap<i64, Facts> {
    let t = std::fs::read_to_string(path).unwrap_or_default();
    t.lines()
        .filter_map(|l| {
            let v: Vec<i64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            let b = |i: usize| v.get(i).and_then(|x| u8::try_from(*x).ok());
            let c = profile_classic::input::PadCommand {
                flags: b(1)?,
                buttons: b(2)?,
                steer: b(3)?,
                throttle_step: b(4)?,
                brake_step: b(5)?,
            };
            Some((*v.first()?, (c, (*v.get(6)?, *v.get(7)?, *v.get(8)?))))
        })
        .collect()
}

/// The frame record of the log's held word at `field`.
fn command(held: &[u16], field: i64, controls: &profile_classic::pad::ControllerSetup) -> FrameRecord {
    let wire = held.get(field.max(0) as usize).copied().unwrap_or(0);
    let report = profile_classic::pad::PadReport {
        kind: profile_classic::pad::ReportKind::Digital,
        wire,
        bytes: [128; 4],
    };
    profile_classic::pad::frame_record(&report, controls)
}

/// The reference's race record stream at a dump: frames recorded, the current entry's run (its frames - 1) and its
/// values (flags, buttons, steer, pedal steps).
struct Tail {
    recorded: i64,
    run: i64,
    values: [u8; 4],
}

fn stream_tail(theirs: &str) -> Option<Tail> {
    let at = theirs.find("InputStream {")?;
    let t = &theirs[at..];
    let num = |name: &str| -> Option<i64> {
        let k = t.find(&format!("{name}: "))? + name.len() + 2;
        t[k..]
            .split(|c: char| c == ',' || c.is_whitespace())
            .next()?
            .parse()
            .ok()
    };
    let v = t.find("values: [")? + "values: [".len();
    let vals: Vec<u8> = t[v..]
        .split(']')
        .next()?
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    Some(Tail {
        recorded: num("recorded")?,
        run: num("run")?,
        values: vals.try_into().ok()?,
    })
}

/// Whether the commands `cmd(k)` of frames `0..frames` end as the stream's tail does.
fn tail_agrees(t: &Tail, frames: i64, cmd: impl Fn(i64) -> profile_classic::input::PadCommand) -> bool {
    if t.recorded != frames || t.run < 0 {
        return t.recorded == 0;
    }
    let pack =
        |c: profile_classic::input::PadCommand| [c.flags, c.buttons, c.steer, c.throttle_step | (c.brake_step << 4)];
    let first = frames - 1 - t.run;
    (first..frames).all(|k| pack(cmd(k)) == t.values) && (first == 0 || pack(cmd(first - 1)) != t.values)
}

#[test]
#[ignore]
fn red05357_runs_as_the_oracle() {
    let dir = g6();
    let ovol_dir = std::env::var_os("GTL_OVOL_GT2")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("ovol/gt2"));
    let log_path = dir.join("rec/record-20261030-05357.log");
    let card = dir.join("rec/record-20261030-05357.card1.mcd");
    // GTL_G6_DUMPS=DIR: another dump set (the per-frame `oracle2` dumps for finding a divergence's frame)
    let dumps = std::env::var_os("GTL_G6_DUMPS").map_or_else(|| dir.join("oracle/dump"), PathBuf::from);
    // GTL_G6_FROM=FIELD: compare only from this field on (the frames before still run)
    let from: u64 = std::env::var("GTL_G6_FROM")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(FIRST_FIELD);
    for p in [&ovol_dir, &log_path, &card, &dumps] {
        if !p.exists() {
            eprintln!("SKIP: {} missing", p.display());
            return;
        }
    }
    let o = ovol::io::Ovol::open(&ovol_dir).expect("the OVol opens");
    let data = ClassicData::read(&o).expect("GT2's classic data");
    let save = game::garage::SaveGarage::read(&card).expect("the start card");
    let car = save.current_car().expect("a current car").clone();
    let tune = cardb::setup::decode(&car.setup);
    let spec = data.tuned_spec(car.body, &tune).expect("the player's spec");
    let model = *data.model(car.body).expect("the player's model box");
    let player = EntryCar {
        car: car.body,
        clicks: load::damper_clicks(&data.cars, &tune, &spec),
        spec,
        model,
        transmission: car.transmission,
        driver: DriverKind::Player1,
        grid: None,
        color: 0,
        sound: 0,
    };
    let id = data
        .events
        .iter()
        .filter(|e| e.source == ovol::models::records::gt2_classic::EventSource::GtMode)
        .nth(EVENT_INDEX)
        .map(|e| e.event_id.clone())
        .expect("the event");
    let options = RaceOptions {
        options: save.race_options,
        ..RaceOptions::default()
    };
    let seed = std::env::var("GTL_G6_SEED")
        .ok()
        .and_then(|v| {
            if v == "rec" {
                Some(FIELD_SEED)
            } else {
                u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()
            }
        })
        .unwrap_or(ORACLE_SEED);
    let (mut b, picks) = data.event_race(&id, player, seed, options).expect("the race builds");
    b.start.board_seed = BOARD_SEED;
    eprintln!("05357: event {id} on {}, picks {picks:?}", b.course_stem);
    let course = load::read_course(&o, &b.course_stem).expect("the course");
    // GTL_G6_FIND=E1,E2,..: the field seeds whose picks 1.. are these entries
    if let Ok(want) = std::env::var("GTL_G6_FIND") {
        let want: Vec<u16> = want.split(',').filter_map(|x| x.parse().ok()).collect();
        let src = ovol::models::records::gt2_classic::EventSource::GtMode;
        let ev = data.event(src, &id).expect("the event").clone();
        let cat = data.catalog(src).expect("the catalog");
        for seed in 0..0x0010_0000u32 {
            let p = race::field::draw_field(&cat, &data.cars, &ev.cars, &[], 6, seed);
            if p.len() == 6 && p[1..].iter().map(|x| x.entry).eq(want.iter().copied()) {
                eprintln!("seed {seed:#x}: {:?}", p.iter().map(|x| x.entry).collect::<Vec<_>>());
            }
        }
    }
    // GTL_G6_LIST: every listed car of the event, its box and wheelbase as the world's spec holds them
    if std::env::var_os("GTL_G6_LIST").is_some() {
        let src = ovol::models::records::gt2_classic::EventSource::GtMode;
        let ev = data.event(src, &id).expect("the event").clone();
        let cat = data.catalog(src).expect("the catalog");
        for (k, w) in ev.cars.iter().enumerate() {
            let entry = w.entry as u16;
            let car = cat.car(entry);
            let pick = race::field::Pick {
                entry,
                car,
                body: car,
                color: 0,
            };
            let Ok(e) = data.opponent_entry(src, &pick, 1) else {
                eprintln!("list {k}: entry {entry} car {car:#x}: no entry");
                continue;
            };
            let mut b2 = b.clone();
            b2.entries.truncate(1);
            b2.entries.push(e);
            let w2 = load::build_world(&data.tables, &course, &b2).expect("world");
            let g = &w2.cars.spec.rows[1].geometry;
            eprintln!(
                "list {k}: entry {entry} spec {} car {} usable {} colors {} box {:?} {:?} wheelbase {:?}",
                w.color_spec,
                cardb::ids::CarId(car).label(),
                cat.usable(car),
                cat.colors(car).len(),
                g.box_half_length,
                g.box_half_width,
                g.wheelbase
            );
        }
    }
    let mut w = load::build_world(&data.tables, &course, &b).expect("the world builds");
    let h0 = w.race.hold.fields_left.0;
    // the field the race's first frame reads its pad at (frames step 2 fields; the hold says where the run is)
    let start = FIRST_FIELD as i64 - i64::from(h0 - FIRST_HOLD);
    let pad_shift: i64 = std::env::var("GTL_PAD_SHIFT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    eprintln!("hold {h0}: the race starts at field {start} (pad shift {pad_shift})");
    let log = std::fs::read_to_string(&log_path).expect("the log");
    let held = held_by_field(&log, 60_000);
    let mut fields: Vec<u64> = std::fs::read_dir(&dumps)
        .expect("the dumps")
        .filter_map(|e| {
            let n = e.ok()?.file_name().into_string().ok()?;
            n.strip_prefix("state-")?.strip_suffix(".txt")?.parse().ok()
        })
        .filter(|&f| f >= FIRST_FIELD.max(from))
        .collect();
    fields.sort_unstable();
    // the oracle's own facts of each frame (`frames.txt`, from oracle2's per-frame dumps by `frames.py`; GTL_G6_FRAMES
    // another file): the pad command (`race.streams.pads[0]`), the race clock and the pause menu (cursor, blink)
    // of the dump after the frame
    let frames_file = std::env::var_os("GTL_G6_FRAMES").map_or_else(|| dir.join("frames.txt"), PathBuf::from);
    let facts = read_frames(&frames_file);
    eprintln!("{}: {} frames", frames_file.display(), facts.len());
    let with_exact = |frame: i64, mut rec: FrameRecord| {
        if let Some((c, _)) = facts.get(&(start + 2 * (frame + 1))) {
            rec.command = *c;
        }
        rec
    };
    // the race buttons (Start, the pause menu's) have no per-frame record: where the log's read shifts give
    // different words, the frame takes the word whose clock and pause menu agree with the next two frames' facts
    let race_held = |frame: i64,
                     runner: &Runner,
                     w: &profile_classic::world::World<classic_core::units::Classic>,
                     rec: FrameRecord,
                     held_at: &dyn Fn(i64) -> u32| {
        let mut options: Vec<u32> = vec![rec.race_held];
        for s in SHIFTS.iter().chain(&[1, 2, 3]) {
            let h = held_at(*s);
            if !options.contains(&h) {
                options.push(h);
            }
        }
        if options.len() == 1 {
            return rec.race_held;
        }
        let Some((_, want)) = facts.get(&(start + 2 * (frame + 1))) else {
            return rec.race_held;
        };
        // the frame and the one after it (a press acts on the frame after: the pause stops the clock there; the next
        // frame may take any of the words)
        let then = facts.get(&(start + 2 * (frame + 2))).map(|f| f.1);
        let key = |x: &profile_classic::world::World<classic_core::units::Classic>| {
            (
                x.race.clock.units.0 as i64,
                i64::from(x.race.pause.cursor),
                i64::from(x.race.pause.blink),
            )
        };
        for h in &options {
            let (mut r, mut x) = (runner.clone(), w.clone());
            let done = r.frame(&mut x, FrameRecord { race_held: *h, ..rec }).done;
            if key(&x) != *want {
                continue;
            }
            if done {
                // the drive ended on this frame (the pause menu's Exit): no frame after it
                return *h;
            }
            let next_fits = |t: (i64, i64, i64)| {
                options.iter().any(|h2| {
                    let (mut r2, mut x2) = (r.clone(), x.clone());
                    r2.frame(&mut x2, FrameRecord { race_held: *h2, ..rec });
                    key(&x2) == t
                })
            };
            if then.is_none_or(next_fits) {
                return *h;
            }
        }
        rec.race_held
    };
    let mut runner = Runner::new();
    let mut shifts: Vec<i64> = Vec::new();
    // dumps whose stream tail no shift explains
    let mut unsettled: Vec<u64> = Vec::new();
    let mut frames: i64 = 0;
    let mut d = Diff::default();
    let mut ended = false;
    for f in fields {
        let Some(theirs) = reference(&dumps.join(format!("state-{f}.txt"))) else {
            continue;
        };
        if !theirs.trim_start().starts_with("Ok(") {
            // the race overlay is gone: the race ended before this field
            break;
        }
        let want = (f as i64 - start) / 2;
        // the frames' pad reads: the log has no mark of where in a frame GT2 read the pad, so each stretch between
        // two dumps takes the read shift whose commands agree with the reference's record stream at its end (the
        // current command and how many frames it has run)
        let shift = stream_tail(&theirs).and_then(|tail| {
            SHIFTS.iter().map(|&s| s + pad_shift).find(|&s| {
                tail_agrees(&tail, want, |k| {
                    command(&held, start + 2 * k + s, &save.controls).command
                })
            })
        });
        if shift.is_none() {
            unsettled.push(f);
        }
        let shift = shift.unwrap_or(DEFAULT_SHIFT + pad_shift);
        shifts.push(shift);
        while frames < want && !ended {
            let mut rec = with_exact(frames, command(&held, start + 2 * frames + shift, &save.controls));
            if !facts.is_empty() {
                rec.race_held = race_held(frames, &runner, &w, rec, &|s| {
                    command(&held, start + 2 * frames + s, &save.controls).race_held
                });
            }
            ended = runner.frame(&mut w, rec).done;
            frames += 1;
        }
        let mine = ours(&w);
        // GTL_G6_OURS=DIR: the game's text of every compared field (for finding differences)
        if let Some(dir) = std::env::var_os("GTL_G6_OURS") {
            let _ = std::fs::write(PathBuf::from(dir).join(format!("ours-{f}.txt")), &mine);
        }
        compare(f, &mine, &theirs, &mut d);
    }
    // the drive to its end (at most ten minutes of frames more)
    let cap = frames + 18_000;
    let last = shifts.last().copied().unwrap_or(DEFAULT_SHIFT);
    while !ended && frames < cap {
        let mut rec = with_exact(frames, command(&held, start + 2 * frames + last, &save.controls));
        if !facts.is_empty() {
            rec.race_held = race_held(frames, &runner, &w, rec, &|s| {
                command(&held, start + 2 * frames + s, &save.controls).race_held
            });
        }
        ended = runner.frame(&mut w, rec).done;
        frames += 1;
    }
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    for s in &shifts {
        *counts.entry(*s).or_default() += 1;
    }
    eprintln!("pad read shifts (fields from the frame's even field, stretches): {counts:?}");
    eprintln!(
        "stretches no shift explains: {} {:?}",
        unsettled.len(),
        &unsettled[..unsettled.len().min(20)]
    );
    assert_eq!(w.race.split, Default::default(), "split screen's rules are off");
    assert!(!w.race.rescue_keeps_laps, "the rescue's lap line rule is off");
    assert!(!w.race.rescue_checks_place, "the rescue's check of its place is off");
    assert!(!w.race.reversing_ends, "GT2's reversing state is GT2's");
    assert!(w.race.time_limit.is_none(), "GT2's own time limit");
    assert!(!w.race.slow_cars, "no rule for the cars that get away slowly");
    assert!(!w.race.weak_cars, "no rule for the weakest cars' pull");
    let r = &w.race.result;
    eprintln!(
        "05357: {} frames, {} ticks, end {:?}, place {:?}, total {:?}, points {:?}",
        runner.frames, runner.ticks, runner.end, r.place, r.total, r.points
    );
    eprintln!("hash fields compared {}, equal {}", d.fields, d.equal_fields);
    for l in d.first.iter().take(30) {
        eprintln!("  {l}");
    }
    for (k, (n, f, v)) in &d.shapes {
        eprintln!("  shape {k}: {n} (first at field {f}: {v})");
    }
    if !d.only_theirs.is_empty() {
        eprintln!("only in the reference (path shapes, counts): {:?}", d.only_theirs);
    }
    if !d.only_ours.is_empty() {
        eprintln!("only ours (path shapes, counts): {:?}", d.only_ours);
    }
    assert!(d.fields > 200, "the reference's race fields");
    assert_eq!(d.equal_fields, d.fields, "every hash field equal");
    assert!(d.only_theirs.is_empty() && d.only_ours.is_empty(), "the same fields");
}
