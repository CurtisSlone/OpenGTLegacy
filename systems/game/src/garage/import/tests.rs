use super::*;

#[test]
fn car_words_read_back() {
    let mut setup = [0u8; SETUP_SIZE];
    setup[0] = 1;
    setup[SETUP_SIZE - 1] = 0xAB;
    let c = GarageCar {
        car: 0x0D00_4058,
        body: 0x0D00_4058,
        transmission: 1,
        setup,
    };
    let w = c.words();
    let words: Vec<&str> = w.split(' ').collect();
    assert_eq!(GarageCar::parse(&words), Ok(c));
    assert_eq!(GarageCar::code_text(0x0D00_4058), "c-30n");
    assert!(GarageCar::parse(&["1", "2"]).is_err());
}

#[test]
fn not_a_save_is_an_error() {
    assert!(from_slot(b"GT2S\x02\0\0\0\0\0\0\0\0\0\0\0").is_err());
    assert!(from_game(&vec![0u8; 4 * 8192]).is_err() && from_game(&[]).is_err());
}

#[test]
fn code_text_prints_five_characters() {
    // pinned (systems/physics/profiles/classic/cardb/tests/car_codes.rs pins GT2's other car code printers)
    let want = [
        (0x0104_1041, "00000"),
        (0x1E0D_E098, "t2t1n"),
        (0x0B30_0000, "ab---"),
        (0x0000_02CC, "---ab"),
        (0, "-----"),
        (0x3F, "----?"),
        (0x5E0D_E098, "t2t1n"),
        (0xFFFF_FFFF, "?????"),
    ];
    for (n, text) in want {
        assert_eq!(GarageCar::code_text(n), text, "{n:#010x}");
    }
}
