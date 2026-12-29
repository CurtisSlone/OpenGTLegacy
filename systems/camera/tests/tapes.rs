//! The race cameras ([`camera::race`]) against GT2's integer camera, on the tapes recorded while that camera was
//! still in the tree: each tape's inputs loaded into a
//! race world a frame at a time, the race cameras stepped on it, and every shot and mirror compared with the one
//! kept. The kinds, the cars watched and when a mirror shows must agree exactly; the poses and lenses within a
//! tolerance, reported per scene and per kind of shot.
//!
//! `cargo test --release -p camera --test tapes -- --ignored --nocapture`. `GTL_CAMERA_TAPES`: the tapes' folder
//! (default `~/.cache/gt-legacy/camera-tapes`); `GT2_INSTALLED`: the installed GT2 OVol, for GT2's camera tables
//! (default `~/.cache/gt-legacy/ovol/gt2`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use camera::{ChaseOffset, PlayerView, RaceCameras, RaceSetup};
use race_state::tape::Tape;
use race_state::{RaceWorld, Shot, ShotKind};
use ovol::io::Ovol;
use profile_classic::load::ClassicData;

fn var(k: &str, d: &str) -> PathBuf {
    std::env::var_os(k).map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(d)
    })
}

/// The tolerance, the most a shot may be off: eye meters, axes radians, the lens's numbers. The chase views are
/// held less tightly: GT2's lag spring runs on the physics' heading, which drifts from the drawn car's by up to about
/// a degree (0.6 degrees with the car standing), while the race cameras' spring runs on the drawn car.
fn tolerance(k: ShotKind) -> [f64; 3] {
    match k {
        ShotKind::Chase(_) => [0.25, 0.035, 0.002],
        _ => [0.25, 0.005, 0.002],
    }
}

/// The angle between two matrices' axes: the largest of the three columns'.
fn axes_angle(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> f64 {
    (0..3)
        .map(|j| {
            let (u, v) = ([a[0][j], a[1][j], a[2][j]], [b[0][j], b[1][j], b[2][j]]);
            let dot: f64 = (0..3).map(|i| u[i] * v[i]).sum();
            let n = |x: [f64; 3]| x.iter().map(|c| c * c).sum::<f64>().sqrt();
            (dot / (n(u) * n(v)).max(1e-12)).clamp(-1.0, 1.0).acos()
        })
        .fold(0.0, f64::max)
}

/// The gaps of one shot from the kept one: eye, axes, lens.
fn gaps(got: &Shot, want: &Shot) -> [f64; 3] {
    let eye = (0..3).map(|i| (got.eye[i] - want.eye[i]).powi(2)).sum::<f64>().sqrt();
    let lens = [
        got.fov_y - want.fov_y,
        got.shift[0] - want.shift[0],
        got.shift[1] - want.shift[1],
        got.x_scale - want.x_scale,
        got.lod_zoom - want.lod_zoom,
    ]
    .iter()
    .fold(0.0f64, |m, d| m.max(d.abs()));
    [eye, axes_angle(&got.axes, &want.axes), lens]
}

/// The gaps of one group of shots.
#[derive(Default)]
struct Spread {
    kind: Option<ShotKind>,
    gaps: Vec<[f64; 3]>,
}

impl Spread {
    fn push(&mut self, k: ShotKind, g: [f64; 3]) {
        self.kind = Some(k);
        self.gaps.push(g);
    }

    fn line(&mut self) -> String {
        let n = self.gaps.len();
        let mut out = format!("{n:>5}");
        for (k, unit) in [(0, "m"), (1, "deg"), (2, "")] {
            let mut v: Vec<f64> = self.gaps.iter().map(|g| g[k]).collect();
            v.sort_by(f64::total_cmp);
            let at =
                |q: f64| v[((n - 1) as f64 * q) as usize] * if k == 1 { 180.0 / std::f64::consts::PI } else { 1.0 };
            out += &format!("  {:.4} / {:.4} / {:.4} {unit}", at(0.5), at(0.99), at(1.0));
        }
        out
    }

    fn worst(&self) -> [f64; 3] {
        self.gaps
            .iter()
            .fold([0.0; 3], |m, g| core::array::from_fn(|k| m[k].max(g[k])))
    }
}

fn kind_name(k: ShotKind, mirror: bool, look_back: bool) -> String {
    let base = match k {
        ShotKind::Chase(0) => "chase near".to_string(),
        ShotKind::Chase(_) => "chase far".to_string(),
        ShotKind::OnBoard(_) if mirror => "mirror".to_string(),
        ShotKind::OnBoard(_) => "in car".to_string(),
        ShotKind::FlyBy => "fly-by".to_string(),
        other => format!("{other:?}"),
    };
    if look_back {
        format!("{base}, looking back")
    } else {
        base
    }
}

#[test]
#[ignore = "needs the camera tapes and the installed GT2 OVol"]
fn the_race_cameras_follow_the_integer_camera() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed GT2 OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let t = &data.tables.camera;
    let offset = |c: &profile_classic::camera::ChaseOffset| {
        let (up_m, back_m) = c.meters();
        ChaseOffset { up_m, back_m }
    };
    let setup = RaceSetup::gt2(
        t.chase.each_ref().map(offset),
        t.split_chase.each_ref().map(offset),
        f64::from(t.fov_h[1]),
    );
    let dir = var("GTL_CAMERA_TAPES", ".cache/gt-legacy/camera-tapes");
    let mut failures = Vec::new();
    for name in ["demo", "arcade", "split"] {
        let text = std::fs::read_to_string(dir.join(format!("{name}.tape"))).expect("the tape (run its recorder)");
        let tape = Tape::parse(&text).expect("the tape reads");
        let views = tape.frames[0].views.len();
        let mut world = RaceWorld::new(tape.bodies.len(), views).expect("the world");
        world.course.track = tape.track;
        world.vehicle.body.rows.clone_from(&tape.bodies);
        let mut cams = RaceCameras::new(views, PlayerView::ChaseNear);
        let mut spread: BTreeMap<String, Spread> = BTreeMap::new();
        for (n, f) in tape.frames.iter().enumerate() {
            assert!(f.load(&mut world), "{name} frame {n}: the rows");
            cams.step(&setup, &mut world);
            for (v, want) in f.views.iter().enumerate() {
                let look_back = want.controls.look_back;
                for (mirror, got, want) in [
                    (false, world.camera.shot.rows[v], want.shot),
                    (true, world.camera.mirror.rows[v], want.mirror),
                ] {
                    let (got, want) = match (got, want) {
                        (None, None) => continue,
                        (Some(g), Some(w)) => (g, w),
                        (g, w) => {
                            failures.push(format!("{name} frame {n} view {v}: {g:?} where {w:?}"));
                            continue;
                        }
                    };
                    if (got.kind, got.target) != (want.kind, want.target) || (!mirror && got.cut != want.cut) {
                        failures.push(format!(
                            "{name} frame {n} view {v}: {:?} car {} cut {} where {:?} car {} cut {}",
                            got.kind, got.target, got.cut, want.kind, want.target, want.cut
                        ));
                    }
                    let g = gaps(&got, &want);
                    spread
                        .entry(kind_name(want.kind, mirror, look_back))
                        .or_default()
                        .push(want.kind, g);
                }
            }
        }
        println!("{name}: shots  eye p50 / p99 / most   axes p50 / p99 / most   lens p50 / p99 / most");
        for (k, s) in &mut spread {
            println!("  {k:<26} {}", s.line());
            let [eye, axes, lens] = s.worst();
            let [te, ta, tl] = tolerance(s.kind.unwrap_or(ShotKind::Free));
            if eye > te || axes > ta || lens > tl {
                failures.push(format!(
                    "{name} {k}: most eye {eye:.4} m, axes {axes:.4} rad, lens {lens:.5}"
                ));
            }
        }
    }
    for f in failures.iter().take(40) {
        println!("{f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}
