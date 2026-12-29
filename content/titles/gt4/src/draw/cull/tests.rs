use super::*;

#[test]
fn the_bits_give_one_rule() {
    assert_eq!(Cull::of_bits(0), None);
    assert_eq!(Cull::of_bits(BACK), Some(Cull::Back));
    assert_eq!(Cull::of_bits(FRONT), Some(Cull::Front));
    assert_eq!(Cull::of_bits(BACK | FRONT), Some(Cull::Both));
    assert_eq!(Cull::of_bits(UNCULLED), Some(Cull::Both));
    assert_eq!(Cull::of_bits(BACK | UNCULLED), Some(Cull::Both));
    assert!(Cull::Back.single() && Cull::Front.single() && !Cull::Both.single());
}

fn floats(op: u8, f: &[f32]) -> Vec<u8> {
    let mut v = vec![op];
    for x in f {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v
}

#[test]
fn a_negative_scale_or_determinant_mirrors() {
    assert!(op_mirrors(&floats(0x12, &[-1.0, 1.0, 1.0]), 0, 0x12));
    assert!(!op_mirrors(&floats(0x12, &[-1.0, -1.0, 1.0]), 0, 0x12));
    let mut m = [0f32; 16];
    m[0] = 1.0;
    m[5] = 1.0;
    m[10] = 1.0;
    m[15] = 1.0;
    assert!(!op_mirrors(&floats(0x0F, &m), 0, 0x0F));
    m[10] = -1.0;
    assert!(op_mirrors(&floats(0x10, &m), 0, 0x10));
}
