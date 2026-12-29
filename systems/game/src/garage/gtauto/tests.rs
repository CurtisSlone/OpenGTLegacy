use super::*;

#[test]
fn every_kind_has_one_category_and_a_name() {
    for k in &KINDS {
        let n = CATEGORIES.iter().filter(|(_, _, ids)| ids.contains(&k.id)).count();
        assert_eq!(n, 1, "{}", k.id);
        assert_eq!(SLOTS.iter().filter(|s| **s == k.id).count(), 1, "{}", k.id);
        for s in 0..=k.stages {
            assert!(!stage_name(k, s, "Part").is_empty());
            assert!(!stage_words(k, s).1.is_empty(), "{} {s}", k.id);
        }
        assert!(!about(k.id, 1).is_empty(), "{}", k.id);
    }
    assert_eq!(stage_name(&KINDS[13], 1, "NA tune"), "NA tune stage 1");
    assert_eq!(stage_name(&KINDS[17], 3, "Suspension"), "Racing suspension");
    assert_eq!(stage_name(&KINDS[17], 0, "Suspension"), "Original suspension");
}

#[test]
fn every_setting_has_one_tab() {
    for s in Setting::ALL {
        assert_eq!(TABS.iter().filter(|t| t.2.contains(&s)).count(), 1, "{s:?}");
    }
    assert_eq!(Setting::ALL[9], Setting::AutoGear);
    assert!(TABS[GEAR_TAB].2.contains(&Setting::Gears));
}

#[test]
fn modifiers_fit_their_half_of_the_panel_and_add_up() {
    let mut named = std::collections::BTreeSet::new();
    for (e, most) in [(Effect::Band, -600), (Effect::Weight, -35_000), (Effect::CenterOfGravity, -12_000)]
        .into_iter()
        .chain(Effect::ALL.map(|e| (e, 3000)))
        .chain(Effect::OF_KINDS.map(|e| (e, 1600)))
        .chain([(Effect::BallastWeight, 50_000), (Effect::FrontRoll, 5000)])
    {
        for u in [Units::Metric, Units::Us] {
            let m = mod_line(e, most, u);
            // (those that say where in the revs have the longer names)
            let most = if m.name.contains("-rev ") { 21 } else { 19 };
            assert!(m.name.len() + m.value.len() < most, "{m:?}");
            named.insert((m.name, line_of(e)));
        }
    }
    assert_eq!(named.len(), Effect::ALL.len() - 2 + Effect::OF_KINDS.len() - 1, "a name each, but for the three said with another's");
    let one = |key, effects| career::parts::Modifier { key, step: 0, effects };
    let make = Make {
        brand: "CV".into(),
        generation: 1,
        mods: vec![one('S', vec![(Effect::Spool, -558)]), one('D', vec![(Effect::Boost, 770), (Effect::Spool, 426)])],
        kit: None,
        one_off: None,
    };
    let got: Vec<String> = mods_of(&make, Units::Us).iter().map(|m| format!("{} {}", m.name, m.value)).collect();
    assert_eq!(got, ["Spool -132 rpm", "Boost +7.7%"]);
    // (a vendor known for revs takes fewer of them away with torque camshafts, in one line)
    let m = Make { mods: vec![one('*', vec![(Effect::Limiter, -700), (Effect::RevLimit, 133)])], ..make };
    let got: Vec<String> = mods_of(&m, Units::Us).iter().map(|m| format!("{} {}", m.name, m.value)).collect();
    assert_eq!(got, ["Rev limit -567 rpm"]);
}

#[test]
fn values_in_real_units() {
    assert_eq!(value_text(Setting::Spring, 10, Units::Metric), "1.60 kg/mm");
    assert_eq!(value_text(Setting::Spring, 10, Units::Us), "90 lb/in");
    assert_eq!(value_text(Setting::RideHeight, 127, Units::Us), "5.00 in");
    assert_eq!(value_text(Setting::Camber, 25, Units::Us), "2.5 deg");
    assert_eq!(value_text(Setting::Toe, -2, Units::Us), "-0.18 deg");
    assert_eq!(value_text(Setting::Gears, 3214, Units::Us), "3.214");
}
