use super::*;

fn line(distances: &[i32], after: i32) -> AiLineData {
    let nodes = distances.iter().chain([&after]);
    AiLineData {
        count: distances.len(),
        nodes: nodes.map(|&d| AiNode { distance: CourseDistanceQ(d), ..Default::default() }).collect(),
    }
}

#[test]
fn a_place_past_the_last_node_is_the_last_node_s() {
    let l = line(&[10, 20, 30], i32::MAX);
    assert_eq!([0, 10, 11, 30, 31].map(|d| l.node_at(d)), [Some(0), Some(0), Some(1), Some(2), Some(2)]);
    assert_eq!(line(&[], 5).node_at(0), None);
}

#[test]
fn a_lane_that_begins_too_late_begins_earlier() {
    let m = |d: i32| d << 16;
    let of = |first: i32| {
        let mut l = AiLines { course_length: CourseDistanceQ(m(2000)), ..Default::default() };
        l.lines[AiLine::PitLane as usize] = Some(line(&[m(first), m(1700), m(1780), m(1800)], 0));
        l
    };
    let first = |l: &AiLines| l.lines[4].as_ref().unwrap().nodes[0].distance.0;
    let mut l = of(1500);
    assert!(l.earlier_way_in("gt2-s_speed~mod") && first(&l) == m(1400));
    assert_eq!(l.lines[4].as_ref().unwrap().nodes[2].distance.0, m(1770));
    assert!(l.hints.as_ref().is_some_and(|h| h.narrow_lane && !h.in_turn));
    // never before the half lap, where GT2 begins to count a lane
    let mut l = of(1050);
    assert!(l.earlier_way_in("gt2-grindel") && first(&l) == m(1005));
    // and the lanes that work stay as they are
    let mut l = of(1500);
    assert!(!l.earlier_way_in("gt2-laguna") && l == of(1500) && l.hints.is_none());
}

#[test]
fn a_line_without_nodes_is_no_line() {
    use crate::course::{AiNodeDef, Course, CourseSection};
    let t = ClassicTables::default();
    let mut c = Course { length: 100 << 16, sections: vec![CourseSection::default()], ..Default::default() };
    c.ai_lines[6] = Some(Vec::new());
    assert!(!c.has_racing_line());
    let lines = build_from_course(&c, &LineFallback::default(), &t, [0; 10]);
    assert!(lines.lines.iter().all(|l| l.is_none()));
    c.ai_lines[0] = Some(vec![AiNodeDef::default(); 2]);
    assert!(c.has_racing_line());
}
