use super::*;

#[test]
fn effect_codes_read_back() {
    for e in Effect::ALL {
        assert_eq!(Effect::of(e.code()), Some(e));
    }
    assert_eq!(Effect::of(Effect::ALL.len() as u8), None);
    for e in Effect::OF_KINDS {
        assert_eq!(Effect::of(e.code()), Some(e));
    }
    assert_eq!((Effect::HighRevs.code(), Effect::BallastWeight.code(), Effect::of(56)), (25, 40, None));
}

#[test]
fn totals_add_over_parts() {
    let m = |e, v| Make {
        brand: "SH".into(),
        generation: 1,
        mods: vec![Modifier { key: 'W', step: 0, effects: vec![(e, v)] }],
        kit: None,
        one_off: None,
    };
    assert!(Totals::default().is_empty() && Totals::of([].into_iter()).is_empty());
    let (a, b) = (m(Effect::Weight, -1000), m(Effect::Weight, -2500));
    let t = Totals::of([("weight_reduction", &a), ("suspension", &b)].into_iter());
    assert_eq!((t.get(Effect::Weight), t.get(Effect::Boost)), (-3500, 0));
    assert_eq!(t.to_string().parse(), Ok(t.clone()));
    // a setting range is its own part's
    let wide = m(Effect::SettingRange, 1200);
    let t = Totals::of([("suspension", &a), ("suspension", &b), ("lsd", &wide)].into_iter());
    assert_eq!((t.range(RangeOf::Lsd), t.range(RangeOf::Suspension), t.get(Effect::SettingRange)), (1200, 0, 0));
    assert_eq!((t.to_string().as_str(), t.to_string().parse()), ("16:-3500,r2:1200", Ok(t)));
    assert!("16".parse::<Totals>().is_err() && "99:1".parse::<Totals>().is_err() && "r4:1".parse::<Totals>().is_err());
}
