use super::*;

#[test]
fn studio_c_is_28640_bytes_at_12_5_percent() {
    let p = preset(STUDIO_C_START, STUDIO_C);
    assert_eq!(p.work_bytes, 28_640);
    assert_eq!(f32::from(DEPTH) / 32768.0, 0.124_969_48);
}

#[test]
fn no_install_falls_back_to_the_table() {
    let (s, from) = boot(&[Path::new("/nonexistent/gtl-reverb")]);
    assert_eq!(s.preset.registers, STUDIO_C);
    assert_eq!(s.depth, [DEPTH; 2]);
    assert!(matches!(from, PresetFrom::Table(_)), "{from:?}");
}
