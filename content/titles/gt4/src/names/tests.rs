use super::*;

/// An RT03 file with one page `name` of `pairs`.
fn rt03(name: &str, pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut d = b"RT03".to_vec();
    d.extend_from_slice(&[0; 8]);
    d.extend_from_slice(&1u32.to_le_bytes());
    let page_at = d.len();
    d.extend_from_slice(&[0; 16]);
    let pairs_at = d.len();
    d.extend_from_slice(&vec![0; 8 * pairs.len()]);
    let put = |d: &mut Vec<u8>, at: usize, s: &str| {
        let o = d.len() as u32;
        d[at..at + 4].copy_from_slice(&o.to_le_bytes());
        d.extend_from_slice(s.as_bytes());
        d.push(0);
    };
    put(&mut d, page_at, name);
    d[page_at + 4..page_at + 8].copy_from_slice(&(pairs.len() as u32).to_le_bytes());
    d[page_at + 8..page_at + 12].copy_from_slice(&(pairs_at as u32).to_le_bytes());
    d[page_at + 12..page_at + 16].copy_from_slice(b"^^^^");
    for (k, (key, text)) in pairs.iter().enumerate() {
        put(&mut d, pairs_at + 8 * k, key);
        put(&mut d, pairs_at + 8 * k + 4, text);
    }
    d
}

#[test]
fn reads_a_page() {
    let d = rt03(
        "CourseName",
        &[("suzuka", "Suzuka Circuit"), ("r_seattle", "Seattle Circuit Reverse")],
    );
    let m = page(&d, "CourseName").unwrap();
    assert_eq!(m.get("suzuka").map(String::as_str), Some("Suzuka Circuit"));
    assert_eq!(m.len(), 2);
    assert!(page(&d, "CourseNameShort").unwrap().is_empty());
    assert!(page(b"RT01\0\0\0\0", "CourseName").is_err());
    assert!(page(&d[..40], "CourseName").is_err());
    let n = CourseNames {
        regions: vec![("en-US".into(), "x".into(), m)],
        notes: Vec::new(),
    };
    assert_eq!(
        n.names("suzuka"),
        vec![("en-US".to_string(), "Suzuka Circuit".to_string())]
    );
    assert!(n.names("nowhere").is_empty());
}

#[test]
fn reverse_pairs() {
    let codes: Vec<String> = ["seattle", "r_seattle", "r_gone"].map(String::from).to_vec();
    assert_eq!(reverse_of("r_seattle", &codes).as_deref(), Some("seattle"));
    assert_eq!(reverse_of("r_gone", &codes), None);
}
