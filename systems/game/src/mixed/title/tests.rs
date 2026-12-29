use super::*;

#[test]
fn a_short_list_comes_again_only_when_it_is_used_up() {
    let cars: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
    for seed in 0..20 {
        let p = places(&cars, 5, &mut Dice::new(seed, 3));
        let mut first = p[..3].to_vec();
        first.sort();
        assert_eq!((p.len(), first), (5, cars.clone()));
        assert_ne!(p[3], p[4]);
        assert_eq!(p, places(&cars, 5, &mut Dice::new(seed, 3)));
    }
    assert!(places(&[], 5, &mut Dice::new(1, 3)).is_empty());
}
