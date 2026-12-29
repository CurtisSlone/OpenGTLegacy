use super::*;

#[test]
fn gt3_tags_round_trip() {
    for n in [
        "gt3:day_s0_t001#oc2#m2",
        "gt3:day_s0_t028#bz#m6 brake",
        "gt3:dusk_s3_t001#baz",
        "gt3:plain:lit#sp#gl#m4",
        "gt3:plain:lit#f1.00,0.71",
        "gt3:s10:t066#Gb44zc",
        "gt3:s6:t043#Gb44c",
        "gt3:dusk_s0_t026#bz+lamp unbraked",
        "gt3:day_s1_t018#o#m3",
    ] {
        let t = gt3_tags(n).unwrap_or_else(|| panic!("{n}"));
        assert!(!t.base.contains('#'), "{n}");
    }
    let t = gt3_tags("gt3:s10:t066#Gb44zc").unwrap();
    let gs = t.gs.unwrap();
    assert_eq!(
        gs.mode,
        Some(GsMode::Blend {
            equation: GsBlend::Alpha
        })
    );
    assert!(gs.depth_masked && gs.color_only);
    let t = gt3_tags("gt3:day_s0_t001#oc66#m2 unbraked").unwrap();
    assert_eq!(t.gs.as_ref().unwrap().mode, Some(GsMode::AlphaTest { cutoff: 66 }));
    assert_eq!(t.gs.as_ref().unwrap().material, Some(1));
    assert_eq!(t.when_braking, Some(false));
    assert_eq!(gt3_tags("gt3:plain"), None);
    assert_eq!(gt3_tags("gt4:x#B"), None);
    assert_eq!(gt3_tags("gt3:x#q"), None);
}
