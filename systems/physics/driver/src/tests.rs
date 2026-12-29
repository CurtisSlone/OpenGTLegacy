/// The saved races players have hold these fields of the drivers. A new field is a new line (`KEPT_NAMES=write`
/// adds it), and a race saved before it goes on with the value a race begins with. If that value is not neutral in
/// the middle of a race, raise the saved race's state version (`physics::kept::STATE`).
#[test]
fn the_kept_fields_are_the_ones_written_down() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/data/kept-names.txt");
    let now = super::kept_shape();
    if std::env::var_os("KEPT_NAMES").is_some() {
        std::fs::write(path, now.join("\n") + "\n").unwrap();
    }
    let was = std::fs::read_to_string(path).unwrap();
    let was: Vec<&str> = was.lines().collect();
    let gone: Vec<_> = was.iter().filter(|l| !now.iter().any(|n| n == *l)).collect();
    assert!(
        gone.is_empty(),
        "saved races have these and this build reads them no more; keep the name (`field = \"name\"`) or raise \
         STATE: {gone:?}"
    );
    let new: Vec<_> = now.iter().filter(|n| !was.contains(&n.as_str())).collect();
    assert!(new.is_empty(), "new fields in a saved race; write them down with KEPT_NAMES=write: {new:?}");
}
