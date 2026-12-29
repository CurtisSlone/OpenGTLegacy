use super::*;

struct Words;

impl Refuse for Words {
    type Error = String;
    fn refuse(&self, fault: Fault) -> String {
        format!("{fault:?}")
    }
}

#[test]
fn the_check_is_zlibs() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

/// The tag of the chunk after seven bytes and two texts.
fn all(b: &[u8]) -> Result<[u8; 4], String> {
    let mut r = Reader::new(b, Words);
    r.arr::<7>()?;
    r.text()?;
    r.text()?;
    Ok(r.chunk()?.0)
}

#[test]
fn fields_come_back_and_short_bytes_are_errors() {
    let mut b = vec![7, 0x34, 0x12, 0x78, 0x56, 0x34, 0x12];
    put_text(&mut b, "road");
    put_text(&mut b, "");
    put_chunk(&mut b, b"ABCD", &[1, 2, 3]);
    let mut r = Reader::new(&b, Words);
    assert_eq!(r.u8(), Ok(7));
    assert_eq!(r.u16(), Ok(0x1234));
    assert_eq!(r.u32(), Ok(0x1234_5678));
    assert_eq!(r.text().as_deref(), Ok("road"));
    assert_eq!(r.text_lossy().as_deref(), Ok(""));
    assert_eq!(r.left(), 11);
    assert_eq!(r.chunk(), Ok((*b"ABCD", &[1u8, 2, 3][..])));
    assert!(r.done());
    assert_eq!(r.u8(), Err("Short { at: 26 }".into()));
    assert_eq!(r.take(usize::MAX), Err("Length { at: 26 }".into()));
    // every cut gives an error, never a panic
    assert_eq!(all(&b), Ok(*b"ABCD"));
    for n in 0..b.len() {
        assert!(all(&b[..n]).is_err(), "{n}");
    }
    // a chunk whose data is cut names its tag; a header that is cut does not
    let mut r = Reader::new(&b[15..b.len() - 1], Words);
    assert_eq!(r.chunk(), Err("Chunk { tag: [65, 66, 67, 68] }".into()));
    let mut r = Reader::new(&b[15..22], Words);
    assert_eq!(r.chunk(), Err("Short { at: 0 }".into()));
}

#[test]
fn text_that_is_not_utf8_is_refused_or_replaced() {
    let b = [2, 0, 0xFF, b'a'];
    assert_eq!(Reader::new(&b, Words).text(), Err("Text".into()));
    assert_eq!(Reader::new(&b, Words).text_lossy().as_deref(), Ok("\u{FFFD}a"));
}

#[test]
fn a_header_is_checked_in_its_order() {
    let f = seal(b"TEST", 2, 9, b"body");
    assert_eq!(f.len(), HEADER + 4);
    let e = open(&f, b"TEST", 2).unwrap();
    assert_eq!((e.version, e.word, e.body()), (2, 9, Ok(&b"body"[..])));
    assert_eq!(open(&f, b"ELSE", 2), Err(Refusal::Magic));
    assert_eq!(open(&f[..3], b"TEST", 2), Err(Refusal::Magic));
    assert_eq!(open(&f[..5], b"TEST", 2), Err(Refusal::Short));
    assert_eq!(open(&f[..11], b"TEST", 2), Err(Refusal::Short));
    // the version is judged before the rest of the header is asked for
    assert_eq!(open(&f[..6], b"TEST", 1), Err(Refusal::Newer { found: 2, reads: 1 }));
    assert_eq!(open(&seal(b"TEST", 0, 0, b""), b"TEST", 2), Err(Refusal::Zero));
    let mut bad = f.clone();
    bad[HEADER] ^= 1;
    assert_eq!(open(&bad, b"TEST", 2).unwrap().body(), Err(Refusal::Check));
    assert_eq!(open(&f[..HEADER + 3], b"TEST", 2).unwrap().body(), Err(Refusal::Check));
    assert_eq!(open(&seal(b"TEST", 1, 0, b""), b"TEST", 2).unwrap().body(), Ok(&b""[..]));
}
