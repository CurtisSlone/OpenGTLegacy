use super::*;

#[test]
fn the_defaults_change_nothing_in_the_adapter() {
    let f = Finish::default();
    let o = f.options();
    assert_eq!(o.overrides, LookOverrides::default());
    assert_eq!(o.variant, 0);
    assert!(o.lod.is_none() && !o.night && !o.two_sided && o.look.is_none());
    assert!(f.changes().is_empty());
}

#[test]
fn settings_read_from_text() {
    let mut f = Finish::default();
    f.set("tread", "black").unwrap();
    f.set("lit", "lit").unwrap();
    f.set("paint-terms", "off").unwrap();
    f.set("light-row", "gt2-sprint2:2").unwrap();
    f.set("map", "gt2-sprint2").unwrap();
    f.set("fade", "0.6667").unwrap();
    f.set("light", "studio").unwrap();
    f.set("lod", "1").unwrap();
    let o = f.options();
    assert_eq!(o.overrides.tread, Some([0.0; 3]));
    assert_eq!(o.overrides.lit, Some(true));
    assert!(o.overrides.no_own_terms);
    assert_eq!(o.lod, Some(1));
    assert_eq!(f.light_row, Some(("gt2-sprint2".into(), 2)));
    assert_eq!(
        f.changes(),
        [
            "lod=1",
            "map=gt2-sprint2",
            "fade=0.6667",
            "light-row=gt2-sprint2:2",
            "light=studio",
            "lit",
            "paint-terms=off",
            "tread=black"
        ]
    );
    assert!(f.set("lit", "maybe").is_err());
    assert!(f.set("colour", "red").is_err());
    assert!(f.set("night", "yes").is_err());
    f.set("light-row", "off").unwrap();
    assert!(f.light_row.is_none());
    f.set("background", "magenta").unwrap();
    assert_eq!(f.background, Some([1.0, 0.0, 1.0]));
    assert!(f.changes().contains(&"background=255,0,255".to_string()));
    f.set("background", "0,128,255").unwrap();
    assert_eq!(f.background.map(|b| (b[1] * 255.0).round()), Some(128.0));
    assert!(f.set("background", "1,2").is_err());
    assert!(f.set("background", "1,2,300").is_err());
    f.set("background", "default").unwrap();
    assert!(f.background.is_none());
}

#[test]
fn the_studio_light_scales_gt4_only() {
    assert_eq!(studio(Some(Title::Gt4)).exposure, 2.0);
    assert_eq!(studio(Some(Title::Gt2)).exposure, 1.0);
    assert_eq!(studio(None).exposure, 1.0);
}
