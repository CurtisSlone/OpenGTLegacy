//! GT4's insert facts (`assets/insert/gt4.yaml`, in the `game` volume): its makers are makers, its links do not
//! chain, and it gives the 95 race courses a layout. Reads no disc.

use ovol::insert::{Field, NOT_IN_GAME};
use title_gt4::install::inserts;

#[test]
fn the_file_parses_with_known_makers_and_no_chains() {
    let decided = assets::repository_decided().expect("the game volume");
    let ins = inserts(&decided).expect("GT4's facts");
    let makers = &decided.makers;
    let mut counts = [0usize; 4];
    let mut layouts = std::collections::BTreeMap::new();
    for e in &ins.entries {
        assert!(e.id.starts_with("gt4-"), "{}: not a GT4 ID", ins.mark(e));
        match e.field {
            Field::Maker => {
                counts[0] += 1;
                assert!(
                    makers.makers.iter().any(|m| m.id == e.value),
                    "{}: maker {} is no D37 id of the makers",
                    ins.mark(e),
                    e.value
                );
            }
            Field::DataFrom => {
                counts[1] += 1;
                assert!(
                    ins.get(&e.value, Field::DataFrom).is_none(),
                    "{}: {} takes its data from another car itself",
                    ins.mark(e),
                    e.value
                );
                assert!(
                    ins.get(&e.id, Field::Note).is_none(),
                    "{}: a linked car with a note",
                    ins.mark(e)
                );
            }
            Field::Note => {
                counts[2] += 1;
                assert_eq!(e.value, NOT_IN_GAME, "{}", ins.mark(e));
            }
            Field::Layout => {
                counts[3] += 1;
                assert!(
                    !e.id.starts_with("gt4-ss-"),
                    "{}: a photo stage has no layout",
                    ins.mark(e)
                );
                *layouts.entry(e.value.clone()).or_insert(0usize) += 1;
            }
            f => panic!("{}: {} is not a GT4 field", ins.mark(e), f.name()),
        }
    }
    println!(
        "makers {}, data_from {}, notes {}, layouts {} {layouts:?}",
        counts[0], counts[1], counts[2], counts[3]
    );
    assert_eq!(counts, [2, 77, 8, 95]);
    assert_eq!(layouts.get("point-to-point"), Some(&8));
    assert_eq!(layouts.get("circuit"), Some(&87));
    assert_eq!(
        ins.get("gt4-org-0002", Field::Maker).map(|e| e.value.as_str()),
        Some("nissan")
    );
    assert_eq!(
        ins.get("gt4-rov10001", Field::Maker).map(|e| e.value.as_str()),
        Some("mg-rover")
    );
}
