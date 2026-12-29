#[test]
fn a_year_in_a_name() {
    let y = super::year_in;
    assert_eq!(y("NISSAN R33 GT-R '95"), Some(1995));
    assert_eq!(y("Toyota Celica'84"), Some(1984));
    assert_eq!(y("Audi S4 `03 (x)"), Some(2003));
    assert_eq!(y("BLITZ ER34 D1 spec 2004"), Some(2004));
    assert_eq!(y("Toyota 2000GT"), None);
    assert_eq!(y("Peugeot 206 '99 Rally Car"), Some(1999));
    assert_eq!(y("Elise 190"), None);
    assert_eq!(y("ARTA NSX JGTC '2000"), Some(2000));
}
