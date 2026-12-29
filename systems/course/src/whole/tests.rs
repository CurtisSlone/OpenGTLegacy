use crate::course::{Course, CoursePoint, FROM_ABOVE, Lookup};
use crate::fixtures::chain;

const M: i32 = 65536;

fn whole(mut c: Course) -> Course {
    c.lookup = Lookup::Whole;
    c
}

fn pt(x: f64, h: f64, z: f64) -> CoursePoint {
    CoursePoint {
        x: (x * M as f64) as i32,
        y: (h * M as f64) as i32,
        z: (z * M as f64) as i32,
    }
}

/// A bridge: section 20's road (18 sections from section 2 along the chain) 8 m over section 2's.
#[test]
fn stacked_crossover() {
    let gt2 = chain(&[(20, 20.0, 0.0, 8.0)]);
    let c = whole(gt2.clone());
    let p = pt(25.0, 0.5, 5.0);
    // GT2's rule from section 2 sees only the lower road (section 20 is out of its reach)
    let g = gt2.probe(2, p);
    assert_eq!((g.surface, g.height), (2, 0));
    // the whole course: the level nearest the car
    let lo = c.probe(2, p);
    assert_eq!((lo.surface, lo.height, lo.section), (2, 0, 2));
    let hi = c.probe(2, pt(25.0, 8.6, 5.0));
    assert_eq!((hi.surface, hi.height, hi.section), (0, 8 * M, 2));
    // from above (no car height): the section nearest the located one along the chain, so the hint decides
    let mut hint = 2u16;
    assert_eq!(
        c.probe_height(&mut hint, (25.0 * 4096.0) as i32, (-5.0 * 4096.0) as i32),
        0
    );
    let fa = c.probe_in(20, CoursePoint { y: FROM_ABOVE, ..p });
    assert_eq!(fa.height, 8 * M);
    // (the walls' height band is tested in physics, `classic::course` tests: the wall test is physics')
}

/// A road joining far along the lap: section 30's road (12 sections back from section 2) beside section 2's.
#[test]
fn far_apart_join() {
    let gt2 = chain(&[(30, 20.0, 10.0, 0.0)]);
    let c = whole(gt2.clone());
    let p = pt(25.0, 0.5, 15.0);
    // GT2's rule from section 2: no face (section 30 is 12 sections away)
    assert_eq!(gt2.probe(2, p).surface, 7);
    let h = c.probe(2, p);
    assert_eq!((h.surface, h.height, h.section), (2, 0, 2));
    // and the lap's own road is still found where both are
    assert_eq!(c.probe(2, pt(25.0, 0.5, 5.0)).surface, 2);
    // overlapping pieces of one level: the one in the section nearest the located one along the chain
    let o = whole(chain(&[(30, 20.0, 2.0, 0.0)]));
    let q = o.probe(2, pt(25.0, 0.5, 5.0));
    assert_eq!(q.surface, 2, "section 2's own face, not section 30's");
    let q = o.probe(30, pt(25.0, 0.5, 5.0));
    assert_eq!(q.section, 2, "the probe's section is the located one, as GT2's");
    // nothing anywhere: GT2's miss
    let m = c.probe(2, pt(25.0, 0.5, 40.0));
    assert_eq!((m.surface, m.shade, m.height), (7, 4, 0x7FFF_FFFF));
}

/// With the flag off the probe is GT2's (`800283FC`'s 17 lookups) on every point of the synthetic course, and
/// the whole rule finds the same face wherever only one face is under the point.
#[test]
fn flag_off_is_gt2s_rule() {
    let gt2 = chain(&[(20, 20.0, 0.0, 8.0), (30, 20.0, 10.0, 0.0)]);
    assert_eq!(gt2.lookup, Lookup::Gt2);
    let c = whole(gt2.clone());
    let mut same = 0;
    for xi in 0..80 {
        for zi in 0..5 {
            let p = pt(xi as f64 * 5.0 + 1.3, 0.5, zi as f64 * 5.0 - 2.7);
            let hint = gt2.locate(0, p);
            let a = gt2.probe_in(hint, p);
            // GT2's own search, written out here
            let s = &gt2.sections[hint as usize];
            let mut want = s.find_face(p).map(|f| (hint, f));
            let (mut x, mut y) = (s.prev, s.next);
            for _ in 0..8 {
                if want.is_some() {
                    break;
                }
                want = gt2.sections[x as usize]
                    .find_face(p)
                    .map(|f| (x, f))
                    .or_else(|| gt2.sections[y as usize].find_face(p).map(|f| (y, f)));
                x = gt2.sections[x as usize].prev;
                y = gt2.sections[y as usize].next;
            }
            match want {
                Some((ws, wf)) => {
                    assert_eq!(a.height, gt2.sections[ws as usize].face_height(wf, p));
                    assert_eq!(a.surface, gt2.sections[ws as usize].faces[wf as usize].surface);
                    if c.faces_under(p, &mut ()).len() == 1 && c.probe_in(hint, p) == a {
                        same += 1;
                    }
                }
                None => assert_eq!((a.surface, a.height), (7, 0x7FFF_FFFF)),
            }
        }
    }
    assert!(same > 100, "{same}");
}
