use super::*;

fn d(price: Option<u32>, maker: &str, variant_of: Option<&str>) -> Description {
    Description {
        price,
        maker: Some(maker.into()),
        variant_of: variant_of.map(str::to_string),
        ..Description::default()
    }
}

#[test]
fn a_priced_car_of_any_title_is_for_sale_and_the_rest_say_why() {
    let m = Some(1200.0);
    for t in ["gt1", "gt2", "gt3", "gt4"] {
        assert_eq!(sale(t, "x", &d(Some(26_980), "nissan", None), m, None), Sale::For(26_980), "{t}");
        assert_eq!(sale(t, "x", &d(None, "nissan", None), m, None), Sale::Not(NotForSale::NoPrice));
        let zero = if t == "gt4" { NotForSale::NotSold } else { NotForSale::NoPrice };
        assert_eq!(sale(t, "x", &d(Some(0), "nissan", None), m, None), Sale::Not(zero));
        // the rule's price sells it, but for GT4's, which GT4 does not sell
        let rule = Computed { price: 12_000, from: crate::price::From::Twins(vec![]) };
        let got = sale(t, "x", &d(Some(0), "nissan", None), m, Some(&rule));
        assert_eq!(got, if t == "gt4" { Sale::Not(zero) } else { Sale::For(12_000) });
        // (never over a price of its own, nor for a body of another car)
        assert_eq!(sale(t, "x", &d(Some(26_980), "nissan", None), m, Some(&rule)), Sale::For(26_980));
        assert_eq!(sale(t, "x", &d(None, "honda", Some("x")), m, Some(&rule)), Sale::Not(NotForSale::Body));
        // prize cars never, priced or not
        assert_eq!(sale(t, "x", &d(Some(1_000_000), "jay-leno", None), m, None), Sale::Not(NotForSale::Prize));
        assert_eq!(sale(t, "x", &d(None, "nike", None), m, None), Sale::Not(NotForSale::Prize));
        // (but an owned one has its worth)
        assert_eq!(worth(t, &d(Some(1_000_000), "jay-leno", None)), Some(1_000_000));
        assert_eq!(worth(t, &d(Some(0), "honda", None)), None);
        assert_eq!(sale(t, "x", &d(Some(9_000), "honda", Some("x")), m, None), Sale::Not(NotForSale::Body));
        assert_eq!(sale(t, "x", &d(Some(9_000), "honda", None), None, None), Sale::Not(NotForSale::NotDrivable));
    }
    assert_eq!(
        sale("gt4", "gt4-daih0017", &d(Some(9_000), "daihatsu", None), m, None),
        Sale::Not(NotForSale::NotDrivable)
    );
    // the placeholders only in their own title
    assert_eq!(sale("gt1", "x", &d(Some(20_000), "tvr", None), m, None), Sale::Not(NotForSale::Placeholder));
    assert_eq!(sale("gt2", "x", &d(Some(20_000), "tvr", None), m, None), Sale::For(20_000));
    assert_eq!(sale("gt3", "x", &d(Some(10_000_000), "mazda", None), m, None), Sale::Not(NotForSale::Placeholder));
    assert_eq!(sale("gt4", "x", &d(Some(10_000_000), "mazda", None), m, None), Sale::For(10_000_000));
}
