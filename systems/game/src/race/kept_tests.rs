use ovol::format::sha256;
use ovol::models::records::origin::Part;

/// A lap kept on one version of a mod's course is not seen on another one with another road or other lines.
#[test]
fn a_mods_lap_is_of_the_road_it_was_driven_on() {
    let of = |road: &str, lines: &str, sky: &str| {
        let parts = [("lines", lines), ("road", road), ("sky", sky)]
            .map(|(role, b)| Part { role: role.into(), sha: sha256(b.as_bytes()) });
        super::course_key("gt2-x~mymod", &parts)
    };
    let one = of("a", "b", "c");
    assert!(one.starts_with("gt2-x~mymod#") && one.len() == "gt2-x~mymod#".len() + 8, "{one}");
    assert_eq!(one, of("a", "b", "other sky"));
    assert!(one != of("A", "b", "c") && one != of("a", "B", "c"));
    // the game's own courses keep the key they had
    assert_eq!(super::record_key(&[], "gt2-laguna"), "gt2-laguna");
    let mut g = crate::garage::Garage::default();
    g.best_laps.insert((one.clone(), "gt2-a".into()), 60_000);
    let seen = |course: String| g.best_laps.get(&(course, "gt2-a".into())).copied();
    assert_eq!((seen(one), seen(of("A", "b", "c"))), (Some(60_000), None));
}
