use super::*;

#[test]
fn names_and_makers_read_plainly() {
    let n: Names = vec![
        ("ja-JP".into(), "スカイライン".into()),
        ("en-US".into(), "Skyline".into()),
    ];
    assert_eq!(name_of(&n), Some("Skyline"));
    let j: Names = vec![("ja-JP".into(), "X".into())];
    assert_eq!(name_of(&j), Some("X"));
    assert_eq!(name_of(&vec![("en-US".into(), "  ".into())]), None);
    assert_eq!(maker_words("aston_martin"), "Aston Martin");
    assert_eq!(maker_words("tvr"), "Tvr");
    let inst = Installed::default();
    assert_eq!(inst.maker_name("mazda"), "Mazda");
    let e = CarEntry {
        root: 0,
        id: "gt2-zz".into(),
        title: "gt2".into(),
        description: Description::default(),
        data_from: None,
        not_in_game: false,
        power_w: None,
        torque_nm: None,
        mass_kg: None,
        layout: None,
    };
    assert_eq!(Installed::car_label(&e), "gt2-zz");
}
