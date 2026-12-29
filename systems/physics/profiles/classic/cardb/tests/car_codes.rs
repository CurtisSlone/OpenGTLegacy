//! GT2's car code (5 characters of `-0-9a-z`, 6 bits each, the first in the top bits) is packed and printed by
//! several functions that do not agree on every input. This pins what each one gives today, on real codes and on
//! short, long, uppercase and broken ones. The game's two (`race_draw::car_id`, the save garage's `code_text`)
//! and the installer's are pinned in their own crates' tests.

use cardb::CarId;

/// (code, `CarId::from_code`, title-gt2 `rows::car_key`, title-gt2 `classic::packed_car_code`,
/// `vehicle::base::car_code`).
type Pack = (&'static str, Option<u32>, Option<u32>, Option<u32>, Option<u32>);

const PACK: [Pack; 15] = [
    (
        "00000",
        Some(0x01041041),
        Some(0x01041041),
        Some(0x01041041),
        Some(0x01041041),
    ),
    (
        "t2t1n",
        Some(0x1e0de098),
        Some(0x1e0de098),
        Some(0x1e0de098),
        Some(0x1e0de098),
    ),
    (
        "x2wsr",
        Some(0x220e175c),
        Some(0x220e175c),
        Some(0x220e175c),
        Some(0x220e175c),
    ),
    (
        "uv12n",
        Some(0x1f8020d8),
        Some(0x1f8020d8),
        Some(0x1f8020d8),
        Some(0x1f8020d8),
    ),
    (
        "zz02r",
        Some(0x249010dc),
        Some(0x249010dc),
        Some(0x249010dc),
        Some(0x249010dc),
    ),
    (
        "c-30n",
        Some(0x0d004058),
        Some(0x0d004058),
        Some(0x0d004058),
        Some(0x0d004058),
    ),
    (
        "ab---",
        Some(0x0b300000),
        Some(0x0b300000),
        Some(0x0b300000),
        Some(0x0b300000),
    ),
    // short codes: padded with `-` at the end, refused, padded, or packed as they are
    ("ab", Some(0x0b300000), None, Some(0x0b300000), Some(0x000002cc)),
    ("a", Some(0x0b000000), None, Some(0x0b000000), Some(0x0000000b)),
    ("abc", Some(0x0b30d000), None, Some(0x0b30d000), Some(0x0000b30d)),
    ("-", Some(0x00000000), None, Some(0x00000000), Some(0x00000000)),
    ("", None, None, None, None),
    ("abcdef", None, None, None, None),
    // only `CarId` takes uppercase
    ("T2T1N", Some(0x1e0de098), None, None, None),
    ("t2t1!", None, None, None, None),
];

/// (number, `CarId::code`, title-gt2 `rows::car_code`, `vehicle::base::code_text`).
type Text = (u32, Option<&'static str>, &'static str, &'static str);

const TEXT: [Text; 11] = [
    (0x01041041, Some("00000"), "00000", "00000"),
    (0x1e0de098, Some("t2t1n"), "t2t1n", "t2t1n"),
    (0x220e175c, Some("x2wsr"), "x2wsr", "x2wsr"),
    (0x0b300000, Some("ab---"), "ab---", "ab---"),
    (0x0d004058, Some("c-30n"), "c-30n", "c-30n"),
    // `code_text` drops the leading `-` (zero groups) and prints the top bits as a sixth character
    (0x000002cc, Some("---ab"), "---ab", "ab"),
    (0x00000000, Some("-----"), "-----", ""),
    (0x00000041, Some("---00"), "---00", "00"),
    (0x0000003f, None, "----?", "?"),
    (0x5e0de098, None, "t2t1n", "0t2t1n"),
    (0xffffffff, None, "?????", "2?????"),
];

#[test]
fn every_packing_gives_what_it_gave() {
    for (code, id, key, packed, base) in PACK {
        let got = (
            CarId::from_code(code).map(|c| c.0),
            title_gt2::rows::car_key(code),
            title_gt2::classic::packed_car_code(code),
            vehicle::base::car_code(code),
        );
        assert_eq!(got, (id, key, packed, base), "{code:?}");
    }
}

#[test]
fn every_printing_gives_what_it_gave() {
    for (n, id, text, base) in TEXT {
        let got = (
            CarId(n).code(),
            title_gt2::rows::car_code(n),
            vehicle::base::code_text(n),
        );
        assert_eq!(
            got,
            (id.map(str::to_string), text.to_string(), base.to_string()),
            "{n:#010x}"
        );
    }
}
