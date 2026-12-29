use super::*;

#[test]
fn a_change_is_the_difference() {
    let a = Counts::now();
    add(Stat::MaterialNew, 2);
    let d = Counts::now().since(&a);
    assert!(d.get(Stat::MaterialNew) >= 2);
}
