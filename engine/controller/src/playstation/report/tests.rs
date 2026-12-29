use super::*;
use Link::*;
use Model::*;

const REST: PadSnapshot = PadSnapshot {
    up: false, down: false, left: false, right: false, a: false, b: false, lb: false, rb: false, start: false, lx: 0, ly: 0,
    x: false, y: false, lt: 0, rt: 0, back: false, l3: false, r3: false, rx: 0, ry: 0,
};

/// A report of `model` by `link` with the controls at their documented places: the sticks, then the two button bytes,
/// L2 and R2.
fn report(model: Model, link: Link, kind: Kind, s: [u8; 4], [one, two, l2, r2]: [u8; 4]) -> Vec<u8> {
    let (mut r, sticks, buttons, triggers) = match (model, link, kind) {
        (_, Bluetooth, Kind::Short) => (vec![0x01; 1], 1, 5, 8),
        (DualShock4, Usb, _) => (vec![0x01], 1, 5, 8),
        (DualShock4, Bluetooth, _) => (vec![0x11, 0xC0], 3, 7, 10),
        (_, Usb, _) => (vec![0x01], 1, 8, 5),
        (_, Bluetooth, _) => (vec![0x31, 0x50], 2, 9, 6),
    };
    r.resize(match (link, kind) { (_, Kind::Short) => 10, (Usb, _) => 64, _ => 78 }, 0);
    r[sticks..sticks + 4].copy_from_slice(&s);
    r[buttons..buttons + 2].copy_from_slice(&[one, two]);
    r[triggers..triggers + 2].copy_from_slice(&[l2, r2]);
    if r.len() == 78 { sum(&mut r) }
    r
}

fn sum(r: &mut [u8]) {
    let s = crc32(0xA1, &r[..74]).to_le_bytes();
    r[74..78].copy_from_slice(&s);
}

/// Every way a controller reports.
const WAYS: [(Model, Link, Kind); 9] = [
    (DualSense, Usb, Kind::Full),
    (DualSense, Bluetooth, Kind::Full),
    (DualSense, Bluetooth, Kind::Short),
    (DualSenseEdge, Usb, Kind::Full),
    (DualSenseEdge, Bluetooth, Kind::Full),
    (DualSenseEdge, Bluetooth, Kind::Short),
    (DualShock4, Usb, Kind::Full),
    (DualShock4, Bluetooth, Kind::Full),
    (DualShock4, Bluetooth, Kind::Short),
];

#[test]
fn the_checksum_is_the_usual_one() {
    // the published check value of CRC-32 ("123456789"), its first byte as the seed
    assert_eq!(crc32(b'1', b"23456789"), 0xCBF4_3926);
    // and others from zlib (Python: zlib.crc32(bytes([0xA2]) + bytes(74)), and 0xA1)
    assert_eq!(crc32(0xA2, &[0; 74]), ZLIB_A2);
    assert_eq!(crc32(0xA1, &[0; 74]), ZLIB_A1);
}
const ZLIB_A2: u32 = 0x0EAA90A9;
const ZLIB_A1: u32 = 0xD138DE4F;

#[test]
fn every_button_of_every_report_is_where_it_is_written() {
    type Set = fn(&mut PadSnapshot);
    let buttons: [(u8, u8, Set); 10] = [
        (0x18, 0, |p| p.x = true),
        (0x28, 0, |p| p.a = true),
        (0x48, 0, |p| p.b = true),
        (0x88, 0, |p| p.y = true),
        (8, 0x01, |p| p.lb = true),
        (8, 0x02, |p| p.rb = true),
        (8, 0x10, |p| p.back = true),
        (8, 0x20, |p| p.start = true),
        (8, 0x40, |p| p.l3 = true),
        (8, 0x80, |p| p.r3 = true),
    ];
    for (m, l, k) in WAYS {
        let got = |one, two, l2, r2| read(m, l, &report(m, l, k, [128; 4], [one, two, l2, r2])).unwrap().unwrap();
        assert_eq!(got(8, 0, 0, 0), (REST, k), "{m:?} {l:?}");
        for (one, two, set) in buttons {
            let mut want = REST;
            set(&mut want);
            assert_eq!(got(one, two, 0, 0).0, want, "{m:?} {l:?} {k:?} {one:02x} {two:02x}");
        }
        // L2 and R2 are their travel; their button bits alone are nothing
        assert_eq!(got(8, 0x0C, 0, 0).0, REST);
        assert_eq!(got(8, 0x0C, 7, 255).0, PadSnapshot { lt: 7, rt: 255, ..REST });
    }
}

#[test]
fn the_d_pad_goes_round() {
    let names = ["u", "ur", "r", "dr", "d", "dl", "l", "ul", "", "", "", "", "", "", "", ""];
    for (m, l, k) in WAYS {
        for (hat, want) in names.iter().enumerate() {
            let p = read(m, l, &report(m, l, k, [128; 4], [hat as u8, 0, 0, 0])).unwrap().unwrap().0;
            let got: String = [(p.up, 'u'), (p.down, 'd'), (p.left, 'l'), (p.right, 'r')].iter().filter(|x| x.0).map(|x| x.1).collect();
            assert_eq!(&got, want, "{hat}");
        }
    }
}

#[test]
fn the_sticks_reach_their_ends_and_up_is_up() {
    for (m, l, k) in WAYS {
        let at = |s| {
            let p = read(m, l, &report(m, l, k, s, [8, 0, 0, 0])).unwrap().unwrap().0;
            [p.lx, p.ly, p.rx, p.ry]
        };
        assert_eq!(at([0, 0, 255, 255]), [-32768, 32767, 32767, -32767]);
        assert_eq!(at([255, 255, 0, 0]), [32767, -32767, -32768, 32767]);
        assert_eq!(at([127, 129, 64, 192]), [-256, -258, -16384, -16512]);
    }
    assert!((0..255).all(|v| stick(v) < stick(v + 1)));
}

#[test]
fn a_bad_report_is_an_error() {
    for (m, l, k) in WAYS {
        let r = report(m, l, k, [128; 4], [8, 0, 0, 0]);
        for n in 0..r.len() {
            let e = read(m, l, &r[..n]).unwrap_err();
            let want = if n == 0 { Bad::Empty } else { Bad::Length { id: r[0], has: n, needs: r.len() } };
            assert_eq!(e, want, "{m:?} {l:?} {n}");
        }
        // zeros behind it, as Windows hands over the shorter ones of a device with longer ones
        let mut long = r.clone();
        long.resize(547, 0);
        assert_eq!(read(m, l, &long), read(m, l, &r));
        if r.len() == 78 {
            for (byte, bit) in (1..78).flat_map(|b| (0..8).map(move |i| (b, i))) {
                let mut x = r.clone();
                x[byte] ^= 1 << bit;
                assert!(matches!(read(m, l, &x), Err(Bad::Checksum { .. })), "{byte} {bit}");
            }
        }
    }
    assert_eq!(read(DualSense, Usb, &[0x77; 64]), Err(Bad::Unknown(0x77)));
    assert_eq!(read(DualSense, Bluetooth, &[0x11; 78]), Err(Bad::Unknown(0x11)));
    // whatever comes in, no panic
    let mut n = 12345u32;
    for len in 0..600 {
        let r: Vec<u8> = (0..len).map(|_| { n = n.wrapping_mul(1664525).wrapping_add(1013904223); (n >> 24) as u8 }).collect();
        for (m, l, _) in WAYS {
            for id in [0x01, 0x11, 0x15, 0x31] {
                let mut r = r.clone();
                if let Some(f) = r.first_mut() { *f = id }
                let _ = read(m, l, &r);
            }
        }
    }
}

#[test]
fn a_report_without_controls_says_nothing() {
    let mut r = report(DualShock4, Bluetooth, Kind::Full, [0; 4], [0x28, 0, 0, 0]);
    r[1] = 0x40;
    sum(&mut r);
    assert_eq!(read(DualShock4, Bluetooth, &r), Ok(None));
    assert_eq!(read(DualShock4, Bluetooth, &[0x15; 78]), Ok(None));
}

#[test]
fn the_motors_are_told_as_written() {
    let m = Motors { strong: 0xB4, weak: 0x3C };
    let r = motors(DualSense, Usb, false, m, 3);
    assert_eq!((r.len(), &r[..5]), (48, &[0x02, 0x03, 0, 0x1E, 0x5A][..]));
    assert!(r[5..].iter().all(|b| *b == 0), "no light, sound or trigger is touched");
    let r = motors(DualSenseEdge, Usb, true, m, 0);
    assert_eq!((r.len(), &r[..5]), (48, &[0x02, 0x02, 0, 0x3C, 0xB4][..]));
    assert!(r[5..].iter().enumerate().all(|(i, b)| *b == if i + 5 == 39 { 0x04 } else { 0 }));
    let r = motors(DualShock4, Usb, false, m, 3);
    assert_eq!((r.len(), &r[..6]), (32, &[0x05, 0x01, 0, 0, 0x3C, 0xB4][..]));
    assert!(r[6..].iter().all(|b| *b == 0));
    let r = motors(DualSense, Bluetooth, false, m, 0x13);
    assert_eq!((r.len(), &r[..7]), (78, &[0x31, 0x30, 0x10, 0x03, 0, 0x1E, 0x5A][..]));
    assert!(r[7..74].iter().all(|b| *b == 0));
    // (the sums from zlib over 0xA2 and the 74 bytes)
    assert_eq!(r[74..], u32::to_le_bytes(0x310D66B6));
    let r = motors(DualSense, Bluetooth, true, m, 0x13);
    assert_eq!((&r[..7], r[41]), (&[0x31, 0x30, 0x10, 0x02, 0, 0x3C, 0xB4][..], 0x04));
    assert_eq!(r[74..], u32::to_le_bytes(0x5554DB11));
    // the weakest level is not lost in the older way, and rest is rest
    assert_eq!(motors(DualSense, Usb, false, Motors { strong: 1, weak: 0 }, 0)[3..5], [0, 1]);
    let r = motors(DualShock4, Bluetooth, false, m, 3);
    assert_eq!((r.len(), &r[..8]), (78, &[0x11, 0xC4, 0, 0x01, 0, 0, 0x3C, 0xB4][..]));
    assert!(r[8..74].iter().all(|b| *b == 0));
    assert_eq!(r[74..], u32::to_le_bytes(0x2C7FF298));
}

#[test]
fn the_firmware_says_which_way_the_motors_are_told() {
    let of = |v: u16| { let mut r = vec![0u8; 64]; r[44..46].copy_from_slice(&v.to_le_bytes()); r };
    assert!(DualSense.newer_motors(Some(&of(0x0224))) && DualSense.newer_motors(Some(&of(0x0630))));
    assert!(!DualSense.newer_motors(Some(&of(0x0223))) && !DualSense.newer_motors(None) && !DualSense.newer_motors(Some(&[0x20; 45])));
    assert!(DualSenseEdge.newer_motors(None) && !DualShock4.newer_motors(Some(&of(0x0630))));
}

#[test]
fn one_controller_has_one_address() {
    let mut pairing = [0u8; 20];
    pairing[..7].copy_from_slice(&[0x09, 0x66, 0x55, 0x44, 0x33, 0x22, 0x1A]);
    let a = Some([0x1A, 0x22, 0x33, 0x44, 0x55, 0x66]);
    assert_eq!(address(&pairing), a);
    assert_eq!(address_in("1a2233445566"), a);
    assert_eq!(address_in("1A:22:33:44:55:66"), a);
    for s in ["", "0", "1a22334455", "1a22334455667", "1a223344556g", "000000000000", "ÄÖÜ"] {
        assert_eq!(address_in(s), None, "{s}");
    }
    assert_eq!((address(&[0; 20]), address(&[9, 1, 2])), (None, None));
}

#[test]
fn only_these_controllers_are_read() {
    for (id, m) in [(0x0CE6, DualSense), (0x0DF2, DualSenseEdge), (0x05C4, DualShock4), (0x09CC, DualShock4)] {
        assert_eq!(Model::of(SONY, id), Some(m));
        assert_eq!(Model::of(0x045E, id), None);
    }
    assert_eq!(Model::of(SONY, 0x0268), None, "the DualShock 3");
}
