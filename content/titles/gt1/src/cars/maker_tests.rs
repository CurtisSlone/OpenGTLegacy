use super::*;

/// Every code letter GT1 shows a maker for has a maker id in the makers (the `game` volume's), and the two name the
/// same maker.
#[test]
fn code_letters_name_makers() {
    let decided = assets::repository_decided().unwrap();
    for (code, id) in [
        ("astln", "mazda"),
        ("cvett", "chevrolet"),
        ("dvipr", "dodge"),
        ("hnsxn", "honda"),
        ("ldb7n", "aston-martin"),
        ("mgtoz", "mitsubishi"),
        ("nr33n", "nissan"),
        ("simpn", "subaru"),
        ("tsupr", "toyota"),
        ("vgrif", "tvr"),
    ] {
        assert!(maker(code).is_some(), "{code}");
        assert_eq!(maker_id(code, &decided).as_deref(), Some(id), "{code}");
    }
    assert_eq!(maker_id("0logn", &decided), None);
    assert_eq!(maker_id("", &decided), None);
}
