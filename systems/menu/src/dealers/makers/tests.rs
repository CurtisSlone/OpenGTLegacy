use super::*;
use ovol::models::records::meta::Maker;

#[test]
fn the_record_gives_kinds_parents_and_countries() {
    let t = MakerTable::new(Some(&crate::dealers::tests::shared_record()));
    assert_eq!(t.source, Source::Record);
    assert!(
        t.len() >= 99,
        "{} rows (99 since makers-2 merged MG into mg-rover)",
        t.len()
    );
    let n = t.get("nissan").unwrap();
    assert_eq!(
        (n.name.as_str(), n.kind, n.country.as_deref()),
        ("Nissan", Kind::Maker, Some("jp"))
    );
    let nismo = t.get("nismo").unwrap();
    assert_eq!((nismo.kind, nismo.parent.as_deref()), (Kind::Tuner, Some("nissan")));
    // a tuner or brand with a parent is sold by the parent
    assert_eq!(t.dealer_of("nismo").unwrap().id, "nissan");
    assert_eq!(t.dealer_of("acura").unwrap().id, "honda");
    assert_eq!(t.dealer_of("nissan").unwrap().id, "nissan");
    assert!(t.dealer_of("no-such-maker").is_none());
    assert_eq!(country_name("jp"), "Japan");
    assert_eq!(country_name("xx"), "XX");
    // no record: no makers
    let none = MakerTable::new(None);
    assert_eq!((none.source, none.len()), (Source::None, 0));
}

#[test]
fn names_parents_and_loops() {
    let row = |id: &str, name: &str, kind, parent: Option<&str>| Maker {
        id: id.into(),
        names: if name.is_empty() {
            Vec::new()
        } else {
            vec![("en-US".into(), name.into())]
        },
        kind,
        parent: parent.map(str::to_string),
        country: Some("de,us".into()),
        gt1: None,
        gt2: None,
        gt3: None,
        gt4: None,
    };
    let rec = Makers {
        makers: vec![
            row("a", "A Motors", MakerKind::Maker, None),
            row("b", "", MakerKind::Brand, Some("a")),
            // a loop stops
            row("c", "", MakerKind::Tuner, Some("c")),
        ],
    };
    let t = MakerTable::new(Some(&rec));
    assert_eq!(t.get("a").unwrap().name, "A Motors");
    assert_eq!(t.get("b").unwrap().name, "B");
    assert_eq!(t.get("a").unwrap().country.as_deref(), Some("de"));
    assert_eq!(t.dealer_of("b").unwrap().id, "a");
    assert_eq!(t.dealer_of("c").unwrap().id, "c");
}

impl MakerTable {
    /// The row of maker `id`.
    fn get(&self, id: &str) -> Option<&MakerRow> {
        self.rows.get(id)
    }
}
