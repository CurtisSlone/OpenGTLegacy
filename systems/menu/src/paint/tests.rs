use super::*;

fn p(name: &str, code: &str, variant: u32) -> Paint {
    Paint {
        name: name.into(),
        code: code.into(),
        variant,
    }
}

#[test]
fn a_gt2_color_is_its_letter_and_another_title_s_its_place() {
    let g2 = [p("Red", "r", 0), p("", "B", 1), p("paint 2 (w)", "w", 2)];
    assert_eq!(key("gt2-x", &g2, 1), Some(u32::from('B')));
    assert_eq!(find("gt2-x", &g2, u32::from('w')), Some(2));
    assert_eq!(find("gt2-x", &g2, u32::from('b')), Some(1), "GT2 ignores case");
    assert_eq!(find("gt2-x", &g2, u32::from('z')), None);
    assert_eq!(find("gt2-x", &g2, 1), Some(1), "a car bought before the letters were installed");
    assert_eq!(find("gt2-x", &g2, 3), None);
    assert_eq!(key("gt2-x", &g2, 3), None);
    let g4 = [p("Silver", "s", 1), p("Blue", "b", 2)];
    assert_eq!(key("gt4-x", &g4, 1), Some(1));
    assert_eq!(find("gt4-x", &g4, 1), Some(1));
    assert_eq!(find("gt4-x", &g4, 2), None);
    let names: Vec<String> = (0..4).map(|k| name(&g2, k)).collect();
    assert_eq!(names, ["Red", "Paint 2", "Paint 3", "Paint 4"]);
}
