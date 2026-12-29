//! The classic race spec from OVol's stored spec rows (`cardb::from_rows`) against the earlier port's decode of the
//! same 448 bytes: all 60 license demos' stored specs, compared as `RaceSpec` `Debug` text with that port's reference
//! files (`demos/<stem>.specdbg`).
//!
//! `cargo test --release -p physics --test spec_rows -- --ignored --nocapture`. `GT2_INSTALLED` (default
//! `~/.cache/gt-legacy/ovol/gt2`), `GT2_CLASSIC_REF` (the reference files' folder).


use cardb::from_rows;
use ovol::io::Ovol;
use profile_classic::load::ClassicData;

mod common;
use common::var;

#[test]
#[ignore = "needs the installed GT2 OVol and legacy-ref's output"]
fn stored_specs_equal_legacy() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let refs = var("GT2_CLASSIC_REF", ".cache/gt-legacy/g2/legacy-ref").join("demos");
    let mut bad = Vec::new();
    for d in &data.demos {
        let stem = d.file.trim_start_matches("license/").trim_end_matches(".lgf");
        let want = std::fs::read_to_string(refs.join(format!("{stem}.specdbg"))).expect("legacy-ref's spec text");
        let got = format!("{:?}\n", from_rows::race_spec(&d.spec));
        if got != want {
            let at = got.bytes().zip(want.bytes()).take_while(|(a, b)| a == b).count();
            bad.push(format!(
                "{stem}: differs at byte {at}: ours ..{}.. legacy ..{}..",
                &got[at.saturating_sub(60)..(at + 40).min(got.len())],
                &want[at.saturating_sub(60)..(at + 40).min(want.len())]
            ));
        }
    }
    println!(
        "{} of {} stored specs equal legacy's decode",
        data.demos.len() - bad.len(),
        data.demos.len()
    );
    assert!(bad.is_empty(), "{bad:#?}");
}
