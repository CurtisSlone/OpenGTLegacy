use super::*;
use crate::gtauto::tests::{part, sale};

#[test]
fn a_cell_says_what_is_in_it() {
    let own = part("turbo", 1, Grade::Tuned, "Shiroku", State::Owned);
    let on = part("turbo", 1, Grade::Tuned, "Shiroku", State::Fitted);
    let sale = sale(part("turbo", 1, Grade::Tuned, "Shiroku", State::ForSale));
    let say = |v: &[&PartRow]| {
        let (w, look) = cell_words(v);
        (w[0].clone(), look)
    };
    assert_eq!(say(&[]), ("-".into(), Look::Dim));
    assert_eq!(say(&[&own]), ("Owned".into(), Look::Own));
    assert_eq!(say(&[&on]), ("ON CAR".into(), Look::On));
    assert_eq!(say(&[&own, &own]), ("2 owned".into(), Look::Own));
    assert_eq!(say(&[&on, &own]), ("ON CAR +1".into(), Look::On));
    assert_eq!(say(&[&sale, &sale]), ("2 for sale".into(), Look::Sale));
    assert_eq!(say(&[&own, &sale]), ("Owned +1".into(), Look::Own));
    assert_eq!(say(&[&sale]), ("5,000".into(), Look::Sale));
    let good = PartRow { for_good: true, ..on.clone() };
    assert_eq!(say(&[&good]).0, "FOR GOOD");
    // a stage not reached yet looks like neither one that is not there nor one that costs too much
    let yet = PartRow { needs: vec![1, 2], state: State::Blocked("Needs Corvane stage 1 and 2 first.".into()), ..sale.clone() };
    assert_eq!(cell_words(&[&yet]), (vec!["Needs 1, 2".to_string(), "Needs 1".to_string()], Look::Yet));
    assert_eq!(cell_words(&[&yet, &yet]).1, Look::Yet);
    let no = PartRow { state: State::Blocked("Not enough credits.".into()), ..sale };
    assert_eq!(say(&[&no]), ("5,000".into(), Look::Dim), "the price of one that cannot be bought now");
}
