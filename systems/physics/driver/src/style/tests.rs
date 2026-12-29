use super::*;

#[test]
fn letters_go_round() {
    for s in Style::ALL {
        assert_eq!(Style::from_letter(s.letter()), Some(s));
    }
    assert_eq!(Style::from_letter('x'), None);
}

#[test]
fn two_of_a_style_are_no_twins() {
    let r = Style::Aggressive.row();
    let (a, b) = (r.own(7, 1), r.own(7, 2));
    assert_ne!(a, b);
    assert_eq!(a, r.own(7, 1));
    assert!((a.gap / r.gap - 1.0).abs() <= 0.1 && a.give_up == r.give_up);
}
