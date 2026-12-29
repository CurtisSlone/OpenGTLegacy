use super::*;

#[test]
fn lookahead_ramps_to_the_maximum() {
    let ai = AiClassRow {
        lookahead_speed_scale: 81,
        lookahead_min: CourseDistanceQ(10 << 16),
        lookahead_max: CourseDistanceQ(48 << 16),
        ..Default::default()
    };
    assert_eq!(lookahead(&ai, 0), 10 << 16);
    assert_eq!(lookahead(&ai, 1 << 20), 48 << 16);
    let mid = lookahead(&ai, 25000);
    assert!(mid > 10 << 16 && mid < 48 << 16);
}
