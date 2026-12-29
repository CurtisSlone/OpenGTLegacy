use super::*;

#[test]
fn names() {
    assert_eq!(bank_name("engine/10014.es"), Some((10014, BankRole::Engine)));
    assert_eq!(bank_name("engine/10014_n0.es"), Some((10014, BankRole::Normal0)));
    assert_eq!(bank_name("engine/10014_t3.es"), Some((10014, BankRole::Turbo3)));
    assert_eq!(bank_name("engine/ene_n.es"), None);
    assert_eq!(bank_name("engine/10014_x0.es"), None);
    assert_eq!(bank_name("engine/10014_n4.es"), None);
    assert_eq!(bank_name("carobj/10014.es"), None);
}
