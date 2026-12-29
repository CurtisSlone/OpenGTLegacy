use super::*;

#[test]
fn ids() {
    assert_eq!(part_id("SCUS-94194", "CARINF.DAT"), "gt1-disc-scus94194-carinf-dat");
    assert_eq!(part_id("SCUS-94194", "SCUS_941.94"), "gt1-disc-scus94194-scus-941-94");
    assert_eq!(part_id("SCUS-94194", "MUSIC.DAT.xa"), "gt1-disc-scus94194-music-dat-xa");
    assert_eq!(part_id("SCUS-94194", "MENU_IMG.ARC"), "gt1-disc-scus94194-menu-img-arc");
}
