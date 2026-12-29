use super::*;

/// A program whose packed text is `input` (read from its end) and unpacks to `len` bytes.
fn packed(input: &[u8], len: u32) -> Vec<u8> {
    let mut exe = vec![0; 0x800];
    let at = 0x8010_0000u32;
    let size = input.len() + 16;
    exe[0x18..0x1C].copy_from_slice(&at.to_le_bytes());
    exe[0x1C..0x20].copy_from_slice(&(size as u32).to_le_bytes());
    exe.extend_from_slice(input);
    exe.extend_from_slice(b"PSLZ");
    for w in [BASE + len - 1, len, at + input.len() as u32 - 1] {
        exe.extend_from_slice(&w.to_le_bytes());
    }
    exe
}

#[test]
fn checks_of_the_car() {
    assert_eq!(Takes::of(&[]), Some(Takes::Any));
    assert_eq!(Takes::of(&[(0, 1), (0, 2)]), Some(Takes::Countries(vec!["US", "GB"])));
    assert_eq!(Takes::of(&[(1, 1)]), Some(Takes::Drivetrain("FF")));
    for c in [&[(0, 1)][..], &[(0, 1), (0, 3)], &[(1, 3)], &[(3, 1)], &[(2, 0)], &[(9, 0)]] {
        assert_eq!(Takes::of(c), None, "{c:?}");
    }
}

#[test]
fn unpacks_backwards() {
    // flags 0b10: 'z', then a run of 3 + 0 of the byte one after: "zzzz"
    assert_eq!(unpack(&packed(&[0, 0, b'z', 0b10], 4)).expect("unpack"), b"zzzz");
    // a distance past the end, and input that runs out, are errors
    assert!(unpack(&packed(&[9, 0, b'z', 0b10], 4)).is_err());
    assert!(unpack(&packed(&[b'z', 0], 4)).is_err());
    assert!(unpack(&[0; 64]).is_err());
}
