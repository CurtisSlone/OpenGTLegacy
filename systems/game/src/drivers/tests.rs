use super::*;

#[test]
fn a_mix_is_dealt_whole_and_by_the_seed() {
    for h in [Hall::Open, Hall::Amateur, Hall::Professional, Hall::Master, Hall::LongRaces] {
        let m = Mix::of(h).unwrap();
        assert_eq!(m.0.iter().sum::<u8>(), 5, "{h:?}");
        let s = m.deal(5, 7);
        for (k, style) in Style::ALL.into_iter().enumerate() {
            assert_eq!(s.iter().filter(|x| **x == style).count(), usize::from(m.0[k]));
        }
        assert_eq!(s, m.deal(5, 7));
    }
    let m = Mix::of(Hall::Master).unwrap();
    assert!((0..20).any(|k| m.deal(5, k) != m.deal(5, k + 1)));
    assert_eq!(m.deal(3, 1).len(), 3);
    assert_eq!(m.deal(11, 1).len(), 11);
}

#[test]
fn the_styles_word_goes_round() {
    let mut s = Dealt { styles: Mix([1, 1, 2, 1]).deal(5, 3), push: Push::default() };
    assert_eq!(word(&s).len(), 5);
    assert_eq!(parse(&word(&s)), Ok(s.clone()));
    s.push = Push { bend: 70, brake: 92 };
    assert!(word(&s).ends_with("@70,92"));
    assert_eq!(parse(&word(&s)), Ok(s));
    for bad in ["cbx", "cb@70", "cb@70,x", "cb@170,90"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}
