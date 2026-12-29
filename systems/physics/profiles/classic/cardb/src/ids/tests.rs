use super::*;

#[test]
fn codes() {
    assert_eq!(CarId::from_code("00000"), Some(CarId::GENERIC));
    let id = CarId::from_code("t2mgn").unwrap();
    assert_eq!(id.code().as_deref(), Some("t2mgn"));
    assert_eq!(CarId::from_code("ab"), CarId::from_code("ab---"));
    assert_eq!(CarId(u32::MAX).code(), None);
}
