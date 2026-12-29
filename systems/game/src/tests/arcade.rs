//! Tests of Arcade content on the four installs: imported courses, every listed car, and the censuses.

use super::support::{quiet, roots};
use crate::script::{Options, Run};
use crate::{Game, Session};

/// GT4's Nurburgring with GT3's am0006 loads and draws pictures offscreen with the four installs (`GTL_INSTALLED` =
/// the folder of gt1..gt4, else `~/.cache/gt-legacy/ovol`), on the adapter `GTL_RENDER_ADAPTER` names (software:
/// `GTL_RENDER_ADAPTER=software`). Also a GT3 course, a GT1 course and a GT2 car on a GT4 course.
#[test]
#[ignore = "needs the four installed OVol roots and a render adapter (GTL_INSTALLED, GTL_RENDER_ADAPTER)"]
fn imported_courses_load_and_draw_a_picture() {
    let roots = roots();
    let out = std::env::temp_dir().join(format!("gtl-game-imported-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    // a plain background (the real one is not in git)
    let bg = out.join("bg.png");
    engine_ui::shot::save_png_rgba(&bg, 4, 4, &[40u8; 64]).unwrap();
    let files = menu::MenuFiles {
        game: out.join("no-game"),
        layout: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/menu/gt-menu-v2.json")),
        ui2d_root: out.join("no-ui2d"),
        background: Some(bg),
        ovol_roots: roots.clone(),
        art: Some(out.clone()),
        text: menu::draw::TextMode::Pixel,
    };
    let size = (480, 270);
    let (gfx, layout) = crate::script::Gfx::new(
        &files,
        screens::Screens::new(roots.clone(), out.join("tools")),
        size,
        quiet,
    )
    .expect("renderer and menu");
    let session = Session {
        roots,
        titles: Vec::new(),
        skip_title: true,
        controls: Default::default(),
        ..Default::default()
    };
    let o = Options {
        display_hz: 30,
        size,
        out: out.clone(),
    };
    let mut r = Run::new(Game::new(session, layout), Some(gfx), &o, quiet);
    for (k, (course, car)) in [
        ("gt4-nurburgring", "gt3-am0006"),
        ("gt3-laguna", "gt3-am0006"),
        ("gt1-autumn", "gt1-car-004"),
        ("gt4-nurburgring", "gt2-afc7n"),
    ]
    .iter()
    .enumerate()
    {
        let script = format!(
            "drive {course} car {car}\nwait 1\ndrive-key throttle down\nwait 1\nshot drive{k}\n\
            drive-key throttle up\nkey escape\nwait 0.2\nkey up\nwait 0.1\nkey enter\nwait 0.5\nwait 0.3\n"
        );
        r.script(&script).unwrap_or_else(|e| panic!("{course} with {car}: {e}"));
        let png = out.join(format!("drive{k}.png"));
        let len = std::fs::metadata(&png).map(|m| m.len()).unwrap_or(0);
        assert!(len > 1000, "{course} with {car}: no picture ({len} bytes)");
        println!("{course} with {car}: drawn ({len} bytes)");
    }
    let _ = std::fs::remove_dir_all(&out);
}

/// Every car the Arcade lists starts a free drive (the race build the Arcade's pick runs), drives 300 ticks
/// at full throttle with no NaN and moves at least 5 m, and (an imported car) is seated on GT2's wheels; every car
/// the list leaves out ([`crate::arcade::offered`]) is one the build refuses. The four installs (`GTL_INSTALLED`,
/// else `~/.cache/gt-legacy/ovol`); `GTL_SWEEP_COURSE` the course (default: B-10's own). Prints one line per failure
/// and the counts per title. GT4's two three-wheelers are listed and refused (known, not a failure here).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn arcade_cars_start_a_free_drive() {
    use physics::PhysicsModel;
    let roots = roots();
    let course = std::env::var("GTL_SWEEP_COURSE").ok().filter(|c| !c.is_empty());
    let lists = crate::arcade::Lists::read(&roots);
    let listed: std::collections::BTreeSet<&str> = lists.cars.iter().map(|c| c.id.as_str()).collect();
    let opened: Vec<_> = roots
        .iter()
        .filter_map(|r| ovol::io::Ovol::shared(r).ok().map(|o| (r.clone(), o)))
        .collect();
    let croots: Vec<catalog::Root<'_>> = opened.iter().map(|(p, o)| catalog::Root { path: p, ovol: o }).collect();
    let left_out: Vec<String> = catalog::cars::Installed::read(&croots)
        .cars
        .into_iter()
        .filter(|e| !e.not_in_game && !e.id.starts_with("gt2-") && !crate::arcade::offered(&e.id, e.mass_kg))
        .map(|e| e.id)
        .collect();
    let controls = crate::pad::Controls::default();
    let drive = |id: &str| -> Result<(), String> {
        let req = crate::race::DriveRequest {
            course: course.clone(),
            car: Some(id.to_string()),
            ..Default::default()
        };
        let mut s = crate::race::build(&roots, &req, &controls).map_err(|e| format!("build: {e}"))?;
        let start = s.model.cars().first().map(|c| c.position).ok_or("no car")?;
        for _ in 0..300 {
            let mut inputs = crate::pad::players::PlayerInputs::default();
            inputs[0].drive.throttle = 1.0;
            crate::race::tick(&mut s, &inputs);
            let c = s.model.cars();
            let c = c.first().ok_or("no car")?;
            if !c.speed.is_finite() || c.position.iter().any(|v: &f64| !v.is_finite()) {
                return Err("NaN".into());
            }
        }
        let end = s.model.cars().first().map(|c| c.position).ok_or("no car")?;
        let moved = ((start[0] - end[0]).powi(2) + (start[2] - end[2]).powi(2)).sqrt();
        if moved < 5.0 {
            return Err(format!("moved {moved:.1} m in 300 ticks"));
        }
        if !id.starts_with("gt2-") && s.draw.seat.is_none() {
            return Err("not seated on GT2's wheels".into());
        }
        Ok(())
    };
    let mut counts: std::collections::BTreeMap<&str, (u32, u32)> = Default::default();
    let mut fails = Vec::new();
    for id in &listed {
        let e = counts.entry(id.split('-').next().unwrap_or("")).or_default();
        match drive(id) {
            Ok(()) => e.0 += 1,
            Err(w) => {
                e.1 += 1;
                println!("FAIL {id}: {w}");
                // GT4's two three-wheelers stay listed and refused (an open item: the catalog has no track)
                if !w.contains("a three-wheeler") {
                    fails.push(id.to_string());
                }
            }
        }
    }
    for (t, (ok, bad)) in &counts {
        println!("{t}: {ok} started, {bad} failed");
    }
    let mut refused = 0;
    for id in &left_out {
        match drive(id) {
            Ok(()) => {
                println!("LEFT OUT BUT STARTS {id}");
                fails.push(id.clone());
            }
            Err(_) => refused += 1,
        }
    }
    println!(
        "left out of the list: {}, refused by the build: {refused}",
        left_out.len()
    );
    assert!(fails.is_empty(), "{} cars: {fails:?}", fails.len());
}

/// Every Arcade car's power curve (the picker's graph) with its title: whether it has one, the curve's peak
/// against the catalog's power, a line a car and a count a title (a look, not a gate).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn arcade_power_census() {
    use engine_core::units::whole_hp;
    let roots = roots();
    let lists = crate::arcade::Lists::read(&roots);
    let opened: Vec<(std::path::PathBuf, std::sync::Arc<ovol::io::Ovol>)> = roots
        .iter()
        .filter_map(|r| ovol::io::Ovol::shared(r).ok().map(|o| (r.clone(), o)))
        .collect();
    let classic = opened
        .iter()
        .find_map(|(_, o)| profile_classic::load::ClassicData::read(o).ok());
    // per title: cars, with a curve, the peak within 5 % of the catalog's power
    let mut n = std::collections::BTreeMap::<String, [usize; 3]>::new();
    for c in &lists.cars {
        let curve = crate::arcade::power_curve(&opened, classic.as_ref(), &c.id);
        let e = n.entry(c.title.clone()).or_default();
        e[0] += 1;
        let ratio = curve
            .as_ref()
            .zip(c.power_w)
            .map(|(cv, w)| f64::from(cv.peak_w[0]) / w);
        if curve.is_some() {
            e[1] += 1;
        }
        if ratio.is_some_and(|r| (r - 1.0).abs() <= 0.05) {
            e[2] += 1;
        }
        println!(
            "car\t{}\t{}\t{}\t{:?}\t{:?}\t{:?}",
            c.title,
            c.id,
            curve.as_ref().map_or(0, |cv| cv.points.len()),
            curve.as_ref().map(|cv| whole_hp(f64::from(cv.peak_w[0]))),
            c.power_w.map(whole_hp),
            ratio.map(|r| (r * 1000.0).round() / 1000.0)
        );
    }
    for (t, [all, with, near]) in &n {
        println!("title\t{t}\t{all} cars\t{with} with a curve\t{near} with the peak within 5 % of the catalog's power");
    }
}

/// Every installed course as the catalog lists it (volume, ID, name, layout, surface, reverse of, length) with
/// the Arcade's verdict ([`crate::arcade::left_out`]). The four installs (`GTL_INSTALLED`, else
/// `~/.cache/gt-legacy/ovol`). Prints the census; checks that the Arcade keeps a course of every title and leaves out
/// every course its rule names.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn arcade_course_census() {
    let roots = roots();
    let lists = crate::arcade::Lists::read(&roots);
    let gt2: std::collections::BTreeSet<String> = lists.gt2_arcade.iter().map(|(id, _)| id.clone()).collect();
    let mut kept = std::collections::BTreeMap::<String, usize>::new();
    for e in &lists.courses {
        let base = catalog::courses::base_name(&e.line, lists.courses.iter().map(|c| &c.line));
        let why = crate::arcade::left_out(e, &gt2, base.as_deref());
        if why.is_none() {
            *kept.entry(e.volume.dir().to_string()).or_default() += 1;
        }
        println!(
            "course\t{}\t{}\t{}\t{:?}\t{:?}\t{:?}\t{:?}\t{}",
            e.volume.dir(),
            e.line.id,
            e.name(),
            e.line.layout,
            e.line.surface,
            e.line.reverse_of,
            e.line.length_m.map(|m| m.round()),
            why.unwrap_or("kept")
        );
    }
    println!("kept per title: {kept:?}");
    // the rally courses (GT2's own by its dirt list): Rally's list, left out of the other modes'
    let a = crate::arcade::Arcade::of(lists.clone());
    for c in a.courses.iter().filter(|c| c.rally) {
        println!("rally\t{}\t{}", c.id, c.label);
    }
    let rally = |id: &str| a.courses.iter().find(|c| c.id == id).map(|c| c.rally);
    for (id, want) in [
        ("gt2-pikes", true),
        ("gt3-smtnorth", true),
        ("gt3-smtsouth", true),
        ("gt4-nursnow", true),
        ("gt4-grandcanyon", true),
        ("gt2-laguna", false),
        ("gt3-grandvalley", false),
        ("gt4-suzuka", false),
        ("gt4-nurburgring", false),
    ] {
        assert!(rally(id).is_none_or(|r| r == want), "{id}");
    }
    assert!(a.courses.iter().filter(|c| c.title == "gt1").all(|c| !c.rally));
    for t in ["gt1", "gt2", "gt3", "gt4"] {
        if lists.courses.iter().any(|e| e.volume.dir() == t) {
            assert!(kept.get(t).copied().unwrap_or(0) > 0, "{t}: no course kept");
        }
    }
}

/// A car's year is added once, also when its name holds it before more words (GT4).
#[test]
fn a_car_name_holds_its_year_once() {
    let f = crate::garage::with_year;
    assert_eq!(f("Skyline GT-R", Some(1995)), "Skyline GT-R '95");
    assert_eq!(f("Skyline GT '99", Some(1999)), "Skyline GT '99");
    assert_eq!(f("CL 3.2 Type-S `01", Some(2001)), "CL 3.2 Type-S `01");
    assert_eq!(f("Car `01 Race Car", Some(2001)), "Car `01 Race Car");
    // a number that is not the year, and no year
    assert_eq!(f("Viper '998", Some(1999)), "Viper '998 '99");
    assert_eq!(f("XJ220", None), "XJ220");
}
