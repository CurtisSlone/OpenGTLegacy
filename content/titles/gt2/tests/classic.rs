//! The G1 gate: GT2's classic race data as the installer builds it (`title_gt2::classic`), against
//! the earlier port's own output on the same disc. The earlier port's side is `tools/legacy-ref` (not a workspace
//! member): it writes `{:#?}` of the earlier port's `RaceTables::read` (`tables.txt`) and of the earlier port's typed
//! `Course` from each `.tro` with its `.crsinfo` flags (`courses/<stem>.txt`, the type the typed-state hash's
//! `race.static` section prints), and the SHA-256 of every file it read (`inputs.tsv`). For Gt2Classic version 2 it
//! also writes the GT mode car database as typed, written back (`cardb/block_NN.bin`), the car
//! table's `CarModel` values and every part row's `Part` header (`cardb/cars.tsv`, `cardb/headers.tsv`), and each
//! license demo as parsed (`demos/<stem>.txt`, its spec as bytes by the reference's spec
//! codec in `demos/<stem>.spec`, the bytes that codec covers in `demos/spec_mask.bin`).
//!
//! The mapping below is the only place that knows the earlier port's names: the game's records are written out in the
//! earlier port's shapes (its type and field names, its raw seed block rebuilt from the game's named fields) and the
//! texts must be equal.
//!
//! `cargo test -p title-gt2 --test classic -- --ignored --nocapture`. `GT2_DISC` (the disc image), `GT2_CLASSIC_REF`
//! (legacy-ref's output, default `~/.cache/gt-legacy/g1/legacy-ref`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{decode_blocks, encode_blocks};
use ovol::format::sha256;
use title_disc::image::Image;
use ovol::models::records::gt2_classic::{self as ours, Gt2Classic};
use ovol::models::records::gt2_rows as rows;
use title_gt2::classic;
use title_gt2::classic_rows::{self, Row};
use title_gt2::course;
use title_gt2::course::names::CrsTable;
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

fn ref_dir() -> PathBuf {
    std::env::var_os("GT2_CLASSIC_REF")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/g1/legacy-ref"))
}

/// The earlier port's shapes, as its `Debug` prints them (its gt2-game `tables.rs`, gt2-world `classic`,
/// `physics/spec_expand.rs`, `ai/lines.rs`, `camera/tables.rs`, `course.rs`).
#[allow(dead_code)]
mod legacy {
    #[derive(Debug)]
    pub struct RaceTables {
        pub classic: ClassicTables,
        pub overlay: OverlayTables,
        pub seed_block: Vec<u8>,
        pub line_fallback: LineFallback,
        pub pedal_steps: [i16; 16],
        pub analog_curve: Vec<(i16, i16)>,
        pub camera_lag: [[i32; 2]; 2],
        pub smoke_fade: [i16; 16],
        pub one_make_course: String,
        pub xa_tracks: Vec<(u32, u32)>,
        pub camera: CameraTables,
    }
    #[derive(Debug)]
    pub struct ClassicTables {
        pub sine: Vec<i16>,
        pub atan: Vec<i16>,
        pub atan_mirror: [i8; 8],
        pub atan_base: [i16; 8],
    }
    #[derive(Debug)]
    pub struct OverlayTables {
        pub spring_map: [u8; 2],
        pub lsd_letters: [i8; 8],
        pub gear_fill: [[u8; 6]; 8],
    }
    #[derive(Debug)]
    pub struct LineFallback(pub [[i8; 5]; 7]);
    #[derive(Debug)]
    pub struct ChaseOffset {
        pub up: i32,
        pub back: i32,
    }
    #[derive(Debug)]
    pub struct OnboardRow {
        pub offset: [i32; 3],
        pub turn: [i16; 3],
        pub tilt: [i16; 3],
    }
    #[derive(Debug)]
    pub struct CameraTables {
        pub asin: Vec<i16>,
        pub asin_cos: Vec<i16>,
        pub chase: [ChaseOffset; 2],
        pub split_chase: [ChaseOffset; 2],
        pub fov_h: [u16; 3],
        pub onboard: [OnboardRow; 13],
        pub track_view: Option<()>,
    }
    #[derive(Debug)]
    pub struct Course {
        pub length: i32,
        pub sections: Vec<CourseSection>,
        pub splits: Vec<i32>,
        pub grid_heading: i32,
        pub grid_slots: Vec<[i32; 3]>,
        pub ai_lines: [Option<Vec<AiNodeDef>>; 7],
        pub dirt: bool,
        pub point_to_point: bool,
    }
    #[derive(Debug)]
    pub struct CourseSection {
        pub prev: u16,
        pub next: u16,
        pub distance: i32,
        pub fa: i16,
        pub fb: i16,
        pub plane_point: [i32; 3],
        pub plane_normal: [i16; 3],
        pub centre: [i32; 3],
        pub vertices: Vec<CourseVertex>,
        pub faces: Vec<RoadFace>,
        pub grid: FaceGrid,
        pub walls: Vec<Wall>,
    }
    #[derive(Debug)]
    pub struct CourseVertex {
        pub x: i16,
        pub z: i16,
        pub y: i16,
    }
    #[derive(Debug)]
    pub struct RoadFace {
        pub v: [u16; 4],
        pub quad: bool,
        pub surface: u8,
        pub shade: u8,
        pub zone: u8,
    }
    #[derive(Debug)]
    pub struct FaceGrid {
        pub origin: [i16; 2],
        pub shift: [i16; 2],
        pub cells: Vec<Vec<u32>>,
    }
    #[derive(Debug)]
    pub struct Wall {
        pub a: u16,
        pub b: u16,
        pub normal: [i16; 2],
    }
    #[derive(Debug)]
    pub struct AiNodeDef {
        pub kind: i32,
        pub x: i32,
        pub z: i32,
        pub radius: i32,
        pub heading: i32,
    }
}

/// The game's seed block back to the earlier port's 200 raw bytes.
fn seed_bytes(s: &ours::SeedBlock) -> Vec<u8> {
    let mut b = vec![s.air_factor_tenths, s.slipstream_floor_tenths];
    b.extend(s.wall_speed_loss_tarmac);
    b.extend(s.wall_speed_loss_dirt);
    b.extend(s.unread_a);
    b.push(s.rolling_curve_points);
    for a in [
        s.rolling_curve_speed,
        s.rolling_curve_factor,
        s.bump_amplitude,
        s.rolling_resistance,
        s.bump_frequency,
        s.off_road,
    ] {
        b.extend(a);
    }
    for r in &s.ai_rows {
        b.extend([
            r.brake_margin,
            r.corner_gain_pct,
            r.corner_offset_kmh,
            r.steering_gain_pct,
            r.over_limit_throttle_cut_pct,
            r.over_limit_brake_add_pct,
            r.lookahead_full_speed_kmh,
            r.lookahead_min_m,
            r.lookahead_max_m,
            r.asc_gain_pct,
            r.asc_threshold_pct,
            r.tcs_slope_tenths,
            r.tcs_knee_pct,
            r.tcs_gain_tenths,
            r.grip_mix_pct,
            r.unread,
        ]);
    }
    let e = &s.effects;
    b.extend([
        e.squeal_side_gain,
        e.squeal_side_cap,
        e.squeal_spin_gain,
        e.squeal_lock_gain,
        e.squeal_slip_cap,
        e.squeal_slip_base,
        e.squeal_cap,
        e.squeal_floor,
        e.squeal_bump_gain,
    ]);
    b.extend(e.unread_a);
    for p in [
        e.smoke_angle_gain,
        e.smoke_angle_cap,
        e.smoke_spin_gain,
        e.smoke_lock_gain,
        e.smoke_slip_cap,
        e.smoke_slip_base,
        e.smoke_cap,
        e.smoke_floor,
        e.smoke_pulse,
    ] {
        b.extend(p);
    }
    b.extend([e.smoke_bump_gain, e.smoke_bump_cap]);
    b.extend(e.unread_b);
    let r = &s.pedal_ramps;
    b.extend([
        r.throttle_up,
        r.throttle_down,
        r.brake_up,
        r.brake_down,
        r.handbrake_up,
        r.handbrake_down,
    ]);
    b.extend(s.unread_b);
    b.extend([s.steering.spring, s.steering.damping_tenths, s.steering.centering]);
    b
}

fn legacy_tables(t: &ours::RaceTables) -> legacy::RaceTables {
    let off = |o: &ours::ChaseOffset| legacy::ChaseOffset { up: o.up, back: o.back };
    legacy::RaceTables {
        classic: legacy::ClassicTables {
            sine: t.sine.clone(),
            atan: t.atan.clone(),
            atan_mirror: t.atan_mirror,
            atan_base: t.atan_base,
        },
        overlay: legacy::OverlayTables {
            spring_map: t.spring_range,
            lsd_letters: t.lsd_letters,
            gear_fill: t.gear_fill,
        },
        seed_block: seed_bytes(&t.seed),
        line_fallback: legacy::LineFallback(t.line_fallback),
        pedal_steps: t.pedal_steps,
        analog_curve: t.analog_curve.iter().map(|p| (p.x, p.y)).collect(),
        camera_lag: t.camera_lag,
        smoke_fade: t.smoke_fade,
        one_make_course: t.one_make_course.clone(),
        xa_tracks: t.xa_tracks.iter().map(|x| (x.start_sector, x.end_sector)).collect(),
        camera: legacy::CameraTables {
            asin: t.asin.clone(),
            asin_cos: t.asin_cos.clone(),
            chase: [off(&t.chase[0]), off(&t.chase[1])],
            split_chase: [off(&t.split_chase[0]), off(&t.split_chase[1])],
            fov_h: t.fov_h,
            onboard: t.onboard.map(|o| legacy::OnboardRow {
                offset: o.offset,
                turn: o.turn,
                tilt: o.tilt,
            }),
            track_view: None,
        },
    }
}

fn legacy_course(c: &ours::ClassicCourse) -> legacy::Course {
    legacy::Course {
        length: c.length,
        sections: c
            .sections
            .iter()
            .map(|s| legacy::CourseSection {
                prev: s.prev,
                next: s.next,
                distance: s.distance,
                fa: s.fa,
                fb: s.fb,
                plane_point: s.plane_point,
                plane_normal: s.plane_normal,
                centre: s.center,
                vertices: s
                    .vertices
                    .iter()
                    .map(|v| legacy::CourseVertex { x: v.x, z: v.z, y: v.y })
                    .collect(),
                faces: s
                    .faces
                    .iter()
                    .map(|f| legacy::RoadFace {
                        v: f.v,
                        quad: f.quad,
                        surface: f.surface,
                        shade: f.shade,
                        zone: f.zone,
                    })
                    .collect(),
                grid: legacy::FaceGrid {
                    origin: s.grid.origin,
                    shift: s.grid.shift,
                    cells: s.grid.cells.clone(),
                },
                walls: s
                    .walls
                    .iter()
                    .map(|w| legacy::Wall {
                        a: w.a,
                        b: w.b,
                        normal: w.normal,
                    })
                    .collect(),
            })
            .collect(),
        splits: c.splits.clone(),
        grid_heading: c.grid_heading,
        grid_slots: c.grid_slots.clone(),
        ai_lines: c.ai_lines.clone().map(|l| {
            l.map(|n| {
                n.iter()
                    .map(|n| legacy::AiNodeDef {
                        kind: n.kind,
                        x: n.x,
                        z: n.z,
                        radius: n.radius,
                        heading: n.heading,
                    })
                    .collect()
            })
        }),
        dirt: c.dirt,
        point_to_point: c.point_to_point,
    }
}

/// The record through the codec and back, equal; and its bytes.
fn round_trip(r: &Gt2Classic) -> Vec<u8> {
    let b = encode_blocks(r).expect("encode");
    let back: Gt2Classic = decode_blocks(&b, &r.id).expect("decode");
    assert!(back == *r, "{}: codec round trip", r.id);
    b
}

/// The first differing line of two texts.
fn first_diff(a: &str, b: &str) -> String {
    let n = a.lines().zip(b.lines()).take_while(|(x, y)| x == y).count();
    format!("line {}: got {:?} want {:?}", n + 1, a.lines().nth(n), b.lines().nth(n))
}

#[test]
#[ignore = "needs a GT2 disc image and legacy-ref's output"]
fn classic_data_equals_legacy() {
    let refs = ref_dir();
    let Ok(inputs) = std::fs::read_to_string(refs.join("inputs.tsv")) else {
        eprintln!(
            "skipped: no legacy reference at {} (run tools/legacy-ref)",
            refs.display()
        );
        return;
    };
    let inputs: BTreeMap<&str, &str> = inputs.lines().filter_map(|l| l.split_once('\t')).collect();
    let img = Image::open(&disc_path()).expect("disc image");
    let disc = Gt2Disc::open(&img).expect("GT2.VOL");
    let hex = |b: &[u8]| sha256(b).iter().map(|x| format!("{x:02x}")).collect::<String>();
    let same_input = |name: &str, b: &[u8]| {
        assert_eq!(
            inputs.get(name).copied(),
            Some(hex(b).as_str()),
            "{name}: legacy read other bytes"
        );
    };

    // the tables
    for f in &classic::inputs(&disc).expect("the program's name") {
        use title_disc::disc::DiscFiles;
        same_input(f, &disc.file(f).expect("program file"));
    }
    let rec = classic::tables_record(&disc).expect("tables");
    let bytes = round_trip(&rec);
    assert_eq!(
        bytes,
        round_trip(&classic::tables_record(&disc).expect("tables")),
        "tables: twice the same bytes"
    );
    let t = rec.tables.as_ref().expect("tables part");
    let ours = format!("{:#?}\n", legacy_tables(t));
    let want = std::fs::read_to_string(refs.join("tables.txt")).expect("tables.txt");
    assert!(
        ours == want,
        "tables differ from legacy RaceTables::read: {}",
        first_diff(&ours, &want)
    );
    println!(
        "tables: equal to legacy RaceTables::read ({} lines; sine {}, atan {}, asin {}, asin_cos {}, {} XA tracks, {} curve points)",
        want.lines().count(),
        t.sine.len(),
        t.atan.len(),
        t.asin.len(),
        t.asin_cos.len(),
        t.xa_tracks.len(),
        t.analog_curve.len()
    );

    // the courses
    {
        use title_disc::disc::DiscFiles;
        let path = disc
            .paths()
            .into_iter()
            .find(|p| p.ends_with(".crsinfo"))
            .expect(".crsinfo");
        same_input(".crsinfo", &disc.file(&path).expect(".crsinfo"));
    }
    let table = CrsTable::read(&disc).expect(".crsinfo");
    let (mut equal, mut sections, mut faces) = (0usize, 0usize, 0usize);
    let mut bad = Vec::new();
    let stems = course::stems(&disc);
    for stem in &stems {
        let tro_bytes = course::file(&disc, stem, "tro").expect("tro");
        same_input(&format!("crsobj/{stem}.tro"), &tro_bytes);
        let tro = course::tro::Tro::parse(&tro_bytes).expect("tro parses");
        let rec = classic::course_record(&table, stem, &course::id(stem), &tro)
            .expect("classic block")
            .expect("a .crsinfo row");
        round_trip(&rec);
        let c = rec.course.as_ref().expect("course part");
        let ours = format!("{:#?}\n", legacy_course(c));
        let want = std::fs::read_to_string(refs.join("courses").join(format!("{stem}.txt"))).expect("reference");
        if ours == want {
            equal += 1;
            sections += c.sections.len();
            faces += c.sections.iter().map(|s| s.faces.len()).sum::<usize>();
        } else {
            bad.push(format!("{stem}: {}", first_diff(&ours, &want)));
        }
    }
    println!(
        "courses: {equal} of {} equal to legacy's typed Course ({sections} sections, {faces} road faces)",
        stems.len()
    );
    assert!(bad.is_empty(), "{} courses differ:\n{}", bad.len(), bad.join("\n"));
    let refs_n = std::fs::read_dir(refs.join("courses")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(refs_n, stems.len(), "legacy wrote another number of courses");

    cars_equal_legacy(&disc, &refs, &same_input);
    demos_equal_legacy(&disc, &refs, &same_input);
    events_equal_legacy(&disc, &refs, &same_input);
    models_equal_legacy(&disc, &refs);
}

/// The game's typed rules back to the 64 bytes.
fn rules_bytes(r: &ours::EventRules) -> Vec<u8> {
    let mut e = vec![r.start_speed_kmh, r.laps, r.test_kind, r.licence_required];
    e.extend((0..4).map(|c| r.ai_grip[c][0]));
    e.extend((0..4).map(|c| r.ai_grip[c][1]));
    e.extend(r.ai_throttle_cap);
    e.extend(r.ai_brake_margin);
    e.extend(r.rubber_band);
    e.extend(r.tire_wear);
    e.extend(r.stop_box);
    e.extend(r.spare);
    e.extend(r.licence_targets.iter().flatten());
    e.extend([r.near_miss_limit, r.rally, r.eligible_list, r.drivetrain]);
    e.extend(r.prizes_hundreds.iter().flat_map(|p| p.to_le_bytes()));
    e
}

/// The event records: each as the earlier port's `Event` holds it (GT Mode's `EventDatabase`, the license database's
/// records and its typed tests' license and number, Arcade's `ArcadeData`), the rules byte for byte.
fn events_equal_legacy(disc: &Gt2Disc, refs: &std::path::Path, same_input: &dyn Fn(&str, &[u8])) {
    use title_disc::disc::DiscFiles;
    for (_, f, _) in classic::EVENT_FILES {
        let gz = disc.file(&format!("{f}.gz")).expect("event database");
        same_input(f, &title_gt2::gz::maybe_gunzip(gz).expect("inflates"));
    }
    let (rec, _) = classic::events_record(disc).expect("events");
    assert_eq!(
        round_trip(&rec),
        round_trip(&classic::events_record(disc).expect("events").0)
    );
    let events = rec.events.as_ref().expect("events part");
    let mut ours = String::new();
    for e in events {
        let words: Vec<u32> = e.cars.iter().map(|c| c.entry | u32::from(c.color_spec) << 26).collect();
        let prizes: Vec<u32> = e.prize_cars.iter().copied().filter(|&c| c != 0).collect();
        let licence = e.licence.map(|l| (usize::from(l.licence), l.test));
        let rules: String = rules_bytes(&e.rules).iter().map(|b| format!("{b:02x}")).collect();
        ours += &format!(
            "{:?}\t{}\t{licence:?}\t{}\t{}\t{words:?}\t{rules}\t{prizes:?}\t{}\t{}\t{}\t{}\n",
            e.source,
            e.event_id,
            e.course,
            e.board_set,
            e.power_limit_ps,
            u32::from(e.championship_bonus_hundreds) * 100,
            e.car_kind,
            e.modification
        );
    }
    let want = std::fs::read_to_string(refs.join("events.tsv")).expect("events.tsv");
    assert!(
        ours == want,
        "event records differ from legacy's: {}",
        first_diff(&ours, &want)
    );
    let n = |s: ours::EventSource| events.iter().filter(|e| e.source == s).count();
    println!(
        "event records: {} equal to legacy's Event ({} GT Mode, {} license tests with legacy's license and number, {} Arcade; rules byte for byte)",
        events.len(),
        n(ours::EventSource::GtMode),
        n(ours::EventSource::Licence),
        n(ours::EventSource::Arcade)
    );
}

/// The car models' box facts: each equal to the earlier port's `ModelBox::parse` of the car's `.cdo`.
fn models_equal_legacy(disc: &Gt2Disc, refs: &std::path::Path) {
    let (models, files) = classic::car_models(disc).expect("car models");
    let mut ours = String::new();
    for (m, f) in models.iter().zip(&files) {
        let _ = f;
        let code = title_gt2::rows::car_code(m.car);
        let code = code.trim_end_matches('-');
        ours += &format!(
            "{}\t{code}\tModelBox {{ x: {:?}, z: {:?}, scale: {}, wheel_x: {:?}, wheel_z: {:?} }}\n",
            m.car, m.x, m.z, m.scale, m.wheel_x, m.wheel_z
        );
    }
    let want = std::fs::read_to_string(refs.join("models.tsv")).expect("models.tsv");
    assert!(
        ours == want,
        "car models differ from legacy's ModelBox: {}",
        first_diff(&ours, &want)
    );
    println!("car models: {} equal to legacy's ModelBox::parse", models.len());
}

/// The DbCar fields of the earlier port's 27 stock part slots in `PartKind` order, with their offsets
/// (which legacy-ref writes to `cardb/slots.txt`).
fn stock(c: &rows::DbCar) -> [(u16, usize); 27] {
    [
        (c.part_brake, 4),
        (c.part_brake_controller, 6),
        (c.part_steer, 8),
        (c.part_chassis, 10),
        (c.part_engine, 16),
        (c.part_drivetrain, 30),
        (c.part_gear, 40),
        (c.part_suspension, 42),
        (c.part_lsd, 38),
        (c.part_tires_front, 48),
        (c.part_tires_rear, 50),
        (c.part_lightweight, 12),
        (c.part_racing_modify, 14),
        (c.part_port_polish, 18),
        (c.part_engine_balance, 20),
        (c.part_displacement, 22),
        (c.part_computer, 24),
        (c.part_na_tune, 26),
        (c.part_turbo_kit, 28),
        (c.part_flywheel, 32),
        (c.part_clutch, 34),
        (c.part_propeller_shaft, 36),
        (c.part_muffler, 46),
        (c.part_intercooler, 44),
        (c.part_asc, 52),
        (c.part_tcs, 54),
        (c.part_wheel, 56),
    ]
}

/// Every part row's header: (block, index, car, price, price low byte set).
fn headers(r: &rows::CarRows) -> String {
    let mut out = String::new();
    let mut put = |k: usize, i: usize, car: u32, price: u32| {
        out += &format!("{k}\t{i}\t{car}\t{price}\t{}\n", price & 0xFF != 0);
    };
    macro_rules! car_price {
        ($($k:literal $f:ident),*) => {$(
            for (i, x) in r.$f.iter().enumerate() { put($k, i, x.owner, x.price); }
        )*};
    }
    macro_rules! car_only {
        ($($k:literal $f:ident),*) => {$(
            for (i, x) in r.$f.iter().enumerate() { put($k, i, x.owner, 0); }
        )*};
    }
    macro_rules! none {
        ($($k:literal $f:ident),*) => {$(
            for i in 0..r.$f.len() { put($k, i, 0, 0); }
        )*};
    }
    car_price!(0 brake, 1 brake_controller, 2 steer);
    car_only!(3 chassis);
    car_price!(4 lightweight, 5 racing_modify);
    car_only!(6 engine);
    car_price!(7 port_polish, 8 engine_balance, 9 displacement, 10 computer, 11 na_tune, 12 turbo_kit);
    car_only!(13 drivetrain);
    car_price!(14 flywheel, 15 clutch, 16 propeller_shaft, 17 gear, 18 suspension, 19 intercooler, 20 muffler);
    car_price!(21 lsd, 22 tires_front);
    car_only!(23 tires_rear);
    none!(24 tire_size, 25 tire_compound, 26 tire_force_vol);
    car_price!(27 asc, 28 tcs);
    none!(29 wheel);
    out
}

/// The car rows: written back, byte-equal to the earlier port's typed rows written back by the earlier port's own
/// writer (both readers lossless, so the same values), and the car table's and part headers' values equal to the
/// earlier port's.
fn cars_equal_legacy(disc: &Gt2Disc, refs: &std::path::Path, same_input: &dyn Fn(&str, &[u8])) {
    use title_disc::disc::DiscFiles;
    let gz = disc.file(title_gt2::rows::CARDB).expect("car database");
    let db = title_gt2::gz::maybe_gunzip(gz).expect("inflates");
    same_input("carparam/usa_gtmode_data.dat", &db);
    let (models, _) = classic::car_models(disc).expect("car models");
    let rec = classic::cars_record(&db, models).expect("car rows");
    round_trip(&rec);
    let r = rec.cars.as_ref().expect("cars part");
    let blocks = classic_rows::car_rows_bytes(r);
    let disc_blocks = title_gt2::rows::gtdt(&db).expect("GTDT");
    let mut rows_n = 0;
    for (k, b) in blocks.iter().enumerate() {
        let want = std::fs::read(refs.join("cardb").join(format!("block_{k:02}.bin"))).expect("legacy block");
        assert!(
            *b == want,
            "car database block {k}: our rows differ from legacy's typed rows"
        );
        assert!(
            b.as_slice() == disc_blocks[k],
            "car database block {k}: our rows are not the disc's"
        );
        rows_n += b.len();
    }
    let slots = std::fs::read_to_string(refs.join("cardb").join("slots.txt")).expect("slots.txt");
    let ours_slots: Vec<String> = stock(&r.cars[0]).iter().map(|(_, o)| o.to_string()).collect();
    assert_eq!(
        slots.trim(),
        ours_slots.join(","),
        "stock part slots: our names are not legacy's slots"
    );
    let mut cars = String::new();
    for c in &r.cars {
        let st: Vec<String> = stock(c).iter().map(|(v, _)| v.to_string()).collect();
        cars += &format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            c.id,
            st.join(","),
            u16::from(c.maker) | u16::from(c.unread_3b) << 8,
            c.name_str,
            c.short_str,
            c.upgrades_flag != 0,
            c.year,
            c.price as u32
        );
    }
    let want = std::fs::read_to_string(refs.join("cardb").join("cars.tsv")).expect("cars.tsv");
    assert!(
        cars == want,
        "car table differs from legacy's CarModel: {}",
        first_diff(&cars, &want)
    );
    let h = headers(r);
    let want = std::fs::read_to_string(refs.join("cardb").join("headers.tsv")).expect("headers.tsv");
    assert!(
        h == want,
        "part headers differ from legacy's Part: {}",
        first_diff(&h, &want)
    );
    println!(
        "car rows: {} cars, {} part rows in 30 tables, {rows_n} bytes: equal to legacy's CarDatabase (GtMode) as its writer gives it back; CarModel values and part headers equal",
        r.cars.len(),
        h.lines().count()
    );
}

/// Legacy-ref's view of a demo (its `DemoView`: the earlier port's `LicenceDemo` but the spec), in the earlier port's
/// names.
#[allow(dead_code)]
#[derive(Debug)]
struct DemoView<'a> {
    options: [u8; 8],
    race_kind: u8,
    licence: u8,
    test: u8,
    standing_start: bool,
    id: &'a str,
    course_key: u32,
    car: u32,
    transmission: u8,
    stored_result: u8,
    stored_ms: u32,
    ticks: u32,
    records: &'a [PadCommand],
}

#[allow(dead_code)]
#[derive(Debug)]
struct PadCommand {
    flags: u8,
    buttons: u8,
    steer: u8,
    throttle_step: u8,
    brake_step: u8,
}

/// The license demos: every field equal to the earlier port's parse, the spec equal on every byte the earlier port's
/// spec codec covers.
fn demos_equal_legacy(disc: &Gt2Disc, refs: &std::path::Path, same_input: &dyn Fn(&str, &[u8])) {
    use title_disc::disc::DiscFiles;
    for f in classic::demo_files() {
        let gz = disc.file(&format!("{f}.gz")).expect("demo file");
        same_input(&f, &title_gt2::gz::maybe_gunzip(gz).expect("inflates"));
    }
    let rec = classic::demos_record(disc).expect("demos");
    round_trip(&rec);
    let demos = rec.demos.as_ref().expect("demos part");
    let dir = refs.join("demos");
    let mask = std::fs::read(dir.join("spec_mask.bin")).expect("spec_mask.bin");
    let covered = mask.iter().filter(|&&m| m != 0).count();
    let mut ticks = 0usize;
    for d in demos {
        let stem = d.file.trim_start_matches("license/").trim_end_matches(".lgf");
        let records: Vec<PadCommand> = d
            .inputs
            .iter()
            .map(|p| PadCommand {
                flags: p.flags,
                buttons: p.buttons,
                steer: p.steer,
                throttle_step: p.throttle_step,
                brake_step: p.brake_step,
            })
            .collect();
        let v = DemoView {
            options: d.options,
            race_kind: d.race_kind,
            licence: d.licence,
            test: d.test,
            standing_start: d.standing_start,
            id: &d.event_id,
            course_key: d.course_key,
            car: d.car,
            transmission: d.transmission,
            stored_result: d.stored_result,
            stored_ms: d.stored_ms,
            ticks: d.ticks,
            records: &records,
        };
        let ours = format!("{v:?}\n");
        let want = std::fs::read_to_string(dir.join(format!("{stem}.txt"))).expect("demo reference");
        assert!(ours == want, "{stem}: differs from legacy's parse");
        let spec = d.spec.write();
        let want = std::fs::read(dir.join(format!("{stem}.spec"))).expect("spec reference");
        for (i, ((&a, &b), &m)) in spec.iter().zip(&want).zip(&mask).enumerate() {
            assert_eq!(if m != 0 { a } else { 0 }, b, "{stem}: spec byte {i:#x}");
        }
        ticks += d.inputs.len();
    }
    let refs_n = std::fs::read_dir(&dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(refs_n, demos.len(), "legacy wrote another number of demos");
    println!(
        "license demos: {} of {} equal to legacy's LicenceDemo::parse ({ticks} input ticks; spec equal on the {covered} of {} bytes legacy's spec codec covers, the rest kept as stored)",
        demos.len(),
        refs_n,
        rows::RaceSpec::SIZE
    );
}

/// Arcade's course lists, as read from the disc's tables
/// (the values a hand reading of the same tables gave): every course in its order, with its list and lengths.
#[test]
#[ignore = "needs a GT2 disc image"]
fn arcade_courses_are_the_shipped_lists() {
    let img = Image::open(&disc_path()).expect("a disc image");
    let disc = Gt2Disc::open(&img).expect("GT2.VOL");
    let v = classic::arcade_courses(&disc).expect("the lists");
    let t: String = v
        .iter()
        .map(|c| format!("{}\t{}\t{}\t{}\n", c.id, if c.dirt { "dirt" } else { "road" }, c.length_m, c.straight_m))
        .collect();
    println!("{t}");
    let sha: String = sha256(t.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!((v.len(), sha.as_str()), (30, "9d2c33412245cb9f7957663fb28ee714bb65c43178e14ff20724c09dacd2be27"));
}
