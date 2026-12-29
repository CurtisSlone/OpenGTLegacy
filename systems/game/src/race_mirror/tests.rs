use super::*;

/// GT2's window at the HUD's whole scale, centered across, under the top of the HUD's area.
#[test]
fn the_window_sits_top_center_at_the_huds_scale() {
    // 320 x 240: GT2's own place
    assert_eq!(rect(320, 240), Some([100, 20, 120, 32]));
    // 960 x 540: scale 2, the HUD's top at min(0.035 x 540, 30) = 18
    assert_eq!(rect(960, 540), Some([360, 58, 240, 64]));
    // 1920 x 1080: scale 4, top min(37.8, 60) = 37
    assert_eq!(rect(1920, 1080), Some([720, 117, 480, 128]));
    assert_eq!(rect(100, 100), None);
}

/// Level 2 forced (a car's last when it has fewer), the wheels by distance, no shadow.
#[test]
fn mirror_cars_are_gt2s_level_two() {
    assert_eq!(
        pick(3.0, 3, 0),
        CarPick {
            level: Some(2),
            wheels: Some(0),
            shadow: false
        }
    );
    assert_eq!(pick(20.0, 3, 0).wheels, Some(2));
    assert_eq!(pick(30.0, 3, 0).wheels, None);
    assert_eq!(pick(3.0, 3, 3).wheels, None);
    assert_eq!(pick(3.0, 1, 0).level, Some(0));
}

/// The picture flipped left-right, the black frame over its edge.
#[test]
fn the_picture_is_flipped_and_framed() {
    let q = quads([360, 58, 240, 64], TextureId::from_raw(1), 480, 128);
    assert_eq!(q.len(), 5);
    assert_eq!(q[0].uvs[0], [480.0, 0.0]);
    assert_eq!(q[0].uvs[1], [0.0, 0.0]);
    // the top bar: 2 GT2 pixels at scale 2
    assert_eq!(q[1].pts[0], [360.0, 58.0]);
    assert_eq!(q[1].pts[3], [600.0, 62.0]);
    assert!(q[1..].iter().all(|b| b.texture.is_none() && b.colors == [[0; 3]; 4]));
}
