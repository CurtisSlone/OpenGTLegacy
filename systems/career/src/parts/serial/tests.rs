use super::*;

fn a_serial() -> String {
    let body = "CV-NA2-P9B4R7-1-";
    format!("{body}{}", check(body))
}

#[test]
fn a_serial_reads_back() {
    let s = a_serial();
    let (kind, stage, make) = decode(&s).unwrap();
    assert_eq!((kind, stage, make.mods.len()), ("na_tune", 2, 3));
    assert_eq!(serial(kind, stage, &make).as_deref(), Some(s.as_str()));
}

#[test]
fn a_mistyped_serial_is_refused() {
    let s = a_serial();
    let cs: Vec<char> = s.chars().collect();
    for i in (0..cs.len()).filter(|&i| cs[i] != '-') {
        for c in ALPHABET.chars().filter(|&c| c != cs[i]) {
            if matches!((c, cs[i]), ('0', 'Z') | ('Z', '0')) {
                continue;
            }
            let mut t = cs.clone();
            t[i] = c;
            let t: String = t.into_iter().collect();
            assert!(decode(&t).is_err(), "{t}");
        }
    }
}

#[test]
fn wrong_groups_are_errors_not_panics() {
    for s in ["", "-", "----", "CV-NA2-P9-1", "CV-NA2--1-0", "é-é-é-é-é", "CV-NA2-P-1-0", "ZZ-NA2-P9-1-0"] {
        assert!(decode(s).is_err(), "{s}");
    }
    // a chassis brand makes no NA tune
    let body = "BD-NA2-P9-1-";
    assert!(decode(&format!("{body}{}", check(body))).unwrap_err().contains("makes no"));
    // a Tuned part has no trade-off, and no modifier twice
    for body in ["SH-NA2-A9-1-", "SH-NA2-P9P4-1-"] {
        assert!(decode(&format!("{body}{}", check(body))).unwrap_err().contains("modifier"));
    }
}
