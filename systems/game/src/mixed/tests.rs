use super::*;

#[test]
fn a_field_is_one_word() {
    let f = vec![
        Rival::car("gt4-cizt0001", Some(3)),
        Rival::Listed,
        Rival::car("gt1-car-019", None),
    ];
    assert_eq!(words(&f), "gt4-cizt0001:3,listed,gt1-car-019");
    assert_eq!(parse(&words(&f)), Ok(f));
    assert_eq!(parse(&words(&[])), Ok(Vec::new()));
    for bad in ["", "gt4-a:b", "x y-z", "a", &["a-1"; 16].join(",")] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}
