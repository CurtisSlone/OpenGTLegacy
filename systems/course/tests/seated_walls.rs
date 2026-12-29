//! The installed GT3 and GT4 courses' walls stand on the road beside them ([`Physics::seat_walls`], done at import): a
//! wall reaches a car near its feet's height only, so one stored meters above the road lets cars drive through.
//!
//! `cargo test --release -p course --test seated_walls -- --ignored --nocapture` (`GTL_OVOL_ROOT` names another folder
//! holding the gt3 and gt4 roots).

use std::path::PathBuf;

use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Physics;

#[test]
#[ignore = "needs the installed GT3 and GT4 OVol roots (GTL_OVOL_ROOT)"]
fn imported_walls_stand_on_the_road() {
    let root = std::env::var("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").expect("HOME")).join(".cache/gt-legacy/ovol")
    });
    let mut bad = Vec::new();
    for t in ["gt3", "gt4"] {
        let vol = Volume::open(&root.join(t).join(t)).expect("the volume opens");
        let mut courses = 0;
        for row in (0..vol.index.len()).map(|i| vol.index.row(i)).filter(|r| r.kind == Kind::Physics.tag()) {
            let id = vol.index.id(row.id).to_string();
            let mut p: Physics = vol.read_record_row(&row).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            courses += 1;
            // seated already: nothing is left to move
            let left = p.seat_walls();
            if left > 0 {
                bad.push(format!("{id}: {left} feet off the road"));
            }
        }
        println!("{t}: {courses} courses");
        assert!(courses > 0, "{t} has no courses");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
