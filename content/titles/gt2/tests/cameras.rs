//! GT2's course TV cameras as `title_gt2::course::cameras` types them, against the earlier port's `tv_table` on every
//! course of the disc. The earlier port's side is `tools/legacy-ref` (`legacy-ref cameras`): `{:#?}` of
//! `gt2_course::world::tv_table` per `.tro` (`cameras/<stem>.txt`) and the SHA-256 of each file it read
//! (`cameras/inputs.tsv`). The mapping below is the only place that knows the earlier port's names: the game's rows are
//! written out in the earlier port's shapes and the texts must be equal.
//!
//! `cargo test -p title-gt2 --test cameras -- --ignored --nocapture`. `GT2_DISC` (the disc image), `GT2_CAMERAS_REF`
//! (legacy-ref's output folder, default `~/.cache/gt-legacy/replays/legacy-ref`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::sha256;
use title_disc::image::Image;
use title_gt2::course;
use title_gt2::course::cameras::{self, CamPath, TvCameras, TvShot};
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
    std::env::var_os("GT2_CAMERAS_REF")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/replays/legacy-ref"))
}

/// The earlier port's shapes, as its `Debug` prints them (its gt2-world `camera/tv.rs`).
#[allow(dead_code)]
mod legacy {
    #[derive(Debug)]
    pub struct TvTable {
        pub lap_modulus: u16,
        pub records: Vec<TvRecord>,
    }
    #[derive(Debug)]
    pub struct TvRecord {
        pub type_word: u16,
        pub lap_first: u16,
        pub lap_last: u16,
        pub section_hint: u16,
        pub start: i32,
        pub end: i32,
        pub shot: TvShot,
    }
    #[derive(Debug)]
    pub enum TvShot {
        Follow { zoom: [u16; 2], path: CamPath },
        Fixed { zoom: i32, eye: [i32; 3], angles: [i16; 3] },
        OnBoard { view: u16, zoom: u16 },
        Tracking { zoom_high: u16, zoom_low: u16, scale: u16, path: CamPath },
        Other,
    }
    #[derive(Debug)]
    pub enum CamPath {
        Linear(Vec<LinearPoint>),
        Cubic(Vec<CubicSegment>),
    }
    #[derive(Debug)]
    pub struct LinearPoint {
        pub length: i32,
        pub point: [i32; 3],
    }
    #[derive(Debug)]
    pub struct CubicSegment {
        pub length: i32,
        pub point: [i32; 3],
        pub scale: u32,
        pub coef: [[i32; 3]; 3],
    }
}

fn path(p: &CamPath) -> legacy::CamPath {
    match p {
        CamPath::Linear(v) => legacy::CamPath::Linear(
            v.iter().map(|q| legacy::LinearPoint { length: q.length, point: q.point }).collect(),
        ),
        CamPath::Cubic(v) => legacy::CamPath::Cubic(
            v.iter()
                .map(|q| legacy::CubicSegment { length: q.length, point: q.point, scale: q.scale, coef: q.coef })
                .collect(),
        ),
    }
}

fn as_legacy(t: &TvCameras) -> legacy::TvTable {
    legacy::TvTable {
        lap_modulus: t.lap_modulus,
        records: t
            .records
            .iter()
            .map(|r| legacy::TvRecord {
                type_word: r.type_word,
                lap_first: r.lap_first,
                lap_last: r.lap_last,
                section_hint: r.section_hint,
                start: r.start,
                end: r.end,
                shot: match &r.shot {
                    TvShot::Follow { zoom, path: p, .. } => legacy::TvShot::Follow { zoom: *zoom, path: path(p) },
                    TvShot::Fixed { zoom, eye, angles, .. } => {
                        legacy::TvShot::Fixed { zoom: *zoom, eye: *eye, angles: *angles }
                    }
                    TvShot::OnBoard { view, zoom } => legacy::TvShot::OnBoard { view: *view, zoom: *zoom },
                    TvShot::Tracking { zoom_high, zoom_low, scale, path: p, .. } => legacy::TvShot::Tracking {
                        zoom_high: *zoom_high,
                        zoom_low: *zoom_low,
                        scale: *scale,
                        path: path(p),
                    },
                    TvShot::Undecoded { .. } => legacy::TvShot::Other,
                },
            })
            .collect(),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
#[ignore = "needs the GT2 disc and legacy-ref's camera tables (tools/legacy-ref: legacy-ref cameras)"]
fn every_course_camera_table_equals_legacys() {
    let refs = ref_dir().join("cameras");
    let inputs: BTreeMap<String, String> = std::fs::read_to_string(refs.join("inputs.tsv"))
        .unwrap_or_else(|e| panic!("{}: {e} (run legacy-ref cameras)", refs.display()))
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let img = Image::open(&disc_path()).expect("the disc image");
    let disc = Gt2Disc::open(&img).expect("GT2.VOL");
    let stems = course::stems(&disc);
    let (mut records, mut kinds, mut differ) = (0, [0usize; 5], Vec::new());
    let (mut flagged, mut swapped, mut dead, mut unread_follow) = (0, 0, 0, 0);
    let mut most = (0, String::new());
    // path sizes, for the size of a record that would hold the rows
    let (mut linear_paths, mut points, mut cubic_paths, mut parts) = (0usize, 0usize, 0usize, 0usize);
    let (mut most_bytes, mut all_bytes) = ((0usize, String::new()), 0usize);
    for stem in &stems {
        let bytes = course::file(&disc, stem, "tro").expect("tro");
        // the same file the earlier port read
        let want = inputs.get(&format!("crsobj/{stem}.tro")).unwrap_or_else(|| panic!("{stem}: legacy did not read it"));
        assert_eq!(&hex(&sha256(&bytes)), want, "{stem}.tro is not the file legacy read");
        let t = cameras::parse(&bytes).unwrap_or_else(|e| panic!("{stem}: {e}"));
        let ours = format!("{:#?}\n", as_legacy(&t));
        let theirs = std::fs::read_to_string(refs.join(format!("{stem}.txt"))).expect("legacy's table");
        if ours != theirs {
            let at = ours.lines().zip(theirs.lines()).position(|(a, b)| a != b);
            differ.push(format!("{stem} (line {at:?})"));
        }
        records += t.records.len();
        for (k, n) in t.counts().iter().enumerate() {
            kinds[k] += n;
        }
        if t.records.len() > most.0 {
            most = (t.records.len(), stem.clone());
        }
        let mut bytes_here = 8;
        for r in &t.records {
            // the proposed row: 28 bytes of head and shot tag, then the shot (f32 fields, 16 a point, 52 a part)
            bytes_here += 28;
            let mut path_size = |p: &CamPath| match p {
                CamPath::Linear(v) => {
                    linear_paths += 1;
                    points += v.len();
                    4 + 16 * v.len()
                }
                CamPath::Cubic(v) => {
                    cubic_paths += 1;
                    parts += v.len();
                    4 + 52 * v.len()
                }
            };
            bytes_here += match &r.shot {
                TvShot::Follow { path: p, .. } => 8 + path_size(p),
                TvShot::Fixed { .. } => 28,
                TvShot::OnBoard { .. } => 5,
                TvShot::Tracking { path: p, .. } => 12 + path_size(p),
                TvShot::Undecoded { body } => 6 + body.len(),
            };
            flagged += usize::from(r.type_word & !15 != 0);
            dead += usize::from(r.lap_last < r.lap_first);
            match &r.shot {
                TvShot::Tracking { zoom_high, zoom_low, .. } => swapped += usize::from(zoom_high < zoom_low),
                TvShot::Follow { unread, .. } => unread_follow += usize::from(*unread != 0),
                _ => {}
            }
        }
        all_bytes += bytes_here;
        if bytes_here > most_bytes.0 {
            most_bytes = (bytes_here, stem.clone());
        }
    }
    println!(
        "paths: {linear_paths} linear with {points} points, {cubic_paths} cubic with {parts} parts; as the proposed record \
         {all_bytes} bytes over all courses, most {} ({})",
        most_bytes.0, most_bytes.1
    );
    println!(
        "{} courses, {records} records: follow {}, fixed {}, on-board {}, tracking {}, undecoded {}; most on one course {} ({}); \
         type words with bits above the kind {flagged}; tracking bounds swapped {swapped}; lap last < first {dead}; \
         follow +4 not zero {unread_follow}",
        stems.len(),
        kinds[0],
        kinds[1],
        kinds[2],
        kinds[3],
        kinds[4],
        most.0,
        most.1
    );
    assert_eq!(inputs.len(), stems.len(), "legacy read another number of courses");
    assert!(differ.is_empty(), "camera tables differ from legacy's: {differ:?}");
}
