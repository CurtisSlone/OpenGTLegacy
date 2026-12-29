use super::{RaceSpec, TireScales};

#[test]
fn a_neutral_tire_leaves_the_specs_text_alone() {
    let mut s = RaceSpec::default();
    assert!(s.tire_scales.is_neutral());
    assert!(!format!("{s:?}").contains("tire_scales"));
    s.tire_scales = TireScales::from_factors(1.025, 0.75, 0.5);
    assert!(format!("{s:?}").contains("tire_scales: TireScales { grip: 4198, wear: 3072, cold: 2048 }"));
}
