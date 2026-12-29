use super::*;

#[test]
fn the_sheets_are_premultiplied_and_empty_at_every_edge() {
    for kind in [PuffKind::Smoke, PuffKind::Dust] {
        let s = cloud_sheet(kind);
        assert_eq!(
            (s.width, s.height, s.rgba.len()),
            (2 * IMAGE, 2 * IMAGE, (4 * IMAGE * IMAGE * 4) as usize)
        );
        let mut covered = 0;
        for px in s.rgba.chunks(4) {
            assert!(px[0] <= px[3] && px[0] == px[1] && px[1] == px[2], "{px:?}");
            if px[3] > 64 {
                covered += 1;
            }
        }
        assert!(
            covered > (IMAGE * IMAGE / 2) as usize,
            "{kind:?}: {covered} texels covered"
        );
        // each image's border row and column are clear
        for i in 0..4u32 {
            let (ox, oy) = ((i % 2) * IMAGE, (i / 2) * IMAGE);
            for t in 0..IMAGE {
                for (x, y) in [
                    (ox + t, oy),
                    (ox, oy + t),
                    (ox + t, oy + IMAGE - 1),
                    (ox + IMAGE - 1, oy + t),
                ] {
                    assert_eq!(s.rgba[((y * 2 * IMAGE + x) * 4 + 3) as usize], 0);
                }
            }
        }
    }
}

#[test]
fn a_puff_blends_between_its_ticks() {
    let p = Puff {
        at: [[0.0; 3], [2.0, 4.0, 6.0]],
        radius: [1.0, 2.0],
        cover: [0.0, 0.5],
        angle: [0.0, 1.0],
        ..Puff::default()
    };
    assert_eq!(p.at(0.0), ([0.0; 3], 1.0, 0.0, 0.0));
    assert_eq!(p.at(0.5), ([1.0, 2.0, 3.0], 1.5, 0.25, 0.5));
    assert_eq!(p.at(2.0), ([2.0, 4.0, 6.0], 2.0, 0.5, 1.0));
}

#[test]
fn the_hash_is_fixed() {
    assert_eq!(hash3(1, 2, 3), hash3(1, 2, 3));
    assert_ne!(hash3(1, 2, 3), hash3(1, 2, 4));
    let u = unit(u32::MAX);
    assert!((0.0..1.0).contains(&u));
}
