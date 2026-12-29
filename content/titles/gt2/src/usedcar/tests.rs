use super::*;

/// A file whose every period has maker list 0 with cars 1, 2, 4 and list 5 with car 3.
fn file() -> Vec<u8> {
    let mut blk = vec![0u8; 4 * MAKERS];
    let lists: [(usize, &[(u32, u32)]); 2] = [
        (0, &[(1, 1000 | 0x62 << 24), (2, 2000), (4, 0x00FF_FFFF | 0x37 << 24)]),
        (5, &[(3, 30)]),
    ];
    for (m, list) in lists {
        let off = u16::try_from(blk.len()).unwrap();
        blk[4 * m..4 * m + 2].copy_from_slice(&off.to_le_bytes());
        blk[4 * m + 2..4 * m + 4].copy_from_slice(&u16::try_from(list.len()).unwrap().to_le_bytes());
        for (c, w) in list {
            blk.extend_from_slice(&c.to_le_bytes());
            blk.extend_from_slice(&w.to_le_bytes());
        }
    }
    let mut d = b"UCAR\0\0\0\0".to_vec();
    let base = 8 + 4 * (PERIODS + 1);
    for p in 0..=PERIODS {
        d.extend_from_slice(&u32::try_from(base + p * blk.len()).unwrap().to_le_bytes());
    }
    for _ in 0..PERIODS {
        d.extend_from_slice(&blk);
    }
    d
}

#[test]
fn periods_of_days() {
    assert_eq!(
        (period_of(0), period_of(9), period_of(10), period_of(228)),
        (0, 0, 1, 22)
    );
    assert_eq!((period_of(599), period_of(600), period_of(u32::MAX)), (59, 0, 49));
}

#[test]
fn regions() {
    assert_eq!(Region::of_language(7), Region::PalOther);
    // flags 13: hidden everywhere but the US
    let sold: Vec<bool> = Region::ALL.iter().map(|r| r.sells(13)).collect();
    assert_eq!(sold, [false, true, false, false]);
}

#[test]
fn rows_and_the_region_filter() {
    let r = rows(&file()).unwrap();
    assert_eq!(r.len(), 4 * PERIODS);
    assert_eq!(
        r[0],
        UsedRow {
            period: 0,
            maker: 0,
            car: 1,
            price: 1000,
            color: b'b'
        }
    );
    assert_eq!(
        (r[2].price, r[2].color, r[3].maker, r[7].period),
        (0xFF_FFFF, b'7', 5, 1)
    );
    // car 1 hidden in the US; car 9 (not listed) takes entry 0's flags
    let hide = BTreeMap::from([(1, 2), (2, 0), (3, 0)]);
    let lots = Lots::new(r, hide, 2);
    let us: Vec<u32> = lots.lot(35, Region::Us).iter().map(|x| x.car).collect();
    assert_eq!(
        us,
        [2, 3],
        "order kept, hidden cars dropped, a car with no entry reads entry 0"
    );
    assert_eq!(lots.lot(35, Region::Japan).len(), 4);
    assert!(lots.lot(35, Region::Us).iter().all(|x| x.period == 3));
    assert!(rows(b"XXXX\0\0\0\0").is_err());
    assert!(rows(&file()[..300]).is_err());
}
