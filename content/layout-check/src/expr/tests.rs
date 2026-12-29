use super::*;

#[test]
fn parse_and_eval() {
    let e = parse("raw(b) * scale * 4096 / 76500 + max(-1, 0x10) - abs(-2)").unwrap();
    let v = eval(&e, &|n, raw| match (n, raw) {
        ("b", true) => 2.0,
        ("scale", false) => 76500.0 / 4096.0,
        _ => f64::NAN,
    });
    assert_eq!(v, 2.0 + 16.0 - 2.0);
    let mut n = Vec::new();
    names(&e, &mut n);
    assert_eq!(n, ["b", "scale"]);
    assert!(parse("1 +").is_err());
    assert!(parse("sin(x)").is_err());
    assert!(parse("(1").is_err());
    let c = |t: &str| eval(&parse(t).unwrap(), &|n, _| if n == "n" { 4.0 } else { f64::NAN });
    assert_eq!(
        (
            c("n > 3"),
            c("n >= 5"),
            c("n == 4"),
            c("n != 4"),
            c("n <= 4"),
            c("n < 4")
        ),
        (1.0, 0.0, 1.0, 0.0, 1.0, 0.0)
    );
    assert_eq!(c("n * 2 > 7"), 1.0);
    assert!(parse("1 < 2 < 3").is_err());
}
