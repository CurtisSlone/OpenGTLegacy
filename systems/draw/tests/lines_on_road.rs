//! Every AI line of every installed course against the road and the walls, in three dimensions
//! ("some cut through walls and the floor where the road turns and changes elevation"). A line is drawn
//! from point to point ([`GuideLine::points`](draw::GuideLine)); here it is walked every meter and compared with the
//! road under it, found again from the record's triangles and not by the guide's own lookup. GT2's courses are the control.
//!
//! `cargo test --release -p draw --test lines_on_road -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder with the
//! installs (default `~/.cache/gt-legacy/ovol`). `LINES_OUT`: a file for the whole table. Read only.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::course::Physics;
use ovol::models::records::race_lines::RaceLines;
use draw::CourseGuide;

/// The overlay raises its bands this much: a line deeper under the road than that is not seen.
const LIFT_M: f64 = 0.25;
const CELL_M: f64 = 8.0;

type P3 = [f64; 3];

fn cell(x: f64, z: f64) -> (i32, i32) {
    ((x / CELL_M).floor() as i32, (z / CELL_M).floor() as i32)
}

/// The record's road and walls by place.
struct Ground {
    tris: Vec<[P3; 3]>,
    walls: Vec<[P3; 2]>,
    at: HashMap<(i32, i32), (Vec<u32>, Vec<u32>)>,
}

impl Ground {
    fn new(p: &Physics) -> Ground {
        let m = |v: [i32; 3]| v.map(|c| f64::from(c) * p.unit_m);
        let tri = |t: &[u32; 3]| -> Option<[P3; 3]> {
            let [a, b, c] = t.map(|i| p.road_points.get(i as usize).map(|&v| m(v)));
            Some([a?, b?, c?])
        };
        let tris: Vec<_> = p.road_tris.iter().filter_map(tri).collect();
        let walls: Vec<_> = p.walls.iter().map(|w| [m(w.a), m(w.b)]).collect();
        let mut at: HashMap<(i32, i32), (Vec<u32>, Vec<u32>)> = HashMap::new();
        let mut put = |ps: &[P3], k: u32, wall: bool| {
            let of = |f: fn(f64, f64) -> f64, i: usize| ps.iter().map(|q| q[i]).reduce(f).unwrap_or(0.0);
            let (lo, hi) = (cell(of(f64::min, 0), of(f64::min, 2)), cell(of(f64::max, 0), of(f64::max, 2)));
            for x in lo.0..=hi.0.min(lo.0 + 400) {
                for z in lo.1..=hi.1.min(lo.1 + 400) {
                    let e = at.entry((x, z)).or_default();
                    if wall { &mut e.1 } else { &mut e.0 }.push(k);
                }
            }
        };
        tris.iter().enumerate().for_each(|(k, t)| put(t, k as u32, false));
        walls.iter().enumerate().for_each(|(k, w)| put(w, k as u32, true));
        Ground { tris, walls, at }
    }

    /// The heights of every road over (x, z), rising.
    fn levels(&self, x: f64, z: f64) -> Vec<f64> {
        let mut out = Vec::new();
        for &k in self.at.get(&cell(x, z)).map_or(&[][..], |e| &e.0) {
            let [a, b, c] = self.tris[k as usize];
            let det = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
            if det.abs() < 1e-9 {
                continue;
            }
            let u = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / det;
            let v = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / det;
            if u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6 {
                out.push(u * a[1] + v * b[1] + (1.0 - u - v) * c[1]);
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 0.02);
        out
    }

    /// Whether the way from `p` to `q` crosses a wall standing at that height: its foot no more than 1.5 m below or over.
    fn crosses(&self, p: P3, q: P3) -> bool {
        let side = |a: P3, b: P3, c: P3| (b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0]);
        let mut near: Vec<u32> = Vec::new();
        for c in [cell(p[0], p[2]), cell(q[0], q[2])] {
            near.extend(self.at.get(&c).map_or(&[][..], |e| &e.1));
        }
        near.iter().any(|&k| {
            let [a, b] = self.walls[k as usize];
            let (s, t) = (side(a, b, p), side(a, b, q));
            let (u, v) = (side(p, q, a), side(p, q, b));
            if s * t >= 0.0 || u * v >= 0.0 {
                return false;
            }
            let y = a[1] + (b[1] - a[1]) * (u / (u - v));
            let on = p[1] + (q[1] - p[1]) * (s / (s - t));
            (y - on).abs() < 1.5
        })
    }
}

/// What a line does over the road.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    meters: usize,
    /// Meters with no road of the record under them.
    no_road: usize,
    /// The deepest under the road and the highest over it, and how many meters lie deeper than the band's lift.
    under: f64,
    over: f64,
    hidden: usize,
    /// Meters on another road than the one the line runs on: more than 2 m off it and within 0.3 m of another.
    other_road: usize,
    /// Places where the height steps by more than a meter between neighboring meters.
    jumps: usize,
    walls: usize,
    /// Where the worst of these is.
    at: P3,
}

/// The line through `points` every meter, as drawn.
fn every_meter(points: &[[f32; 3]]) -> Vec<P3> {
    let mut out = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0].map(f64::from), w[1].map(f64::from));
        let n = (a[0] - b[0]).hypot(a[2] - b[2]).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k as f64 / n as f64)));
    }
    out
}

fn measure(g: &Ground, points: &[[f32; 3]]) -> Seen {
    let way = every_meter(points);
    let levels: Vec<Vec<f64>> = way.iter().map(|p| g.levels(p[0], p[2])).collect();
    let mut s = Seen { meters: way.len(), ..Seen::default() };
    // the road the line runs on: followed both ways from a place with one road only
    let one = |l: &Vec<f64>| l.first().zip(l.last()).is_some_and(|(a, b)| b - a < 0.5);
    let Some(from) = levels.iter().position(one) else { return s };
    let mut road = vec![None; way.len()];
    for dir in [1isize, -1] {
        let mut last = levels[from][0];
        let mut k = from as isize;
        while (0..way.len() as isize).contains(&k) {
            let l = &levels[k as usize];
            if let Some(&y) = l.iter().min_by(|a, b| (*a - last).abs().total_cmp(&(*b - last).abs())) {
                last = y;
                road[k as usize] = Some(y);
            }
            k += dir;
        }
    }
    let mut worst = 0.0;
    for k in 0..way.len() {
        let mut bad: f64 = 0.0;
        match road[k] {
            None => s.no_road += 1,
            Some(y) => {
                let d = way[k][1] - y;
                s.under = s.under.max(-d);
                s.over = s.over.max(d);
                s.hidden += usize::from(d < -LIFT_M);
                s.other_road += usize::from(d.abs() > 2.0 && levels[k].iter().any(|l| (l - way[k][1]).abs() < 0.3));
                bad = d.abs();
            }
        }
        if let Some(next) = way.get(k + 1) {
            s.jumps += usize::from((next[1] - way[k][1]).abs() > 1.0);
            s.walls += usize::from(g.crosses(way[k], *next));
        }
        if bad > worst {
            (worst, s.at) = (bad, way[k]);
        }
    }
    s
}

#[test]
#[ignore = "needs the installed OVol roots (GTL_OVOL_ROOT)"]
fn the_lines_lie_on_the_road() {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let root = std::env::var_os("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(home);
    let key = |id: &str, kind: Kind| Key { id: id.to_string(), kind: kind.tag(), sub: 0 };
    let mut table = String::from("course\tline\tmeters\tno_road\tunder_m\tover_m\thidden\tother_road\tjumps\twalls\tx\ty\tz\n");
    let mut wrong = Vec::new();
    let mut sums: BTreeMap<String, (usize, Seen)> = BTreeMap::new();
    for t in ["gt1", "gt2", "gt3", "gt4"] {
        let o = Ovol::open(&root.join(t)).unwrap_or_else(|e| panic!("{t}: {e}"));
        let mut ids: Vec<String> = Vec::new();
        for (_, c) in o.read_each::<Catalog>(&key(CATALOG_ID, Kind::Catalog)) {
            ids.extend(c.unwrap().courses.into_iter().map(|l| l.id));
        }
        for id in ids {
            let Some(p) = o.read_record::<Physics>(&key(&id, Kind::Physics)) else { continue };
            let ground = Ground::new(&p.unwrap());
            let g = CourseGuide::from_course(&o, &id).unwrap();
            let r = o.read_record::<RaceLines>(&key(&id, Kind::RaceLines)).map(Result::unwrap);
            let opponents = r.is_some_and(|r| r.opponents);
            let of = |w: &'static str| move |l| (w, l);
            for (whose, l) in g.lines.iter().map(of("disc")).chain(g.raced.iter().map(of("raced"))) {
                let s = measure(&ground, &l.points);
                table += &format!(
                    "{id}\t{whose} {}\t{}\t{}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{}\t{:.0}\t{:.1}\t{:.0}\n",
                    l.kind, s.meters, s.no_road, s.under, s.over, s.hidden, s.other_road, s.jumps, s.walls, s.at[0], s.at[1], s.at[2]
                );
                // racing and passing lines (the others are the pit's and the side to pass on). One that leaves the road goes
                // straight on, over whatever is there: GT2's and GT1's license tests
                if matches!(l.kind, 0 | 1 | 2 | 6) {
                    if s.no_road == 0 && (s.under > 0.5 || s.over > 0.6 || s.jumps + s.other_road > 0) {
                        wrong.push(format!("{id} {whose} line {}: not on its road: {s:?}", l.kind));
                    }
                    if whose == "raced" && opponents && (s.no_road > 1 || s.walls > 0) {
                        wrong.push(format!("{id} line {}: the opponents' way leaves the road or crosses a wall: {s:?}", l.kind));
                    }
                }
                let (n, a) = sums.entry(format!("{t} {whose}")).or_default();
                *n += 1;
                a.meters += s.meters;
                a.no_road += s.no_road;
                a.under = a.under.max(s.under);
                a.over = a.over.max(s.over);
                a.hidden += s.hidden;
                a.other_road += s.other_road;
                a.jumps += s.jumps;
                a.walls += s.walls;
            }
        }
    }
    if let Some(f) = std::env::var_os("LINES_OUT") {
        std::fs::write(f, &table).unwrap();
    }
    for (t, (n, s)) in &sums {
        println!("{t}: {n} lines, {s:?}");
    }
    for t in ["gt1", "gt3", "gt4"].iter().filter(|t| !sums.contains_key(&format!("{t} raced"))) {
        println!("{t}: this install has no finished racing lines: only the disc's were looked at");
    }
    assert!(wrong.is_empty(), "{} lines:\n{}", wrong.len(), wrong.join("\n"));
}
