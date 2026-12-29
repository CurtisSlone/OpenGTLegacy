use super::*;

#[test]
fn a_missing_root_is_skipped_and_reported() {
    let mut lines = Vec::new();
    let r = open_roots(&[PathBuf::from("/nonexistent/content-library-test")], |l| {
        lines.push(l.to_string());
    });
    assert!(r.is_empty());
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("skipped"), "{lines:?}");
}
