use super::*;

const R: f64 = 80.0;

fn unit(m: f64) -> i32 {
    (m * NODE).round() as i32
}

/// 400 m straight on, a quarter turn of `r` meters, 200 m on: its nodes and the points two meters apart.
fn bend(r: f64) -> (Vec<Step>, Vec<AiNodeDef>) {
    let turn = r * std::f64::consts::FRAC_PI_2;
    let place = |m: f64| match m {
        m if m < 400.0 => ([0.0, m], 0),
        m if m < 400.0 + turn => {
            let a = (m - 400.0) / r;
            ([r - r * libm::cos(a), 400.0 + r * libm::sin(a)], 1)
        }
        m => ([r + m - 400.0 - turn, 400.0 + r], 2),
    };
    let way = (0..(300.0 + turn / 2.0) as usize)
        .map(|k| k as f64 * STEP_M)
        .map(|d| (d, place(d)))
        .map(|(d, (p, node))| Step { p, node, d, road: true, clear: 5.0, ..Step::default() })
        .collect();
    let nodes = [(0.0, 0.0, 0.0), (0.0, 400.0, r), (r, 400.0 + r, 0.0)]
        .map(|(x, z, r)| AiNodeDef { kind: i32::from(r > 0.0), x: unit(x), z: unit(z), radius: unit(r), heading: 0 });
    (way, nodes.to_vec())
}

#[test]
fn a_walks_bend_has_its_radius() {
    let (way, _) = bend(R);
    assert!((radius(&way, 220) - R).abs() < 1.0, "{}", radius(&way, 220));
    assert!(radius(&way, 100) > 10_000.0);
}

#[test]
fn cars_are_held_before_a_tight_bend_only() {
    let (way, line) = bend(R);
    let out = held_back(&way, &line, 30, 280);
    // the straight's own start stays one, its last 250 m and the 30 the bend is seen over are arcs too wide to see
    assert_eq!((out[0].kind, out[0].radius), (0, 0));
    let held: Vec<_> = out.iter().filter(|l| l.radius == unit(HOLD_RADIUS_M)).collect();
    assert!(!held.is_empty() && held.iter().all(|l| l.kind == 1 && l.z >= unit(400.0 - HOLD_M - EASE_SPAN_M - STEP_M)));
    assert_eq!(out[out.len() - 2..], line[1..]);
    // a bend already on at the entry is one too
    assert!(held_back(&way, &line, 210, 280).iter().any(|l| l.radius == unit(HOLD_RADIUS_M)));
    let (way, line) = bend(EASE_M + 20.0);
    assert_eq!(held_back(&way, &line, 30, 280), line);
}

#[test]
fn bends_are_taken_slower_and_straights_are_not() {
    let (_, line) = bend(R);
    assert_eq!([0, 1, 2].map(|k| slower("gt4-none", &line[k])), [0, (SLOWER * R.sqrt()).round() as u8, 0]);
    assert_eq!(slower("gt4-none", &bend(BEND_M + 20.0).1[1]), 0);
}

#[test]
fn the_slow_part_begins_past_a_tight_bend() {
    // (marks at 0, 1 before the bend; 2, the six boxes and the last three after it)
    let on: Vec<usize> = [20, 150, 152].into_iter().chain((0..6).map(|b| 265 + b * 4)).chain([290, 294, 296]).collect();
    let (way, _) = bend(40.0);
    let [nought, one, ..] = marks_to_bends(&way, &on);
    assert_eq!(nought, 20);
    // (the radius is over 8 m either way: the bend's last points already count as out of it)
    assert!(way[one - 4].node == 1 && way[one + 3].node == 2, "{one}");
    let (way, _) = bend(R);
    assert_eq!(marks_to_bends(&way, &on)[1], on[1]);
}

#[test]
fn a_wide_arc_becomes_straights_on_itself() {
    let (way, line) = bend(R);
    assert_eq!(without_wide_arcs(&way, &line, 10, 280), line);
    let r = 1_200.0;
    let (way, line) = bend(r);
    let out = without_wide_arcs(&way, &line, 10, way.len() - 60);
    assert!(out.len() > line.len() && out.iter().all(|l| l.kind == 0));
    for l in &out[1..out.len() - 1] {
        assert!((apart(at(l), [r, 400.0]) - r).abs() < 0.05);
    }
}

#[test]
fn a_mended_line_is_its_own_courses_alone() {
    let m = &MENDED[0];
    let n = |p: [f64; 2]| AiNodeDef { x: unit(p[0]), z: unit(p[1]), ..Default::default() };
    let line = vec![n([0.0, 0.0]), n(m.from), n(m.to), n([9.0, 0.0])];
    assert_eq!(mended("gt4-none", &line), line);
    let out = mended(m.course, &line);
    assert_eq!(out.len(), line.len() + m.nodes.len());
    assert_eq!(slower(m.course, &out[2]), m.nodes[0].3);
    // a mod's copy of the course has them too
    let copy = format!("{}~mod", m.course);
    assert_eq!((mended(&copy, &line), slower(&copy, &out[2])), (out.clone(), m.nodes[0].3));
}

#[test]
fn a_course_without_a_pit_road_says_so_and_stays_as_it_is() {
    let mut c = Course { length: 1000 << 16, ..Default::default() };
    let none = |_: &mut [AiNodeDef], _: bool| {};
    assert!(lane("gt4-none", &mut c, &none).is_err());
    c.ai_lines[3] = Some(vec![AiNodeDef::default(); 4]);
    c.ai_lines[4] = Some(vec![AiNodeDef::default(); 5]);
    assert!(lane("gt4-none", &mut c, &none).is_err_and(|e| e.contains("5 marks")));
    assert_eq!((c.ai_lines[3].as_ref().map(Vec::len), &c.pit_nodes), (Some(4), &None));
}
