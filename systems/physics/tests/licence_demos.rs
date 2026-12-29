//! The license demos on GT2's disc replayed through the classic physics from the installed OVol only:
//! the test's event record, the demo's stored spec and input stream, the classic tick to the
//! race's end, the license time against GT2's own replay of the demo. The times in
//! `GT2_REPLAYED` are measured from GT2 replaying each demo.
//!
//! `cargo test --release -p physics --test licence_demos -- --ignored --nocapture`. `GT2_INSTALLED`: the installed
//! OVol (default `~/.cache/gt-legacy/ovol/gt2`; GT2 item version 8 or later).


use ovol::io::Ovol;
use profile_classic::load::{self, ClassicData};
use profile_classic::session;

mod common;
use common::var;

/// (license file prefix, test number from 1, GT2's replayed time in ms, start).
const GT2_REPLAYED: &[(&str, u8, u32, &str)] = &[
    ("ljb", 1, 38_672, "standing, stop box"),
    ("ljb", 2, 29_249, "standing, stop box"),
    ("ljb", 3, 26_770, "standing, stop box"),
    ("ljb", 4, 23_663, "standing, 2 laps"),
    ("ljb", 5, 32_942, "standing, 2 laps"),
    ("ljb", 6, 24_618, "standing, finish line"),
    ("ljb", 7, 20_727, "rolling, finish line"),
    ("ljb", 8, 23_301, "rolling, finish line"),
    ("ljb", 9, 23_515, "standing, finish line"),
    ("ljb", 10, 20_279, "rolling, finish line"),
    ("lja", 1, 18_780, "rolling, stop box"),
    ("lja", 2, 21_097, "rolling, stop box"),
    ("lia", 1, 31_856, "standing, 2 laps"),
    ("lia", 2, 23_870, "rolling, finish line"),
    ("lib", 4, 24_258, "rolling 150 km/h, finish line"),
    ("lis", 1, 74_245, "rolling, 1 lap"),
    ("lis", 3, 81_986, "rolling, 1 lap, dirt"),
    ("lis", 8, 123_743, "rolling, 1 lap, dirt"),
    ("lia", 4, 26_580, "rolling, finish line, dirt"),
    ("lia", 5, 26_963, "rolling, finish line, dirt"),
    ("lia", 6, 39_415, "rolling, finish line, dirt"),
    ("lib", 1, 26_929, "rolling, finish line, dirt"),
    ("lib", 2, 19_147, "rolling, finish line, dirt"),
];

/// One demo run to its end: (license result, license time, frames, ticks).
pub fn run_demo(o: &Ovol, data: &ClassicData, file: &str) -> Result<(u8, Option<u32>, u32, u32), String> {
    let d = data
        .demos
        .iter()
        .find(|d| d.file == file)
        .ok_or_else(|| format!("{file}: no such demo"))?;
    let b = data.demo_race(d).map_err(|e| e.0)?;
    let course = load::read_course(o, &b.course_stem).map_err(|e| e.0)?;
    let mut w = load::build_world(&data.tables, &course, &b).map_err(|e| e.0)?;
    let records: Vec<_> = d.inputs.iter().map(profile_classic::input::PadCommand::from).collect();
    let r = session::run(&mut w, &session::demo_stream(&records));
    let res = &w.race.result;
    Ok((res.licence_result, res.licence_time.map(|t| t.0), r.frames, r.ticks))
}

#[test]
#[ignore = "needs the installed GT2 OVol"]
fn demos_replay_to_gt2s_times() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let mut bad = Vec::new();
    let mut good = 0;
    for &(p, n, want, what) in GT2_REPLAYED {
        let file = format!("license/a_{p}{:02}.lgf", n - 1);
        match run_demo(&o, &data, &file) {
            Ok((result, got, frames, ticks)) => {
                println!(
                    "{file} {what:<30} GT2 {want:>6} ours {got:>6?} result {result} ({frames} frames, {ticks} ticks)"
                );
                if got == Some(want) && result == 1 {
                    good += 1;
                } else {
                    bad.push(format!("{file}: want {want} ms, got {got:?} (result {result})"));
                }
            }
            Err(e) => bad.push(format!("{file}: {e}")),
        }
    }
    println!("{good} of {} at GT2's time", GT2_REPLAYED.len());
    assert!(bad.is_empty(), "demos off GT2's replay: {bad:#?}");
}
