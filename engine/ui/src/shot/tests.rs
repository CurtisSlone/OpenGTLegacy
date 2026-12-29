use super::*;

#[test]
fn names_are_safe_and_numbered() {
    assert_eq!(safe_name("gt2-a222n three/quarter"), "gt2-a222n_three_quarter");
    let dir = std::env::temp_dir().join(format!("engine-ui-shot-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p1 = next_path(&dir, "car");
    assert!(p1.ends_with("car-001.png"));
    save_png(&p1, 2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    assert!(next_path(&dir, "car").ends_with("car-002.png"));
    assert!(save_png(&dir.join("bad.png"), 2, 2, &[0; 4]).is_err());
    // read back as RGBA (written as RGB: alpha 255)
    assert_eq!(load_png(&p1).unwrap(), (2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sheet_places_cells_and_labels() {
    let red = (0..4).flat_map(|_| [255, 0, 0, 255]).collect::<Vec<u8>>();
    let cells = vec![("A1".to_string(), 2, 2, red.clone()), ("B".to_string(), 2, 2, red)];
    let s = sheet(&cells, 2, 10, 10);
    assert_eq!((s.width, s.height), (2 * 16 + 6, 10 + 16 + 12));
    // the first cell's top left is red, the gap is the background
    let px = |x: u32, y: u32| &s.rgba[((y * s.width + x) * 4) as usize..][..3];
    assert_eq!(px(6, 6), [255, 0, 0]);
    assert_eq!(px(0, 0), [24, 24, 28]);
    // the label's first pixel row: "A" has its middle column set
    assert_eq!(px(6 + 2, 6 + 10 + 3), [230, 230, 230]);
}
