use super::*;

#[test]
fn the_shipped_table_reads() {
    let t = Table::parse(FILE).unwrap();
    for d in [Difficulty::Normal, Difficulty::Hard] {
        for l in Level::ALL {
            let f = d.field(Some(l)).unwrap();
            assert!(f.rivals >= 2 && f.most <= t.kits.len() && f.tuned <= 100 && !f.tiers.is_empty(), "{f:?}");
            assert!(f.push.bend <= 100 && (90..100).contains(&f.push.brake), "{f:?}");
        }
    }
    assert!(Level::ALL.into_iter().all(|l| Difficulty::Easy.field(Some(l)).is_none()));
    assert!(t.kits.len() >= 2 && t.about.windows(2).all(|w| w[0] < w[1]), "{:?}", t.about);
    assert!(t.gains.iter().all(|g| g.power < 0.0 && g.weight > 0.0));
    for l in Level::ALL {
        let [n, h] = [Difficulty::Normal, Difficulty::Hard].map(|d| d.field(Some(l)).unwrap());
        assert!(h.front > n.front && h.limit < n.limit && h.push.bend < n.push.bend, "{l:?}");
    }
}

#[test]
fn two_or_three_lead_and_the_others_are_spread_behind() {
    let f = Difficulty::Normal.field(Some(Level::Classic)).unwrap();
    for seed in 0..50 {
        let v = f.laps((100.0, 112.0), None, 9, seed);
        assert_eq!(v, f.laps((100.0, 112.0), None, 9, seed));
        assert!(v.windows(2).all(|w| w[0] < w[1]), "{v:?}");
        assert!((v[0] - 100.0 * (1.0 - f.front)).abs() < 1e-9);
        assert!(v[f.rivals - 1] / v[0] - 1.0 <= f.close + 1e-9);
        assert!(v[f.rivals] / v[0] - 1.0 >= 2.0 * f.close - 1e-9);
        assert!(v[8] / v[0] - 1.0 <= 0.12 * f.last + 1e-9);
    }
    assert_eq!(f.laps((100.0, 112.0), None, 1, 3).len(), 1);
    // where a tuned car is far quicker than the event's own, the field follows it; where it is not, nothing changes
    assert!((f.laps((100.0, 112.0), Some(90.0), 9, 1)[0] - 90.0 * (1.0 + f.limit)).abs() < 1e-9);
    assert_eq!(f.laps((100.0, 112.0), Some(104.0), 9, 1), f.laps((100.0, 112.0), None, 9, 1));
}

#[test]
fn the_quickest_stands_in_front() {
    // the grid places of entries 1 on, as a race numbers them
    for (own, count) in [(5, 5), (5, 9), (9, 9), (5, 3)] {
        let field = lined_up((0..count).collect::<Vec<usize>>(), own);
        let mut places = vec![None; count + 1];
        places[0] = Some(count as u8);
        let have = own.min(count);
        for (k, p) in places.iter_mut().enumerate().skip(1).take(have) {
            *p = Some((have - k) as u8);
        }
        let at = crate::grid::behind(&places, have);
        for (k, quick) in field.iter().enumerate() {
            assert_eq!(usize::from(at[k + 1]), *quick, "{own} of {count}");
        }
    }
}
