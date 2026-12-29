use super::*;

#[test]
fn names_prefer_us_english() {
    let n = |v: &[(&str, &str)]| -> Names { v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() };
    assert_eq!(
        display_name(&n(&[("ja", "J"), ("en-GB", "G"), ("en-US", "U")])).as_deref(),
        Some("U")
    );
    assert_eq!(display_name(&n(&[("ja", "J"), ("en-GB", "G")])).as_deref(), Some("G"));
    assert_eq!(display_name(&n(&[("ja", "J")])).as_deref(), Some("J"));
    assert_eq!(display_name(&Vec::new()), None);
}
