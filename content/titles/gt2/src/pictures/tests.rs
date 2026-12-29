use super::*;

#[test]
fn ids_parse_and_print() {
    let p = parse_id("arcade/arc_key_config.tim#0.clut3").expect("id");
    assert_eq!((p.file, p.n, p.clut), ("arcade/arc_key_config.tim", 0, Some(3)));
    let p = parse_id("commonpic#123").expect("id");
    assert_eq!((p.file, p.n, p.clut), ("commonpic", 123, None));
    assert_eq!(make_id("crsobj/a.trp.gz", 17, None), "crsobj/a.trp.gz#17");
    assert_eq!(make_id("x.tim", 0, Some(2)), "x.tim#0.clut2");
    for bad in ["commonpic", "#1", "x#", "x#a", "x#1.clut", "x#1.clutz", "x#-1"] {
        assert!(parse_id(bad).is_err(), "{bad}");
    }
    assert_eq!(source_of("commonpic#1").expect("src"), "gtmenu/commonpic.dat");
    assert_eq!(source_of("page#3").expect("src"), "gtmenu/usa/gtmenudat.dat");
    assert_eq!(source_of("course_map#3").expect("src"), "arcade/course_map");
    assert_eq!(source_of("crsmap/a.tim.gz#0").expect("src"), "crsmap/a.tim.gz");
}

#[test]
fn packs_by_path() {
    assert_eq!(pack_of("carlogo/a-a7rl--.tim"), Some(Pack::Single));
    assert_eq!(pack_of("crsmap/x.tim.gz"), Some(Pack::Single));
    assert_eq!(pack_of("crsobj/x.trp.gz"), Some(Pack::Trp));
    assert_eq!(pack_of("bgsobj/x.bsp.gz"), Some(Pack::Trp));
    assert_eq!(pack_of("bgsobj/x.bso.gz"), None);
    assert_eq!(pack_of("arcade/game_status_files.gz"), Some(Pack::Indexed));
    assert_eq!(pack_of("arcade/arc_topmenu_usa"), Some(Pack::Members));
    assert_eq!(pack_of("gtmenu/fra/iconimg.dat.gz"), Some(Pack::IconImg));
    assert_eq!(pack_of(".crstims.tsd.gz"), Some(Pack::Tsd));
    assert_eq!(pack_of("font/racefont.dat"), Some(Pack::RaceFont));
}

#[test]
fn gt_zip_literals_and_copies() {
    // flags 0b0000_0110: literal 'a', copy 3 from 1 back, copy 4 from 2 back (long form), then literal 'b'
    let src = [0b0000_0110, b'a', 0, 0, 1, 0x80, 1, b'b'];
    assert_eq!(gt_zip(&src, 9).expect("inflate"), b"aaaaaaaab");
    // a copy from before the start is an error, as is running out of input
    assert!(gt_zip(&[1, 0, 5], 4).is_err());
    assert!(gt_zip(&[0, b'x'], 4).is_err());
}

/// A 4-bit TIM with no CLUT: `w` halfwords by `h` rows of `rows`' halfwords.
fn sheet(w: u16, rows: &[Vec<u16>]) -> Tim {
    let d: Vec<u8> = rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    raw_tim(&d, w).expect("block")
}

#[test]
fn sheet_cluts_at_the_bottom() {
    let pixels = vec![0x1234u16; 32];
    let mut clut = vec![0u16; 32];
    for (i, c) in clut.iter_mut().enumerate().take(16).skip(1) {
        *c = 0x8000 | i as u16;
    }
    let t = sheet(32, &[pixels.clone(), pixels.clone(), clut]);
    let (first, cluts) = sheet_cluts(&t).expect("a CLUT row");
    assert_eq!((first, cluts.len()), (2, 1));
    assert_eq!(cluts[0][3], 0x8003);
    // a sheet that is all pixels has none
    assert!(sheet_cluts(&sheet(32, &[pixels.clone(), pixels])).is_none());
    // rendered through it: index 4 of 0x1234 is 4, 3, 2, 1 per halfword
    let p = render(&t, Some(&cluts[0]), first as u32).expect("render");
    assert_eq!((p.width, p.height), (128, 2));
    assert_eq!(&p.rgba[..4], &rgba(0x8004));
}

#[test]
fn color_zero_is_clear() {
    assert_eq!(rgba(0), [0, 0, 0, 0]);
    assert_eq!(rgba(0x8000), [0, 0, 0, 255]);
    assert_eq!(rgba(0x7FFF), [255, 255, 255, 255]);
}

#[test]
fn board_pack_offsets() {
    // 2 words, 2 sets, counts (1, 0, 0, 0, 0): board 1 has id 19 in both sets, board 0 only in one
    let mut d = vec![2, 0, 2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for ids in [[19u16, 19], [5, 19]] {
        d.extend([0u8; 16]);
        for id in ids {
            d.extend(0u16.to_le_bytes());
            d.extend(id.to_le_bytes());
        }
    }
    let (offs, never) = tsd_layout(&d).expect("layout");
    let start = 16 + 2 * 24;
    assert_eq!(
        offs,
        vec![
            start,
            start + 0x640,
            start + 0xE80,
            start + 0x1460,
            start + 0x1920,
            start + 0x1F60
        ]
    );
    assert_eq!(never.into_iter().collect::<Vec<_>>(), vec![6]);
}
