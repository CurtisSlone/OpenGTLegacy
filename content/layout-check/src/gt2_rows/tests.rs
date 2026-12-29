use super::*;

#[test]
fn wraps_as_the_committed_files_are_wrapped() {
    assert_eq!(wrap("one two three", 7), ["one two", "three"]);
    assert_eq!(wrap("a well-known word", 8), ["a well-", "known", "word"]);
    assert_eq!(wrap("abcdefghij kl", 4), ["abcd", "efgh", "ij", "kl"]);
    assert_eq!(wrap("x 1-2 y", 3), ["x", "1-2", "y"]);
    assert!(wrap("", 10).is_empty());
}

#[test]
fn numbers_and_literals() {
    assert_eq!(six_digits(98.0), "98");
    assert_eq!(six_digits(0.0017453292519943296), "0.00174533");
    assert_eq!(six_digits(1.52587890625e-05), "1.52588e-05");
    assert_eq!(six_digits(735.49875), "735.499");
    assert_eq!(shortest(98.0), "98.0");
    assert_eq!(shortest(1.52587890625e-05), "1.52587890625e-05");
    assert_eq!(shortest(0.0254), "0.0254");
    assert_eq!(lit("a \"b\" \\ c"), "\"a \\\"b\\\" \\\\ c\"");
}

/// The committed generated files are what the layouts give.
#[test]
fn committed_rows_are_current() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(update(&root, true), Ok(Vec::new()));
}
