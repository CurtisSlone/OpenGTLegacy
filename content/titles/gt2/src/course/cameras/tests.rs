use super::*;

fn le16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn le32(v: &mut Vec<u8>, x: i32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn head(v: &mut Vec<u8>, ty: u16, laps: (u16, u16), hint: u16, range: (i32, i32)) {
    le16(v, ty);
    le16(v, laps.0);
    le16(v, laps.1);
    le16(v, hint);
    le32(v, range.0);
    le32(v, range.1);
}

/// A file with only the tag, the two pointers and a camera table of the given record bodies.
fn file(modulus: u16, recs: &[Vec<u8>], tail_pad: usize) -> Vec<u8> {
    let table = 0x24usize;
    let mut d = vec![0u8; table];
    d[..9].copy_from_slice(b"@(#)GT-PS");
    let mut at = table + 4 + 4 * recs.len();
    let mut t = Vec::new();
    le16(&mut t, recs.len() as u16);
    le16(&mut t, modulus);
    for r in recs {
        le32(&mut t, at as i32);
        at += r.len();
    }
    d.extend_from_slice(&t);
    for r in recs {
        d.extend_from_slice(r);
    }
    d.extend(std::iter::repeat_n(0, tail_pad));
    let ai = d.len();
    d[0x1C..0x20].copy_from_slice(&(table as u32).to_le_bytes());
    d[0x20..0x24].copy_from_slice(&(ai as u32).to_le_bytes());
    d
}

#[test]
fn the_four_kinds_decode() {
    let mut follow = Vec::new();
    head(&mut follow, 0x2000, (1, 2), 7, (100, 900));
    le16(&mut follow, 300);
    le16(&mut follow, 600);
    le32(&mut follow, 25);
    le16(&mut follow, 0);
    le16(&mut follow, 2);
    for p in [[0, 1, 2, 3], [50, 4, 5, 6]] {
        for x in p {
            le32(&mut follow, x);
        }
    }
    let mut fixed = Vec::new();
    head(&mut fixed, 1, (0, 0), 3, (900, 100));
    le32(&mut fixed, 400);
    for x in [10, 20, -30] {
        le32(&mut fixed, x);
    }
    for x in [100i16, -200, 300, 0] {
        le16(&mut fixed, x as u16);
    }
    let mut onboard = Vec::new();
    head(&mut onboard, 2, (1, 1), 0, (0, 50));
    le16(&mut onboard, 9);
    le16(&mut onboard, 216);
    let mut tracking = Vec::new();
    head(&mut tracking, 3, (1, 1), 4, (50, 100));
    le16(&mut tracking, 597);
    le16(&mut tracking, 343);
    le16(&mut tracking, 3276);
    le16(&mut tracking, 0);
    le32(&mut tracking, 0);
    le16(&mut tracking, 1);
    le16(&mut tracking, 1);
    for x in 0..14 {
        le32(&mut tracking, 1000 + x);
    }
    let t = parse(&file(3, &[follow, fixed, onboard, tracking], 0)).expect("parses");
    assert_eq!(t.lap_modulus, 3);
    assert_eq!(t.counts(), [1, 1, 1, 1, 0]);
    let r = &t.records[0];
    assert_eq!((r.type_word, r.kind(), r.lap_first, r.lap_last, r.section_hint, r.start, r.end), (0x2000, 0, 1, 2, 7, 100, 900));
    assert_eq!(
        r.shot,
        TvShot::Follow {
            zoom: [300, 600],
            unread: 25,
            path: CamPath::Linear(vec![
                LinearPoint { length: 0, point: [1, 2, 3] },
                LinearPoint { length: 50, point: [4, 5, 6] }
            ]),
        }
    );
    assert_eq!(
        t.records[1].shot,
        TvShot::Fixed { zoom: 400, eye: [10, 20, -30], angles: [100, -200, 300], pad: 0 }
    );
    assert_eq!(t.records[2].shot, TvShot::OnBoard { view: 9, zoom: 216 });
    assert_eq!(
        t.records[3].shot,
        TvShot::Tracking {
            zoom_high: 597,
            zoom_low: 343,
            scale: 3276,
            unread: (0, 0),
            path: CamPath::Cubic(vec![CubicSegment {
                length: 1000,
                point: [1001, 1002, 1003],
                scale: 1004,
                coef: [[1005, 1006, 1007], [1008, 1009, 1010], [1011, 1012, 1013]],
            }]),
        }
    );
}

#[test]
fn a_body_that_does_not_fill_its_record_stays_bytes() {
    // an on-board record with four bytes more than its kind reads, and a kind GT2 has no camera for
    let mut long = Vec::new();
    head(&mut long, 2, (1, 1), 0, (0, 50));
    le16(&mut long, 9);
    le16(&mut long, 216);
    le32(&mut long, 77);
    let mut odd = Vec::new();
    head(&mut odd, 5, (1, 1), 0, (0, 50));
    le32(&mut odd, 1);
    let t = parse(&file(0, &[long, odd], 0)).expect("parses");
    assert_eq!(t.counts(), [0, 0, 0, 0, 2]);
    assert_eq!(t.records[0].shot, TvShot::Undecoded { body: vec![9, 0, 216, 0, 77, 0, 0, 0] });
    assert_eq!(t.records[1].shot, TvShot::Undecoded { body: vec![1, 0, 0, 0] });
}

#[test]
fn bad_files_are_errors() {
    assert!(parse(b"not a course").is_err());
    let mut d = file(0, &[], 0);
    // the table pointer outside the file
    d[0x1C..0x20].copy_from_slice(&0xFFFFu32.to_le_bytes());
    assert!(parse(&d).is_err());
    // a record that ends before its head does
    let mut short = Vec::new();
    head(&mut short, 2, (1, 1), 0, (0, 50));
    short.truncate(8);
    assert!(parse(&file(0, &[short], 0)).is_err());
}
