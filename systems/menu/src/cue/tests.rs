use super::*;

#[test]
fn an_action_sounds_by_what_it_did() {
    use MenuAction::{Back, Move, PageNext, PointerLeft, Select};
    assert_eq!(cue(Move(Dir::Down), true, false), Some(Cue::Cursor));
    assert_eq!(cue(Move(Dir::Down), false, false), Some(Cue::Refuse));
    assert_eq!(cue(Move(Dir::Left), true, true), Some(Cue::Scroll));
    let over = MenuAction::PointerMove { x: 0.0, y: 0.0 };
    assert_eq!((cue(over, true, false), cue(over, true, true)), (None, Some(Cue::Scroll)));
    assert_eq!(cue(Select, true, false), Some(Cue::Confirm));
    assert_eq!(cue(Select, false, false), Some(Cue::Refuse));
    assert_eq!(cue(Back, true, false), Some(Cue::Back));
    assert_eq!(cue(Back, false, false), None);
    assert_eq!(cue(PageNext, true, false), Some(Cue::Scroll));
    assert_eq!(cue(PointerLeft, true, false), None);
}
