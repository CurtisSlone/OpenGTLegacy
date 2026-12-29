use super::*;

#[test]
fn marks_become_names_shapes_or_keys() {
    let t = format!("Choose a car ({CROSS} on the card), {L1_R1}: pages [x]");
    assert_eq!(say(&t, false), "Choose a car (Cross on the card), L1 / R1: pages [x]");
    assert_eq!(say(&t, true), "Choose a car (Enter on the card), Q / E: pages [x]");
    assert_eq!(dumped("Choose a car ([cross] on the CAR card)."), "Choose a car (A on the CAR card).");
    assert!(matches!(say("no button", false), Cow::Borrowed("no button")));
    let words = |s: &str| Piece::Words(Cow::Owned(s.to_string()));
    let two = format!("{CROSS} / {R1}");
    assert_eq!(pieces(&two, false), [Piece::Face(Face::Cross), words(" / R1")]);
    assert_eq!(pieces(&two, true), [words("Enter / E")]);
    assert_eq!(pieces(&format!("{L1} {TRIANGLE}!"), false), [words("L1 "), Piece::Face(Face::Triangle), words("!")]);
    assert_eq!(pieces("", false), []);
}
