//! GT2's classic race data at install: the program tables from the executable
//! and the race overlay ([`tables`]), the car database's rows ([`cars_record`], typed by the generated
//! `classic_rows`), the license demos ([`demos_record`]), and each course's classic block from its `.tro` and
//! `.crsinfo` row ([`course`]), as `Gt2Classic` records. Only here do GT2's RAM addresses appear, as "where in this file" facts;
//! the records hold none.
//!
//! Facts: the places are those of its `gt2-game/src/tables.rs` (`RaceTables::read`,
//! `camera_tables`), the seed block's layout that of `gt2-game` `seed_block` and gt2-world `resources.rs`, the effect
//! bytes' roles those of gt2-world `physics/classic/effects.rs` (`8004269C`), the course block that of gt2-course
//! `world::course_from_tro`, the demo file's layout that of gt2-game `demo.rs` (`LicenceDemo::parse`, `decode`). The
//! G1 gate (`tests/classic.rs`) compares both with the earlier port's own output.

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::gt2_classic::{ArcadeCourse, 
    AiNode, AiSeedRow, CARS_ID, CarModelBox, ChaseOffset, ClassicCourse, ClassicEvent, ClassicSection, CurvePoint,
    CarColors, DEMOS_ID, DigitalSteering, EVENT_RULES_ID, EffectParams, EventCarWord, EventRules, EventSource, RALLY_ID,
    FaceGrid, Gt2Classic, LicenceDemo, LicenceTestRef, OnboardView, OpponentCar, OpponentList, PadInput, PedalRamps,
    PickTables, RaceTables, RoadFace, RoadVertex, SeedBlock, TABLES_ID, Wall, XaTrack,
};
use ovol::models::records::gt2_rows::RaceSpec;

use crate::classic_rows::{self, Row};

use crate::course::names::CrsTable;
use crate::course::tro::{Section, Tro};
use crate::program;
use crate::ui2d::{OVL, overlay};

/// The files the tables are read from, in reading order: the executable and the overlays.
pub fn inputs(disc: &dyn DiscFiles) -> Result<[String; 2], Error> {
    Ok([program::name(disc)?, OVL.to_string()])
}

/// `.crsinfo` flag 4: a dirt course.
pub const DIRT: u16 = 0x04;

// The executable (PS-X EXE: load address at +0x18, text from +0x800).
const SINE: u32 = 0x8009_2E48; // s16 x 5120
const ATAN: u32 = 0x800A_47C0; // s16 x 4097
const ATAN_MIRROR: u32 = 0x800A_2784; // s8 x 8
const ATAN_BASE: u32 = 0x800A_278C; // s16 x 8
const GEAR_FILL: u32 = 0x8009_20DA; // u8 x 48
const ASIN: u32 = 0x800A_27BC; // s16 x 4097
const ASIN_COS: u32 = 0x800A_0780; // s16 x 4096
const XA_TRACKS: u32 = 0x8009_56B8; // 21 x {name pointer, start, end}
const XA_TRACK_COUNT: u32 = 21;
// The race overlay (GT2.OVL member 0, run at 0x80010000).
const RACE_OVERLAY: usize = 0;
const OVERLAY_BASE: u32 = 0x8001_0000;
const SEED_BLOCK: u32 = 0x8004_6D40; // 200 bytes
const LINE_FALLBACK: u32 = 0x8004_6CF4; // s8 [7][5]
const SPRING_RANGE: u32 = 0x8004_6CE8; // u8 x 2
const LSD_LETTERS: u32 = 0x8004_6CEC; // s8 x 8
const PEDAL_STEPS: u32 = 0x8002_F480; // s16 x 16
const ANALOG_CURVE: u32 = 0x8004_6CC4; // s16 count, pad, u32 x pointer, u32 y pointer
const CAMERA_LAG: u32 = 0x8004_6BB4; // 2 x [s32; 2]
const SMOKE_FADE: u32 = 0x8002_F4A4; // s16 x 16
const ONE_MAKE_COURSE: u32 = 0x8002_F1B8; // NUL-ended name
const CHASE_UP: u32 = 0x8002_F2FC; // s32 x 2 (near, far)
const CHASE_BACK: u32 = 0x8002_F304;
const SPLIT_UP: u32 = 0x8002_F30C;
const SPLIT_BACK: u32 = 0x8002_F314;
const FOV_H: u32 = 0x8002_F31C; // u16 x 3
const ONBOARD: u32 = 0x8002_F324; // 13 x {s32 x 3, s16 x 6}

/// A program image: bytes at the addresses the program runs them at.
struct Image<'a> {
    name: &'static str,
    bytes: &'a [u8],
    base: u32,
}

impl Image<'_> {
    fn at(&self, addr: u32, n: usize) -> Result<&[u8], Error> {
        let o = addr.wrapping_sub(self.base) as usize;
        self.bytes
            .get(o..o.saturating_add(n))
            .ok_or_else(|| Error(format!("{}: {addr:#010x}+{n:#x} past its end", self.name)))
    }
    fn u8(&self, addr: u32) -> Result<u8, Error> {
        Ok(self.at(addr, 1)?[0])
    }
    fn i8s<const N: usize>(&self, addr: u32) -> Result<[i8; N], Error> {
        let b = self.at(addr, N)?;
        Ok(std::array::from_fn(|i| b[i] as i8))
    }
    fn u8s<const N: usize>(&self, addr: u32) -> Result<[u8; N], Error> {
        let b = self.at(addr, N)?;
        Ok(std::array::from_fn(|i| b[i]))
    }
    fn u16(&self, addr: u32) -> Result<u16, Error> {
        let b = self.at(addr, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&self, addr: u32) -> Result<u32, Error> {
        let b = self.at(addr, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&self, addr: u32) -> Result<i32, Error> {
        self.u32(addr).map(|v| v as i32)
    }
    fn i16s(&self, addr: u32, n: usize) -> Result<Vec<i16>, Error> {
        Ok(self
            .at(addr, 2 * n)?
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect())
    }
    fn i16a<const N: usize>(&self, addr: u32) -> Result<[i16; N], Error> {
        let v = self.i16s(addr, N)?;
        Ok(std::array::from_fn(|i| v[i]))
    }
    /// A NUL-ended Latin-1 string (at most 64 bytes, as the game's names are).
    fn cstr(&self, addr: u32) -> Result<String, Error> {
        let o = addr.wrapping_sub(self.base) as usize;
        let b = self
            .bytes
            .get(o..)
            .ok_or_else(|| Error(format!("{}: {addr:#010x} past its end", self.name)))?;
        Ok(b.iter()
            .take(64)
            .take_while(|&&c| c != 0)
            .map(|&c| char::from(c))
            .collect())
    }
}

/// The executable's text as an image (a PS-X EXE: load address at +0x18, text from +0x800).
fn executable(exe: &[u8]) -> Image<'_> {
    let word: [u8; 4] = std::array::from_fn(|i| exe.get(0x18 + i).copied().unwrap_or(0));
    Image {
        name: "the program",
        bytes: exe.get(0x800..).unwrap_or_default(),
        base: u32::from_le_bytes(word),
    }
}

fn file(disc: &dyn DiscFiles, name: &str) -> Result<Vec<u8>, Error> {
    disc.file(name)
        .ok_or_else(|| Error(format!("{name}: not in this image")))
}

/// The race's program tables from the disc's executable and race overlay.
pub fn tables(disc: &dyn DiscFiles) -> Result<RaceTables, Error> {
    let (_, exe_file, build) = program::read(disc)?;
    let exe = executable(&exe_file);
    let race_bytes = overlay(&file(disc, OVL)?, RACE_OVERLAY)?;
    let race = Image {
        name: "GT2.OVL race overlay",
        bytes: &race_bytes,
        base: OVERLAY_BASE,
    };
    let gf = exe.at(build.exe(GEAR_FILL), 48)?;
    let gear_fill: [[u8; 6]; 8] = std::array::from_fn(|r| std::array::from_fn(|k| gf[6 * r + k]));
    let lf = race.at(build.overlay(RACE_OVERLAY, LINE_FALLBACK), 35)?;
    let line_fallback: [[i8; 5]; 7] = std::array::from_fn(|r| std::array::from_fn(|k| lf[5 * r + k] as i8));
    let n =
        usize::try_from(race.u16(build.overlay(RACE_OVERLAY, ANALOG_CURVE))? as i16).map_err(|_| Error("analog curve: a negative count".into()))?;
    let (xs, ys) = (
        race.i16s(race.u32(build.overlay(RACE_OVERLAY, ANALOG_CURVE) + 4)?, n)?,
        race.i16s(race.u32(build.overlay(RACE_OVERLAY, ANALOG_CURVE) + 8)?, n)?,
    );
    let analog_curve = xs.into_iter().zip(ys).map(|(x, y)| CurvePoint { x, y }).collect();
    let lag =
        |r: u32| -> Result<[i32; 2], Error> { Ok([race.i32(build.overlay(RACE_OVERLAY, CAMERA_LAG) + 8 * r)?, race.i32(build.overlay(RACE_OVERLAY, CAMERA_LAG) + 8 * r + 4)?]) };
    let xa_tracks = (0..XA_TRACK_COUNT)
        .map(|k| {
            Ok(XaTrack {
                start_sector: exe.u32(build.exe(XA_TRACKS) + 12 * k + 4)?,
                end_sector: exe.u32(build.exe(XA_TRACKS) + 12 * k + 8)?,
            })
        })
        .collect::<Result<_, Error>>()?;
    let off = |up: u32, back: u32, k: u32| -> Result<ChaseOffset, Error> {
        Ok(ChaseOffset {
            up: race.i32(up + 4 * k)?,
            back: race.i32(back + 4 * k)?,
        })
    };
    let onboard = (0..13u32)
        .map(|i| {
            let a = build.overlay(RACE_OVERLAY, ONBOARD) + 24 * i;
            let h = race.i16a::<6>(a + 12)?;
            Ok(OnboardView {
                offset: [race.i32(a)?, race.i32(a + 4)?, race.i32(a + 8)?],
                turn: [h[0], h[1], h[2]],
                tilt: [h[3], h[4], h[5]],
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(RaceTables {
        sine: exe.i16s(build.exe(SINE), 5120)?,
        atan: exe.i16s(build.exe(ATAN), 4097)?,
        atan_mirror: exe.i8s(build.exe(ATAN_MIRROR))?,
        atan_base: exe.i16a(build.exe(ATAN_BASE))?,
        asin: exe.i16s(build.exe(ASIN), 4097)?,
        asin_cos: exe.i16s(build.exe(ASIN_COS), 4096)?,
        gear_fill,
        spring_range: [race.u8(build.overlay(RACE_OVERLAY, SPRING_RANGE))?, race.u8(build.overlay(RACE_OVERLAY, SPRING_RANGE) + 1)?],
        lsd_letters: race.i8s(build.overlay(RACE_OVERLAY, LSD_LETTERS))?,
        line_fallback,
        pedal_steps: race.i16a(build.overlay(RACE_OVERLAY, PEDAL_STEPS))?,
        analog_curve,
        camera_lag: [lag(0)?, lag(1)?],
        smoke_fade: race.i16a(build.overlay(RACE_OVERLAY, SMOKE_FADE))?,
        one_make_course: race.cstr(build.overlay(RACE_OVERLAY, ONE_MAKE_COURSE))?,
        xa_tracks,
        chase: [off(build.overlay(RACE_OVERLAY, CHASE_UP), build.overlay(RACE_OVERLAY, CHASE_BACK), 0)?, off(build.overlay(RACE_OVERLAY, CHASE_UP), build.overlay(RACE_OVERLAY, CHASE_BACK), 1)?],
        split_chase: [off(build.overlay(RACE_OVERLAY, SPLIT_UP), build.overlay(RACE_OVERLAY, SPLIT_BACK), 0)?, off(build.overlay(RACE_OVERLAY, SPLIT_UP), build.overlay(RACE_OVERLAY, SPLIT_BACK), 1)?],
        fov_h: [race.u16(build.overlay(RACE_OVERLAY, FOV_H))?, race.u16(build.overlay(RACE_OVERLAY, FOV_H) + 2)?, race.u16(build.overlay(RACE_OVERLAY, FOV_H) + 4)?],
        onboard: onboard.try_into().map_err(|_| Error("on-board views: not 13".into()))?,
        seed: seed_block(&race.u8s::<200>(build.overlay(RACE_OVERLAY, SEED_BLOCK))?),
    })
}

/// The 200-byte race-start seed data, every byte in a named field.
pub fn seed_block(b: &[u8; 200]) -> SeedBlock {
    fn arr<const N: usize>(b: &[u8]) -> [u8; N] {
        std::array::from_fn(|i| b[i])
    }
    let row = |r: usize| {
        let x = &b[60 + 16 * r..76 + 16 * r];
        AiSeedRow {
            brake_margin: x[0],
            corner_gain_pct: x[1],
            corner_offset_kmh: x[2],
            steering_gain_pct: x[3],
            over_limit_throttle_cut_pct: x[4],
            over_limit_brake_add_pct: x[5],
            lookahead_full_speed_kmh: x[6],
            lookahead_min_m: x[7],
            lookahead_max_m: x[8],
            asc_gain_pct: x[9],
            asc_threshold_pct: x[10],
            tcs_slope_tenths: x[11],
            tcs_knee_pct: x[12],
            tcs_gain_tenths: x[13],
            grip_mix_pct: x[14],
            unread: x[15],
        }
    };
    // the emitter's bytes, b[140..180]: squeal 140..149, smoke pairs (tarmac, off-road) 152..170, 170, 171
    let pair = |o: usize| [b[o], b[o + 1]];
    let effects = EffectParams {
        squeal_side_gain: b[140],
        squeal_side_cap: b[141],
        squeal_spin_gain: b[142],
        squeal_lock_gain: b[143],
        squeal_slip_cap: b[144],
        squeal_slip_base: b[145],
        squeal_cap: b[146],
        squeal_floor: b[147],
        squeal_bump_gain: b[148],
        unread_a: arr(&b[149..]),
        smoke_angle_gain: pair(152),
        smoke_angle_cap: pair(154),
        smoke_spin_gain: pair(156),
        smoke_lock_gain: pair(158),
        smoke_slip_cap: pair(160),
        smoke_slip_base: pair(162),
        smoke_cap: pair(164),
        smoke_floor: pair(166),
        smoke_pulse: pair(168),
        smoke_bump_gain: b[170],
        smoke_bump_cap: b[171],
        unread_b: arr(&b[172..]),
    };
    SeedBlock {
        air_factor_tenths: b[0],
        slipstream_floor_tenths: b[1],
        wall_speed_loss_tarmac: [b[2], b[3]],
        wall_speed_loss_dirt: [b[4], b[5]],
        unread_a: arr(&b[6..]),
        rolling_curve_points: b[11],
        rolling_curve_speed: arr(&b[12..]),
        rolling_curve_factor: arr(&b[20..]),
        bump_amplitude: arr(&b[28..]),
        rolling_resistance: arr(&b[36..]),
        bump_frequency: arr(&b[44..]),
        off_road: arr(&b[52..]),
        ai_rows: std::array::from_fn(row),
        effects,
        pedal_ramps: PedalRamps {
            throttle_up: b[180],
            throttle_down: b[181],
            brake_up: b[182],
            brake_down: b[183],
            handbrake_up: b[184],
            handbrake_down: b[185],
        },
        unread_b: arr(&b[186..]),
        steering: DigitalSteering {
            spring: b[197],
            damping_tenths: b[198],
            centering: b[199],
        },
    }
}

/// The `gt2-classic` record of the tables.
pub fn tables_record(disc: &dyn DiscFiles) -> Result<Gt2Classic, Error> {
    Ok(Gt2Classic {
        id: TABLES_ID.to_string(),
        tables: Some(tables(disc)?),
        course: None,
        cars: None,
        demos: None,
        events: None,
        models: None,
        opponents: None,
        picks: None,
        arcade_parts: None,
        car_colors: None,
        arcade_courses: None,
    })
}

/// A course's classic block from its parsed `.tro` and its `.crsinfo` flags.
pub fn course(tro: &Tro, flags: u16) -> Result<ClassicCourse, Error> {
    let h = &tro.head;
    let ai_lines = std::array::from_fn(|k| {
        h.ai.lines.get(k).cloned().flatten().map(|nodes| {
            nodes
                .iter()
                .map(|n| AiNode {
                    kind: n.ty,
                    x: n.x,
                    z: n.z,
                    radius: n.radius,
                    heading: n.angle,
                })
                .collect()
        })
    });
    Ok(ClassicCourse {
        length: h.track_length,
        sections: tro
            .sections
            .iter()
            .enumerate()
            .map(|(i, s)| section(s).map_err(|e| Error(format!("section {i}: {}", e.0))))
            .collect::<Result<_, _>>()?,
        splits: h.splits[..h.split_count.clamp(0, 8) as usize].to_vec(),
        grid_heading: h.grid_heading,
        grid_slots: h.grid.clone(),
        ai_lines,
        dirt: flags & DIRT != 0,
        point_to_point: flags & crate::course::names::POINT_TO_POINT != 0,
    })
}

/// One section: the high mesh's faces in list order (the grid's `[list, index]` cells become indices into that
/// order), its vertices, walls, plane and links.
fn section(s: &Section) -> Result<ClassicSection, Error> {
    let mut offsets = [0u32; 8];
    let mut faces = Vec::new();
    for (l, start) in offsets.iter_mut().enumerate() {
        *start = faces.len() as u32;
        for f in s.hi.list(l) {
            let mut v = [0u16; 4];
            for (k, x) in f.v.iter().enumerate().take(4) {
                v[k] = *x;
            }
            if f.v.len() == 3 {
                v[3] = f.i3x;
            }
            faces.push(RoadFace {
                v,
                quad: f.quad_bit,
                surface: f.surf,
                shade: f.shade,
                zone: f.zone,
            });
        }
    }
    let cells = s
        .grid
        .cells
        .iter()
        .map(|c| {
            c.iter()
                .map(|[l, i]| {
                    offsets
                        .get(usize::from(*l))
                        .map(|o| o + u32::from(*i))
                        .ok_or_else(|| Error(format!("a grid cell names face list {l}")))
                })
                .collect()
        })
        .collect::<Result<_, Error>>()?;
    Ok(ClassicSection {
        prev: s.prev,
        next: s.next,
        distance: s.dist,
        fa: s.fa,
        fb: s.fb,
        plane_point: s.plane_point,
        plane_normal: s.plane_normal,
        center: s.center,
        vertices: s
            .hi
            .vertices
            .iter()
            .map(|v| RoadVertex {
                x: v[0],
                z: v[1],
                y: v[2],
            })
            .collect(),
        faces,
        grid: FaceGrid {
            origin: s.grid.origin,
            shift: s.grid.shift,
            cells,
        },
        walls: s
            .walls
            .iter()
            .map(|w| Wall {
                a: w[0] as u16,
                b: w[1] as u16,
                normal: [w[2] as i16, w[3] as i16],
            })
            .collect(),
    })
}

/// Course `stem`'s classic record (under `id`) from its parsed `.tro` and the disc's `.crsinfo`; None when the
/// `.crsinfo` has no row for it (the race could not find its flags).
pub fn course_record(table: &CrsTable, stem: &str, id: &str, tro: &Tro) -> Result<Option<Gt2Classic>, Error> {
    let Some(row) = table.row(stem) else {
        return Ok(None);
    };
    Ok(Some(Gt2Classic {
        id: id.to_string(),
        tables: None,
        course: Some(course(tro, row.flags)?),
        cars: None,
        demos: None,
        events: None,
        models: None,
        opponents: None,
        picks: None,
        arcade_parts: None,
        car_colors: None,
        arcade_courses: None,
    }))
}

/// The `gt2-classic-cars` record: every table of the GT mode car database (`usa_gtmode_data.dat`, inflated), typed,
/// and the car models' box facts ([`car_models`]).
pub fn cars_record(db: &[u8], models: Vec<CarModelBox>) -> Result<Gt2Classic, Error> {
    let blocks = crate::rows::gtdt(db)?;
    Ok(Gt2Classic {
        id: CARS_ID.to_string(),
        tables: None,
        course: None,
        cars: Some(classic_rows::car_rows(&blocks)?),
        demos: None,
        events: None,
        models: Some(models),
        opponents: None,
        picks: None,
        arcade_parts: None,
        car_colors: None,
        arcade_courses: None,
    })
}

/// A car model's level-0 block (the level table's first block follows the table).
const MODEL_LOD0: usize = 0x884;

fn le16(b: &[u8], o: usize) -> Result<i16, Error> {
    b.get(o..o + 2)
        .map(|x| i16::from_le_bytes([x[0], x[1]]))
        .ok_or_else(|| Error(format!("short file ({} bytes)", b.len())))
}

/// One car's box facts from its day model (`.cdo`, inflated): level 0's x and z range and scale, the wheel centers'
/// x (front left, rear left) and z (all four).
pub fn car_model_box(car: u32, cdo: &[u8]) -> Result<CarModelBox, Error> {
    let h = |o: usize| le16(cdo, o);
    Ok(CarModelBox {
        car,
        x: [h(MODEL_LOD0 + 0x3C)?, h(MODEL_LOD0 + 0x44)?],
        z: [h(MODEL_LOD0 + 0x40)?, h(MODEL_LOD0 + 0x48)?],
        scale: h(MODEL_LOD0 + 0x4C)? as u16,
        wheel_x: [h(0x20)?, h(0x30)?],
        wheel_z: [h(0x24)?, h(0x2C)?, h(0x34)?, h(0x3C)?],
    })
}

/// A car code of up to 5 characters packed as GT2 packs it (shorter codes padded with `-`).
pub fn packed_car_code(code: &str) -> Option<u32> {
    ovol::models::records::codes::pack_code_padded(code)
}

/// The box facts of every car model on the disc (`carobj/<code>.cdo`), in car code order. Returns the facts and the
/// files read.
pub fn car_models(disc: &dyn DiscFiles) -> Result<(Vec<CarModelBox>, Vec<String>), Error> {
    let mut out = Vec::new();
    let mut files = Vec::new();
    for code in crate::draw::car::codes(disc) {
        let Some(car) = packed_car_code(&code) else {
            continue;
        };
        let f = format!("carobj/{code}.cdo");
        let d = disc
            .file(&format!("{f}.gz"))
            .ok_or_else(|| Error(format!("{f}: not in this image")))?;
        let d = crate::gz::maybe_gunzip(d).map_err(|e| Error(format!("{f}: {}", e.0)))?;
        out.push(car_model_box(car, &d).map_err(|e| Error(format!("{f}: {}", e.0)))?);
        files.push(f);
    }
    out.sort_by_key(|m| m.car);
    Ok((out, files))
}

/// The event databases: (source, file, its event block). The license and Arcade databases keep their events in
/// block 30, GT Mode's race database in block 0.
pub const EVENT_FILES: [(EventSource, &str, usize); 3] = [
    (EventSource::GtMode, "carparam/usa_gtmode_race.dat", 0),
    (EventSource::Licence, "carparam/usa_license_data.dat", 30),
    (EventSource::Arcade, "carparam/usa_arcade_data.dat", 30),
];

/// Bytes of an event record.
const EVENT_RECORD: usize = 156;
/// The license test IDs' prefixes in GT2's license record order (S, IA, IB, IC, A, B).
const LICENCE_PREFIXES: [&str; 6] = ["LIS", "LIA", "LIB", "LIC", "LJA", "LJB"];

/// A GTDT block's string table (none: empty).
fn gtdt_strings(d: &[u8], block: usize) -> Result<Vec<String>, Error> {
    let u16_at = |o: usize| -> Result<usize, Error> {
        d.get(o..o + 2)
            .map(|x| usize::from(u16::from_le_bytes([x[0], x[1]])))
            .ok_or_else(|| Error("GTDT: short".into()))
    };
    let n = u16_at(6)? / 2;
    if block >= n {
        return Err(Error(format!("GTDT: no block {block}")));
    }
    let o = le32(d, 8 + 8 * (n + block))? as usize;
    if o == 0 {
        return Ok(Vec::new());
    }
    let count = u16_at(o)?;
    let mut p = o + 2;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let len = usize::from(*d.get(p).ok_or_else(|| Error("GTDT: strings past the end".into()))?);
        let s = d
            .get(p + 1..p + 1 + len)
            .ok_or_else(|| Error("GTDT: strings past the end".into()))?;
        out.push(s.iter().map(|&c| char::from(c)).collect());
        p += len + 2;
    }
    Ok(out)
}

/// An event's 64 rule bytes, typed.
pub fn event_rules(e: &[u8; 64]) -> EventRules {
    let a4 = |o: usize| [e[o], e[o + 1], e[o + 2], e[o + 3]];
    EventRules {
        start_speed_kmh: e[0],
        laps: e[1],
        test_kind: e[2],
        licence_required: e[3],
        ai_grip: std::array::from_fn(|c| [e[4 + c], e[8 + c]]),
        ai_throttle_cap: a4(12),
        ai_brake_margin: a4(16),
        rubber_band: std::array::from_fn(|k| e[20 + k]),
        tire_wear: std::array::from_fn(|k| e[29 + k]),
        stop_box: [e[36], e[37]],
        spare: [e[38], e[39]],
        licence_targets: std::array::from_fn(|k| [e[40 + 2 * k], e[41 + 2 * k]]),
        near_miss_limit: e[48],
        rally: e[49],
        eligible_list: e[50],
        drivetrain: e[51],
        prizes_hundreds: std::array::from_fn(|k| u16::from_le_bytes([e[52 + 2 * k], e[53 + 2 * k]])),
    }
}

/// One event record (156 bytes) with its block's strings.
pub fn classic_event(source: EventSource, r: &[u8], strings: &[String]) -> Result<ClassicEvent, Error> {
    if r.len() < EVENT_RECORD {
        return Err(Error(format!("event record: {} bytes", r.len())));
    }
    let u16_at = |o: usize| u16::from_le_bytes([r[o], r[o + 1]]);
    let s = |i: u16| strings.get(usize::from(i)).cloned().unwrap_or_default();
    let event_id = s(u16_at(0));
    let mut cars = Vec::new();
    for k in 0..16 {
        let w = le32(r, 4 + 4 * k)?;
        if w == 0 {
            break;
        }
        cars.push(EventCarWord {
            entry: w & 0x3FF_FFFF,
            color_spec: (w >> 26) as u8,
        });
    }
    let mut rules = [0u8; 64];
    rules.copy_from_slice(&r[0x44..0x84]);
    let licence = (source == EventSource::Licence)
        .then(|| {
            let l = LICENCE_PREFIXES
                .iter()
                .position(|p| event_id.len() >= 5 && event_id.starts_with(p))?;
            let b = event_id.as_bytes();
            let test = (i32::from(b[3]) - 48) * 10 + (i32::from(b[4]) - 48);
            Some(LicenceTestRef {
                licence: l as u8,
                test: test as u8,
            })
        })
        .flatten();
    Ok(ClassicEvent {
        source,
        licence,
        course: s(u16_at(2)),
        board_set: s(u16_at(0x94)),
        event_id,
        cars,
        rules: event_rules(&rules),
        prize_cars: [le32(r, 0x84)?, le32(r, 0x88)?, le32(r, 0x8C)?, le32(r, 0x90)?],
        power_limit_ps: u16_at(0x96),
        championship_bonus_hundreds: u16_at(0x98),
        car_kind: r[0x9A],
        modification: r[0x9B],
    })
}

/// The `gt2-classic-event-rules` record: every event record of [`EVENT_FILES`], in that order, each database in
/// file order. Returns it and the files read.
pub fn events_record(disc: &dyn DiscFiles) -> Result<(Gt2Classic, Vec<String>), Error> {
    let mut events = Vec::new();
    let mut opponents = Vec::new();
    let mut files = Vec::new();
    for (source, f, block) in EVENT_FILES {
        let d = disc
            .file(&format!("{f}.gz"))
            .or_else(|| disc.file(f))
            .ok_or_else(|| Error(format!("{f}: not in this image")))?;
        let d = crate::gz::maybe_gunzip(d).map_err(|e| Error(format!("{f}: {}", e.0)))?;
        let blocks = crate::rows::gtdt(&d).map_err(|e| Error(format!("{f}: {}", e.0)))?;
        let b = blocks
            .get(block)
            .ok_or_else(|| Error(format!("{f}: no block {block}")))?;
        let strings = gtdt_strings(&d, block).map_err(|e| Error(format!("{f}: {}", e.0)))?;
        for r in b.chunks_exact(EVENT_RECORD) {
            events.push(classic_event(source, r, &strings).map_err(|e| Error(format!("{f}: {}", e.0)))?);
        }
        if let Some(&(_, ob)) = OPPONENT_BLOCKS.iter().find(|o| o.0 == source) {
            let b = blocks
                .get(ob)
                .ok_or_else(|| Error(format!("{f}: no block {ob}")))?;
            opponents.push(OpponentList {
                source,
                cars: b.chunks_exact(OPPONENT_RECORD).map(opponent_car).collect(),
            });
        }
        files.push(f.to_string());
    }
    files.extend(inputs(disc)?);
    Ok((
        Gt2Classic {
            id: EVENT_RULES_ID.to_string(),
            tables: None,
            course: None,
            cars: None,
            demos: None,
            events: Some(events),
            models: None,
            opponents: Some(opponents),
            picks: Some(pick_tables(disc)?),
            arcade_parts: None,
            car_colors: None,
            arcade_courses: Some(arcade_courses(disc)?),
        },
        files,
    ))
}

/// The opponent car blocks: GT Mode's race database keeps its opponents in block 1, Arcade's database in block 31
/// (`CarDatabase::read`).
const OPPONENT_BLOCKS: [(EventSource, usize); 2] = [(EventSource::GtMode, 1), (EventSource::Arcade, 31)];
/// Bytes of an opponent car record.
const OPPONENT_RECORD: usize = 96;

/// One opponent car record.
pub fn opponent_car(r: &[u8]) -> OpponentCar {
    let u16_at = |o: usize| u16::from_le_bytes([r[o], r[o + 1]]);
    let arr = |o: usize| -> [u8; 2] { [r[o], r[o + 1]] };
    OpponentCar {
        car: u32::from_le_bytes([r[0], r[1], r[2], r[3]]),
        parts: std::array::from_fn(|k| u16_at(4 + 2 * k)),
        final_drive: u16_at(0x3A),
        auto_level: r[0x3C],
        lsd: std::array::from_fn(|k| r[0x3D + k]),
        downforce: arr(0x43),
        camber: arr(0x45),
        toe: arr(0x47),
        ride_height: arr(0x49),
        springs: arr(0x4B),
        dampers: std::array::from_fn(|k| r[0x4D + k]),
        stabilizers: arr(0x55),
        asc: r[0x57],
        tcs: r[0x58],
        unread_a: [r[0x59], r[0x5A], r[0x5B]],
        power_multiplier: u16_at(0x5C),
        unread_b: u16_at(0x5E),
    }
}

// The pick tables' places (`arcade/mod.rs` `ArcadeData::read`).
const COLOR_LETTERS: u32 = 0x8009_1318; // u8 x 64, the executable
const ARCADE_EVENTS: u32 = 0x8002_729C; // 4 rows x 4 string pointers, ovl2
const ARCADE_LEVEL_FLAGS: u32 = 0x8002_72DC; // u8 x 4, ovl2
const ARCADE_CLASS_COUNTS: u32 = 0x8005_19A0; // s16 x 7, ovl2
const ARCADE_CLASS_CODES: u32 = 0x8005_1F14; // 7 pointers to string pointer lists, ovl2
const ARCADE_TIME_TRIAL: u32 = 0x8002_67B0; // NUL-ended event ID, ovl2
/// The Arcade overlay (GT2.OVL member 2, run at 0x80010000).
const ARCADE_OVERLAY: usize = 2;

/// The tables GT2's opponent pick and Arcade's builders read (version 4).
pub fn pick_tables(disc: &dyn DiscFiles) -> Result<PickTables, Error> {
    let (_, exe_file, build) = program::read(disc)?;
    let exe = executable(&exe_file);
    let ovl_bytes = overlay(&file(disc, OVL)?, ARCADE_OVERLAY)?;
    let ovl = Image {
        name: "GT2.OVL arcade overlay",
        bytes: &ovl_bytes,
        base: OVERLAY_BASE,
    };
    let mut arcade_events = Vec::new();
    for row in 0..4 {
        let mut r = Vec::new();
        for class in 0..4 {
            r.push(ovl.cstr(ovl.u32(build.overlay(ARCADE_OVERLAY, ARCADE_EVENTS) + 16 * row + 4 * class)?)?);
        }
        arcade_events.push(r);
    }
    let mut arcade_classes = Vec::new();
    for list in 0..7 {
        let n = (ovl.u16(build.overlay(ARCADE_OVERLAY, ARCADE_CLASS_COUNTS) + 2 * list)? as i16).max(0) as u32;
        let codes = ovl.u32(build.overlay(ARCADE_OVERLAY, ARCADE_CLASS_CODES) + 4 * list)?;
        let mut v = Vec::new();
        for i in 0..n {
            v.push(ovl.cstr(ovl.u32(codes + 4 * i)?)?);
        }
        arcade_classes.push(v);
    }
    Ok(PickTables {
        color_letters: exe.at(build.exe(COLOR_LETTERS), 64)?.to_vec(),
        arcade_events,
        arcade_level_flags: ovl.at(build.overlay(ARCADE_OVERLAY, ARCADE_LEVEL_FLAGS), 4)?.to_vec(),
        arcade_classes,
        time_trial_event: ovl.cstr(build.overlay(ARCADE_OVERLAY, ARCADE_TIME_TRIAL))?,
    })
}

// Arcade's course lists: 32-byte entries (`EventArcadeCourse`: the stem's and the name's string pointers, the info
// block's pointer) up to one with no name. An info block's first and third halfwords are the lengths shown.
const ARCADE_ROAD: u32 = 0x8005_0730;
const ARCADE_DIRT: u32 = 0x8005_12B0;
/// More courses than GT2 has: a list this long is no list.
const MAX_ARCADE_COURSES: u32 = 64;

/// Arcade Mode's courses in its order, the road list then the dirt list (version 5).
pub fn arcade_courses(disc: &dyn DiscFiles) -> Result<Vec<ArcadeCourse>, Error> {
    let (_, _, build) = program::read(disc)?;
    let bytes = overlay(&file(disc, OVL)?, ARCADE_OVERLAY)?;
    let ovl = Image { name: "GT2.OVL arcade overlay", bytes: &bytes, base: OVERLAY_BASE };
    let mut v = Vec::new();
    for (list, dirt) in [(build.overlay(ARCADE_OVERLAY, ARCADE_ROAD), false), (build.overlay(ARCADE_OVERLAY, ARCADE_DIRT), true)] {
        let mut k = 0;
        while ovl.u32(list + 32 * k + 4)? != 0 {
            if k == MAX_ARCADE_COURSES {
                return Err(Error(format!("{}: the course list at {list:#010x} has no end", ovl.name)));
            }
            let info = ovl.u32(list + 32 * k + 8)?;
            v.push(ArcadeCourse {
                id: crate::course::id(&ovl.cstr(ovl.u32(list + 32 * k)?)?),
                dirt,
                length_m: ovl.u16(info)?,
                straight_m: ovl.u16(info + 4)?,
            });
            k += 1;
        }
    }
    Ok(v)
}

/// The Arcade database (`usa_arcade_data.dat`, inflated) as stored.
pub const ARCADE_DB: &str = "carparam/usa_arcade_data.dat";
/// The US car list with colors and region flags.
pub const CARINFO: &str = ".carinfoa";

/// The Arcade database's part rows (blocks 0 to 29; block 30 holds its events, so the car table stays empty) and
/// every car's colors and region flags (`.carinfoa`: `CAR\0`, u16 count, {u32 id, u32 packed} per car, packed =
/// data offset bits 0-17, colors - 1 bits 18-22, region bits 23-26; per car colors x u16 swatch then colors x u8
/// letter). Returns both and the files read.
pub fn car_extras(disc: &dyn DiscFiles) -> Result<(ovol::models::records::gt2_rows::CarRows, Vec<CarColors>, Vec<String>), Error> {
    let d = disc
        .file(&format!("{ARCADE_DB}.gz"))
        .or_else(|| disc.file(ARCADE_DB))
        .ok_or_else(|| Error(format!("{ARCADE_DB}: not in this image")))?;
    let d = crate::gz::maybe_gunzip(d).map_err(|e| Error(format!("{ARCADE_DB}: {}", e.0)))?;
    let blocks = crate::rows::gtdt(&d).map_err(|e| Error(format!("{ARCADE_DB}: {}", e.0)))?;
    if blocks.len() < 30 {
        return Err(Error(format!("{ARCADE_DB}: {} blocks, 30 part blocks expected", blocks.len())));
    }
    let mut parts: Vec<&[u8]> = blocks[..30].to_vec();
    parts.push(&[]);
    let rows = classic_rows::car_rows(&parts).map_err(|e| Error(format!("{ARCADE_DB}: {}", e.0)))?;
    let c = file(disc, CARINFO)?;
    if c.get(..3) != Some(b"CAR".as_slice()) || c.len() < 8 {
        return Err(Error(format!("{CARINFO}: not a CAR file")));
    }
    let le32 = |o: usize| -> Result<u32, Error> {
        c.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| Error(format!("{CARINFO}: short at {o:#x}")))
    };
    let count = usize::from(u16::from_le_bytes([c[4], c[5]]));
    let mut colors = Vec::with_capacity(count);
    for i in 0..count {
        let car = le32(8 + 8 * i)?;
        let packed = le32(12 + 8 * i)?;
        let at = (packed & 0x3_FFFF) as usize;
        let n = ((packed >> 18) & 31) as usize + 1;
        let sw = c
            .get(at..at + 2 * n)
            .ok_or_else(|| Error(format!("{CARINFO}: car {car:#x}: colors past the end")))?;
        let letters = c
            .get(at + 2 * n..at + 3 * n)
            .ok_or_else(|| Error(format!("{CARINFO}: car {car:#x}: letters past the end")))?;
        colors.push(CarColors {
            car,
            hidden: ((packed >> 23) & 15) as u8,
            letters: letters.to_vec(),
            swatches: sw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect(),
        });
    }
    colors.sort_by_key(|c| c.car);
    Ok((rows, colors, vec![ARCADE_DB.to_string(), CARINFO.to_string()]))
}

/// The license demo files' name parts in GT2's license record order: S, IA, IB, IC, A, B.
const DEMO_LICENCES: [&str; 6] = ["lis", "lia", "lib", "lic", "lja", "ljb"];
/// Tests per license.
const DEMO_TESTS: usize = 10;

/// The license demo files in test order (`license/a_lis00.lgf` .. `license/a_ljb09.lgf`, as inflated; the volume
/// stores each gzipped, with `.gz` added). The `a_` set is the one the earlier port plays (gt2-game `demo::file_name`).
pub fn demo_files() -> Vec<String> {
    DEMO_LICENCES
        .iter()
        .flat_map(|l| (0..DEMO_TESTS).map(move |t| format!("license/a_{l}{t:02}.lgf")))
        .collect()
}

// Places in a demo file (layout `ProgLicenceDemo`; the file is GT2's save area from +0xBF7C).
/// The stored result byte (`res_state`).
const DEMO_RESULT: usize = 0x590;
/// The stored time, ms (`res_time`).
const DEMO_TIME: usize = 0x594;
/// The input stream object (`b0_ticks`: ticks recorded, then the rest of its 25-byte header).
const DEMO_STREAM: usize = 0x728;
/// The stream object's header size; the run-length data follows it (`b0_data`).
const DEMO_STREAM_HEADER: usize = 25;
/// The player's race spec (`b1_spec`, car block 1 + 252).
const DEMO_SPEC: usize = 0x4C40;

fn le32(b: &[u8], o: usize) -> Result<u32, Error> {
    b.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| Error(format!("demo: short file ({} bytes)", b.len())))
}

/// One license demo file (inflated), typed.
pub fn licence_demo(file: &str, b: &[u8]) -> Result<LicenceDemo, Error> {
    let short = || Error(format!("{file}: {} bytes, too short for a license demo", b.len()));
    let spec = b.get(DEMO_SPEC..DEMO_SPEC + RaceSpec::SIZE).ok_or_else(short)?;
    let data = b.get(DEMO_STREAM + DEMO_STREAM_HEADER..).ok_or_else(short)?;
    let head = b.get(..0x5C + 0x90).ok_or_else(short)?;
    let ticks = le32(b, DEMO_STREAM)?;
    let id = &head[0x10..0x20];
    Ok(LicenceDemo {
        file: file.to_string(),
        options: [head[0], head[1], head[2], head[3], head[4], head[5], head[6], head[7]],
        race_kind: head[0xA],
        licence: head[0xB],
        test: head[0xC],
        standing_start: head[0xD] != 0,
        event_id: id.iter().take_while(|&&c| c != 0).map(|&c| char::from(c)).collect(),
        course_key: le32(b, 0x40)?,
        car: le32(b, 0x5C)?,
        transmission: head[0x5C + 0x8F],
        stored_result: *b.get(DEMO_RESULT).ok_or_else(short)?,
        stored_ms: le32(b, DEMO_TIME)?,
        ticks,
        inputs: demo_inputs(data, ticks).map_err(|e| Error(format!("{file}: {}", e.0)))?,
        spec: RaceSpec::read(spec)?,
    })
}

/// The GT Mode menu overlay (GT2.OVL member 4, run at 0x80010000).
const MENU_OVERLAY: usize = 4;
/// Its rally events' ghost files: {id address, volume slot} rows, ended by 0.
const RALLY_GHOSTS: u32 = 0x8005_1100;
/// The executable's volume slots' file names (addresses).
const SLOT_PATHS: u32 = 0x8009_0ED0;
/// The most rows read from [`RALLY_GHOSTS`].
const MAX_RALLIES: u32 = 64;

/// Each rally event's ghost file: (event ID, file in GT2's volume), in the table's order.
pub fn rally_files(disc: &dyn DiscFiles) -> Result<Vec<(String, String)>, Error> {
    let (_, exe_file, build) = program::read(disc)?;
    let exe = executable(&exe_file);
    let ovl_bytes = overlay(&file(disc, OVL)?, MENU_OVERLAY)?;
    let ovl = Image {
        name: "GT2.OVL menu overlay",
        bytes: &ovl_bytes,
        base: OVERLAY_BASE,
    };
    let mut out = Vec::new();
    for k in 0..MAX_RALLIES {
        let id = ovl.u32(build.overlay(MENU_OVERLAY, RALLY_GHOSTS) + 8 * k)?;
        if id == 0 {
            break;
        }
        let slot = ovl.u32(build.overlay(MENU_OVERLAY, RALLY_GHOSTS) + 8 * k + 4)?;
        let path = exe.cstr(exe.u32(build.exe(SLOT_PATHS) + 4 * slot)?)?;
        out.push((ovl.cstr(id)?, path.trim_start_matches('/').to_string()));
    }
    Ok(out)
}

/// A demo's input stream as GT2's playback reads it, `ticks` calls on a stream set up for playback: each call takes
/// one record and the call that brings "ticks left" to 0 ends the stream and yields none. An entry: a flag byte
/// (bits 3 to 6: which of the four values follow; bit 7: a run length follows; bits 0 to 2: the run's low three
/// bits), the changed values, the run's high bits as a big-endian varint (`0xxxxxxx`, `10xxxxxx x`, `110xxxxx x x`,
/// `1110xxxx x x x`); the values hold for the run's further ticks.
pub fn demo_inputs(data: &[u8], ticks: u32) -> Result<Vec<PadInput>, Error> {
    let mut out = Vec::new();
    let mut cur = [0u8; 4];
    let mut run: i64 = -1;
    let mut pos = 0usize;
    let mut next = || -> Result<u8, Error> {
        let v = *data
            .get(pos)
            .ok_or_else(|| Error("demo: stream data ends early".into()))?;
        pos += 1;
        Ok(v)
    };
    for _ in 1..ticks {
        if run > 0 {
            run -= 1;
        } else {
            let f = next()?;
            for (k, bit) in [8u8, 16, 32, 64].into_iter().enumerate() {
                if f & bit != 0 {
                    cur[k] = next()?;
                }
            }
            let mut n: i64 = 0;
            if f & 0x80 != 0 {
                n = i64::from(next()?);
                if n & 0x80 != 0 {
                    n = ((n & 0x7F) << 8) | i64::from(next()?);
                    if n & 0x4000 != 0 {
                        n = ((n & 0x3FFF) << 8) | i64::from(next()?);
                        if n & 0x20_0000 != 0 {
                            n = ((n & 0x1F_FFFF) << 8) | i64::from(next()?);
                        }
                    }
                }
                n <<= 3;
            }
            run = n | i64::from(f & 7);
        }
        out.push(PadInput {
            flags: cur[0],
            buttons: cur[1],
            steer: cur[2],
            throttle_step: cur[3] & 15,
            brake_step: cur[3] >> 4,
        });
    }
    Ok(out)
}

/// The `gt2-rally-ghosts` record from the disc's rally ghosts ([`rally_files`]): for each rally event the developer's
/// run the player races, in the same RAM image as a license demo. `event_id` is the event the file is raced in.
pub fn rally_record(disc: &dyn DiscFiles) -> Result<Gt2Classic, Error> {
    let demos = rally_files(disc)?
        .into_iter()
        .map(|(event, f)| {
            let d = disc.file(&f).ok_or_else(|| Error(format!("{f}: not in this image")))?;
            let d = crate::gz::maybe_gunzip(d).map_err(|e| Error(format!("{f}: {}", e.0)))?;
            Ok(LicenceDemo { event_id: event, ..licence_demo(&f, &d)? })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(Gt2Classic {
        id: RALLY_ID.to_string(),
        demos: Some(demos),
        ..empty_record()
    })
}

/// The `gt2-classic-demos` record from the disc's license demos ([`demo_files`], each read gzipped and inflated).
pub fn demos_record(disc: &dyn DiscFiles) -> Result<Gt2Classic, Error> {
    let demos = demo_files()
        .iter()
        .map(|f| {
            let gz = format!("{f}.gz");
            let d = disc
                .file(&gz)
                .or_else(|| disc.file(f))
                .ok_or_else(|| Error(format!("{f}: not in this image")))?;
            let d = crate::gz::maybe_gunzip(d).map_err(|e| Error(format!("{f}: {}", e.0)))?;
            licence_demo(f, &d)
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(Gt2Classic {
        id: DEMOS_ID.to_string(),
        demos: Some(demos),
        ..empty_record()
    })
}

/// A record with no part.
fn empty_record() -> Gt2Classic {
    Gt2Classic {
        id: String::new(),
        tables: None,
        course: None,
        cars: None,
        demos: None,
        events: None,
        models: None,
        opponents: None,
        picks: None,
        arcade_parts: None,
        car_colors: None,
        arcade_courses: None,
    }
}
