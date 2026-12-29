use super::GsState;

#[test]
fn the_back_faces_are_culled_until_a_program_says_otherwise() {
    let mut gs = GsState::ENTRY;
    assert!(gs.cull);
    gs.apply(0x2E, &[]);
    assert!(!gs.cull);
    gs.apply(0x2D, &[]);
    assert!(gs.cull);
}
