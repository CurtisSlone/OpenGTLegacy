use super::*;

#[test]
fn keep_shows_the_selected_row() {
    // above the screen, below it, on it
    assert_eq!(keep(5, 2, 20, 6), 2);
    assert_eq!(keep(0, 9, 20, 6), 4);
    assert_eq!(keep(3, 5, 20, 6), 3);
    // held to the last screenful, and to 0 when all rows fit
    assert_eq!(keep(18, 19, 20, 6), 14);
    assert_eq!(keep(2, 1, 4, 6), 0);
    assert_eq!(keep(0, 0, 0, 6), 0);
}

#[test]
fn keep_is_follow_with_two_ifs_and_the_clamp_form() {
    for vis in 1..5 {
        for n in 1..9 {
            for top in 0..9 {
                for sel in 0..n {
                    let mut two = top;
                    if sel < two {
                        two = sel;
                    }
                    if sel >= two + vis {
                        two = sel + 1 - vis;
                    }
                    assert_eq!(follow(top, sel, vis), two);
                    let clamped = top.clamp((sel + 1).saturating_sub(vis), sel).min(n.saturating_sub(vis));
                    assert_eq!(keep(top, sel, n, vis), clamped);
                }
            }
        }
    }
}

#[test]
fn wheel_stays_in_the_list() {
    assert_eq!(wheel(3, 1, 20, 6), 2);
    assert_eq!(wheel(3, -3, 20, 6), 6);
    assert_eq!(wheel(1, 5, 20, 6), 0);
    assert_eq!(wheel(12, -9, 20, 6), 14);
    assert_eq!(wheel(0, -2, 4, 6), 0);
}

#[test]
fn rows_and_points() {
    let rows = Rows { x: 440.0, top: 344.0, bottom: 980.0, w: 680.0, h: 96.0, step: 104.0 };
    assert_eq!(rows.vis(), 6);
    let r = rows.rects(2, 5);
    assert_eq!(r.len(), 3);
    assert_eq!(r[0], (2, [440.0, 344.0, 680.0, 96.0]));
    assert_eq!(r[2], (4, [440.0, 552.0, 680.0, 96.0]));
    assert!(inside(r[0].1, (440.0, 344.0)));
    assert!(!inside(r[0].1, (1120.0, 344.0)));
    assert!(!inside(r[0].1, (500.0, 440.0)));
    assert!(rows.rects(7, 5).is_empty());
}

#[test]
fn cursor_and_words() {
    assert_eq!(cursor(false, Some((1.0, 2.0)), true), None);
    assert_eq!(cursor(true, None, true), None);
    assert_eq!(cursor(true, Some((1.0, 2.0)), false), Some(((1.0, 2.0), false)));
    assert_eq!(cars_word(1), "1 car");
    assert_eq!(cars_word(0), "0 cars");
}
