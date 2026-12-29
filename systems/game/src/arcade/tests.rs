use super::*;

fn car(id: &str, t: &str, maker: &str, kw: f64) -> Pick {
    Pick {
        id: id.into(),
        title: t.into(),
        label: id.into(),
        maker: maker.into(),
        maker_name: maker.into(),
        power_w: Some(kw * 1000.0),
        ..Pick::default()
    }
}

fn course(id: &str, t: &str, name: &str) -> CoursePick {
    CoursePick {
        id: id.into(),
        title: t.into(),
        label: name.into(),
        length_m: Some(3000.0),
        ..CoursePick::default()
    }
}

fn dirt(id: &str, t: &str, name: &str) -> CoursePick {
    CoursePick {
        surface: Some("Dirt"),
        rally: true,
        ..course(id, t, name)
    }
}

fn arcade() -> Arcade {
    let mut cars = vec![
        car("gt2-ccrcn", "gt2", "chevrolet", 250.0),
        car("gt2-ufc9n", "gt2", "nissan", 200.0),
        car("gt1-a", "gt1", "mazda", 150.0),
        car("gt1-b", "gt1", "honda", 180.0),
        car("gt3-c", "gt3", "audi", 300.0),
    ];
    for k in 0..12 {
        cars.push(car(&format!("gt4-x{k:02}"), "gt4", "toyota", 100.0 + k as f64));
    }
    Arcade::new(
        cars,
        vec![
            course("gt1-autumn", "gt1", "Autumn Ring"),
            course("gt2-laguna", "gt2", "Laguna Seca Raceway"),
            course("gt2-roma", "gt2", "Rome Circuit"),
            course("gt4-deepforest", "gt4", "Deep Forest Raceway"),
            dirt("gt3-smtnorth", "gt3", "Smokey Mountain"),
            dirt("gt2-no_name_dirt", "gt2", "Smokey Mountain North"),
        ],
    )
}

use MenuAction::{Back, ButtonX, ButtonY, Move, PageNext, PagePrev, Select, Start};

/// A garage car shows its own figures (its parts on) in the list, the sorts, the card and the grid; the same
/// model on another tab, and a garage car whose figures are not known, show the rated ones.
#[test]
fn a_garage_car_shows_its_own_figures() {
    let look = |w: Option<f64>, kg: Option<f64>| menu::arcade::Look {
        power_w: w,
        mass_kg: kg,
        ..Default::default()
    };
    let mut a = arcade();
    // rated: gt1-b 180 kW, gt2-ufc9n 200 kW; the Honda tuned past the Nissan
    let home = vec![(0, "gt2-ufc9n".into()), (1, "gt1-b".into())];
    a.set_home(home, vec![look(None, Some(1400.0)), look(Some(400_000.0), Some(900.0))]);
    a.owned = Some(1);
    a.car = a.cars.iter().position(|c| c.id == "gt1-b");
    let own = power_text(400_000.0);
    let rated = power_text(200_000.0);
    let fact = |i: &CardItem, l: &str| i.facts.iter().find(|f| f.0 == l).map(|f| f.1.clone());
    let card = a.shot().car.unwrap();
    assert_eq!(fact(&card, "Power"), Some(own.clone()));
    assert_eq!(fact(&card, "Weight"), Some(mass_text(900.0, a.units)));
    a.grid = true;
    let rows = a.shot().grid.unwrap().rows;
    assert_eq!(rows.iter().find(|r| r.you).unwrap().value, own);
    a.grid = false;
    a.open(PickKind::Car);
    let order = |a: &mut Arcade, sort: usize| {
        a.picker.as_mut().unwrap().sort = sort;
        a.refilter();
        let p = a.shot().picker.unwrap();
        p.items.iter().map(|i| (i.id.clone(), i.right.clone())).collect::<Vec<_>>()
    };
    assert_eq!(order(&mut a, 3), [("gt1-b".into(), own.clone()), ("gt2-ufc9n".into(), rated.clone())]);
    assert_eq!(order(&mut a, 4)[0].0, "gt2-ufc9n", "the heavier first");
    a.picker.as_mut().unwrap().tab = 1;
    let all = order(&mut a, 3);
    assert!(all.iter().all(|(_, r)| *r != own), "{all:?}");
}

#[test]
fn the_card_starts_on_laguna_and_needs_a_car() {
    let mut a = arcade();
    assert_eq!(a.course_pick().unwrap().id, "gt2-laguna");
    assert_eq!(a.spot, Spot::Start);
    assert!(!a.shot().ready);
    assert_eq!(a.apply(Select, 0.0), Outcome::Stay);
    assert!(a.note.as_deref().unwrap().contains("car"));
    assert_eq!(a.apply(Start, 0.0), Outcome::Stay);
    // a garage gives the current car
    a.set_home(vec![(3, "gt1-b".into()), (0, "gt2-ufc9n".into())], Vec::new());
    assert_eq!((a.car_pick().unwrap().id.as_str(), a.owned), ("gt1-b", Some(3)));
    assert!(a.shot().ready);
    // A on START RACE: the starting grid, the player alone in a time trial; GO drives
    assert_eq!(a.mode, Mode::SingleRace);
    a.mode = Mode::TimeTrial;
    a.apply(Select, 0.0);
    let g = a.shot().grid.unwrap();
    assert_eq!(g.rows.len(), 1);
    assert!(g.rows[0].you);
    assert_eq!(
        a.apply(Select, 0.0),
        Outcome::Drive {
            car: "gt1-b".into(),
            course: "gt2-laguna".into(),
            owned: Some(3),
            mode: crate::race::RaceMode::TimeTrial,
        }
    );
    assert!(!a.grid);
    assert!(a.shot().info.unwrap().starts_with("Last time: Laguna Seca Raceway"));
}

/// GHOST: a Time Trial and a Rally have the Ghost chip: it asks the game to switch the ghost and shows the
/// game's setting. A Single Race has none, and the focus never rests where it was.
#[test]
fn a_time_trial_and_a_rally_have_the_ghost_chip() {
    let mut a = arcade();
    a.set_home(vec![(0, "gt1-b".into())], Vec::new());
    let labels = |a: &Arcade| a.chips().iter().map(|c| c.label.clone()).collect::<Vec<_>>();
    assert_eq!(labels(&a), ["Physics", "Laps", "Rivals"]);
    for m in [Mode::TimeTrial, Mode::Rally] {
        a.set_mode(m);
        a.ghost = crate::ghost::GhostShow::BestLap;
        a.spot = Spot::Chip(GHOST_CHIP);
        assert_eq!(a.apply(Select, 0.0), Outcome::SwitchGhost);
        let c = a.chips().pop().unwrap();
        assert_eq!((c.label.as_str(), c.value.as_str(), c.on), ("Ghost", "Best lap", true));
        a.ghost = crate::ghost::GhostShow::Off;
        assert_eq!(a.chips()[GHOST_CHIP].value, "Off");
    }
    // Y brings a Single Race back with the focus on the Ghost chip: the last chip there is
    a.last = Some(Setup {
        mode: Mode::SingleRace,
        course: Some("gt2-roma".into()),
        car: None,
        owned: None,
    });
    a.apply(ButtonY, 0.0);
    assert_eq!((a.mode, a.spot), (Mode::SingleRace, Spot::Chip(2)));
    a.apply(Move(Dir::Right), 0.0);
    assert_eq!(a.spot, Spot::Start);
    a.apply(Move(Dir::Left), 0.0);
    assert_eq!(a.spot, Spot::Chip(2));
}

/// The rally courses are Rally's only, and each kind of mode keeps its own course on the card.
#[test]
fn rally_courses_are_listed_under_rally_only() {
    let mut a = arcade();
    a.car = Some(0);
    let ids = |a: &mut Arcade| {
        a.open(PickKind::Course);
        let s = a.shot().picker.unwrap();
        a.picker = None;
        (s.info, s.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>())
    };
    let road = ["gt1-autumn", "gt2-laguna", "gt2-roma", "gt4-deepforest"];
    assert_eq!(ids(&mut a), ("4 courses".into(), road.map(String::from).to_vec()));
    a.script("course gt2-roma", 0.0).unwrap();
    assert!(a.script("course gt3-smtnorth", 0.0).unwrap_err().contains("a rally course"));
    a.script("mode rally", 0.0).unwrap();
    assert_eq!(a.course_pick().unwrap().id, "gt2-no_name_dirt");
    let rally = ["gt3-smtnorth", "gt2-no_name_dirt"];
    assert_eq!(ids(&mut a), ("2 rally courses".into(), rally.map(String::from).to_vec()));
    assert!(a.script("course gt2-roma", 0.0).is_err());
    a.script("course gt3-smtnorth", 0.0).unwrap();
    // the same mode again changes nothing; the road modes share their course
    a.script("mode rally", 0.0).unwrap();
    assert_eq!(a.course_pick().unwrap().id, "gt3-smtnorth");
    a.script("mode time", 0.0).unwrap();
    assert_eq!(a.course_pick().unwrap().id, "gt2-roma");
    a.script("mode single", 0.0).unwrap();
    assert_eq!(a.course_pick().unwrap().id, "gt2-roma");
    a.script("mode rally", 0.0).unwrap();
    match a.script("go", 0.0).unwrap() {
        Outcome::Drive { course, mode, .. } => {
            assert_eq!((course.as_str(), mode), ("gt3-smtnorth", crate::race::RaceMode::Rally))
        }
        o => panic!("{o:?}"),
    }
    // no rally course installed: Rally says so
    let mut b = Arcade::new(a.cars.clone(), vec![course("gt1-autumn", "gt1", "Autumn Ring")]);
    b.car = Some(0);
    b.script("mode rally", 0.0).unwrap();
    assert_eq!((b.course, b.shot().ready), (None, false));
    assert_eq!(b.apply(Start, 0.0), Outcome::Stay);
    assert!(b.note.as_deref().unwrap().contains("No rally course"));
    b.script("mode time", 0.0).unwrap();
    assert!(b.shot().ready);
}

#[test]
fn split_screen_opens_its_lobby_and_the_card_moves() {
    let mut a = arcade();
    a.spot = Spot::Mode(3);
    let before = a.mode;
    assert!(matches!(a.apply(Select, 0.0), Outcome::Lobby { before: b, .. } if b == before));
    a.apply(Move(Dir::Left), 0.0);
    assert_eq!(a.spot, Spot::Mode(2));
    a.apply(Move(Dir::Down), 0.0);
    assert_eq!(a.spot, Spot::Car);
    a.apply(Move(Dir::Left), 0.0);
    assert_eq!(a.spot, Spot::Course);
    // Left from the left edge: the side menu
    assert_eq!(a.apply(Move(Dir::Left), 0.0), Outcome::Leave);
    a.apply(Move(Dir::Down), 0.0);
    assert_eq!(a.spot, Spot::Chip(0));
    assert_eq!(a.apply(Select, 0.0), Outcome::SwitchPhysics);
    for _ in 0..a.chip_count() {
        a.apply(Move(Dir::Right), 0.0);
    }
    assert_eq!(a.spot, Spot::Start);
    assert_eq!(a.apply(Back, 0.0), Outcome::Leave);
}

/// G6: Single Race's chips change its laps and level, its grid asks the game for rivals, Y rerolls, and the
/// drive carries the mode; the seed moves on after the race.
#[test]
fn single_race_chips_grid_and_drive() {
    use crate::race::{Level, RaceMode};
    let mut a = arcade();
    a.car = Some(0);
    a.spot = Spot::Mode(0);
    a.apply(Select, 0.0);
    assert_eq!(a.mode, Mode::SingleRace);
    a.spot = Spot::Chip(1);
    a.apply(Select, 0.0);
    assert_eq!(a.laps, 3);
    a.apply(ButtonX, 0.0);
    a.apply(ButtonX, 0.0);
    a.apply(ButtonX, 0.0);
    assert_eq!(a.laps, 99);
    a.apply(Select, 0.0);
    assert_eq!(a.laps, 1);
    // a point-to-point course is one run; the laps set come back on a circuit
    a.laps = 5;
    let k = a.course.unwrap();
    let was = a.courses[k].layout.replace(CourseLayout::PointToPoint);
    a.apply(Select, 0.0);
    a.apply(ButtonX, 0.0);
    assert_eq!((a.laps, a.race_laps(), a.chips()[1].value.as_str()), (5, 1, "1"));
    a.courses[k].layout = was;
    assert_eq!((a.race_laps(), a.chips()[1].value.as_str()), (5, "5"));
    a.laps = 1;
    a.spot = Spot::Chip(2);
    a.apply(Select, 0.0);
    assert_eq!(a.level, Level::Difficult);
    a.spot = Spot::Start;
    assert_eq!(a.apply(Select, 0.0), Outcome::Grid);
    a.show_grid(Ok(vec![("gt2-x".into(), "X".into())]));
    assert!(a.grid);
    let seed = a.seed;
    assert_eq!(a.apply(ButtonY, 0.0), Outcome::Grid);
    assert_ne!(a.seed, seed);
    let seed = a.seed;
    match a.apply(Select, 0.0) {
        Outcome::Drive { mode, .. } => assert_eq!(
            mode,
            RaceMode::Single {
                laps: 1,
                level: Level::Difficult,
                seed
            }
        ),
        o => panic!("{o:?}"),
    }
    assert_ne!(a.seed, seed);
    assert!(a.rivals.is_empty());
    // a course with no line: the grid does not open, the note says why
    a.spot = Spot::Start;
    a.apply(Select, 0.0);
    a.show_grid(Err("no line".into()));
    assert!(!a.grid);
    assert_eq!(a.note.as_deref(), Some("no line"));
}

#[test]
fn the_course_picker_tabs_sorts_and_chooses() {
    let mut a = arcade();
    a.spot = Spot::Course;
    a.apply(Select, 0.0);
    let s = a.shot().picker.unwrap();
    assert!(!s.cars);
    assert_eq!(s.tabs.iter().map(|t| t.count).collect::<Vec<_>>(), [4, 1, 2, 0, 1]);
    // the highlight is on the card's course
    assert_eq!(s.sel, Some(1));
    // RB skips GT3 (no courses)
    a.apply(PageNext, 0.0);
    a.apply(PageNext, 0.0);
    assert_eq!(a.picker.as_ref().unwrap().tab, 2);
    a.apply(PageNext, 0.0);
    assert_eq!(a.picker.as_ref().unwrap().tab, 4);
    a.apply(PagePrev, 0.0);
    // a row: the name with the length at its right, then title, layout and surface
    let s = a.shot().picker.unwrap();
    assert_eq!((s.items[1].right.as_str(), s.items[1].sub.as_str()), ("1.86 mi", "GT2"));
    assert_eq!(s.preview.unwrap().name, "Laguna Seca Raceway");
    a.apply(Move(Dir::Down), 0.0);
    a.apply(Select, 0.0);
    assert!(a.picker.is_none());
    assert_eq!(a.course_pick().unwrap().id, "gt2-roma");
    assert_eq!(a.spot, Spot::Course);
    // B closes the picker with nothing changed
    a.apply(Select, 0.0);
    a.apply(Move(Dir::Up), 0.0);
    a.apply(Back, 0.0);
    assert_eq!(a.course_pick().unwrap().id, "gt2-roma");
    // the sort chip: up from the first row, A turns it (Name), Down back to the rows
    a.script("open course", 0.0).unwrap();
    for _ in 0..5 {
        a.apply(Move(Dir::Up), 0.0);
    }
    assert!(a.picker.as_ref().unwrap().on_sort);
    assert_eq!(a.hints()[0], (CROSS.to_string(), "Next order".to_string()));
    a.apply(Select, 0.0);
    let s = a.shot().picker.unwrap();
    assert_eq!(s.sort.value, "Name");
    assert!(s.sort_focus);
    assert_eq!(s.items[0].name, "Autumn Ring");
    assert_eq!(s.items[1].name, "Deep Forest Raceway");
    a.apply(Move(Dir::Down), 0.0);
    assert!(!a.picker.as_ref().unwrap().on_sort);
}

#[test]
fn the_car_picker_rows_and_the_garage_tab() {
    let mut a = arcade();
    a.set_home(vec![(0, "gt3-c".into()), (1, "gt9-gone".into())], Vec::new());
    a.spot = Spot::Car;
    a.apply(Select, 0.0);
    let s = a.shot().picker.unwrap();
    // the garage car opens the GARAGE tab: one car (the uninstalled one left out)
    assert_eq!(s.tabs[0].count, 1);
    assert!(s.tabs[0].on);
    assert!(s.items[0].garage && s.items[0].chosen);
    // a row: the name with the power at its right, then maker, title (and year, drive when known)
    assert_eq!((s.items[0].right.as_str(), s.items[0].sub.as_str()), ("402 hp", "audi / GT3"));
    assert_eq!(s.power.as_deref(), Some("402 hp"));
    assert_eq!(s.preview.unwrap().badge.as_deref(), Some("GARAGE"));
    // X and Y do nothing in the picker (no grid, no search)
    a.apply(ButtonX, 0.0);
    a.apply(ButtonY, 0.0);
    assert_eq!(a.shot().picker.unwrap().items.len(), 1);
    a.apply(PageNext, 0.0);
    assert_eq!(a.shot().picker.unwrap().total, 17);
    a.apply(Move(Dir::Down), 0.0);
    a.apply(Move(Dir::Down), 0.0);
    a.apply(Select, 0.0);
    assert_eq!((a.car_pick().unwrap().id.as_str(), a.owned), ("gt1-a", None));
    // the steps the search and the grid had are gone
    a.script("open car", 1.0).unwrap();
    assert!(a.script("search honda", 0.0).is_err());
    assert!(a.script("view list", 0.0).is_err());
}

#[test]
fn a_torque_curve_walks_to_power() {
    let e = ovol::models::records::spec::Engine {
        torque_curve: Some(vec![[1000.0, 100.0], [4000.0, 300.0], [7000.0, 200.0], [8000.0, 100.0]]),
        rev_limit_rpm: Some(7050.0),
        ..Default::default()
    };
    let c = torque_walk(&e).unwrap();
    assert_eq!(c.points.first().unwrap()[0], 1000.0);
    // up to the rev limit, between the points
    assert_eq!(c.points.last().unwrap()[0], 7050.0);
    assert_eq!(c.points.len(), 62);
    assert_eq!(c.peak_nm, [300.0, 4000.0]);
    // power = torque x rpm x 2 pi / 60: 300 N.m at 4000 rpm is 125.7 kW; the peak is later
    let at4k = c.points.iter().find(|p| p[0] == 4000.0).unwrap();
    assert!((at4k[1] - 125_663.7).abs() < 1.0, "{at4k:?}");
    assert!(c.peak_w[1] > 4000.0 && c.peak_w[0] > at4k[1]);
    // no curve, or one point only: none
    assert!(torque_walk(&ovol::models::records::spec::Engine::default()).is_none());
    let one = ovol::models::records::spec::Engine {
        torque_curve: Some(vec![[1000.0, 100.0]]),
        ..Default::default()
    };
    assert!(torque_walk(&one).is_none());
}

#[test]
fn the_rows_move_and_scroll() {
    let mut a = arcade();
    a.script("open car", 0.0).unwrap();
    a.script("tab gt4", 0.0).unwrap();
    assert_eq!(a.shot().picker.unwrap().total, 12);
    for _ in 0..7 {
        a.apply(Move(Dir::Down), 0.0);
    }
    let p = a.picker.as_ref().unwrap();
    assert_eq!((p.sel, p.top), (7, 2));
    let s = a.shot().picker.unwrap();
    assert_eq!((s.first, s.sel, s.items.len()), (2, Some(5), LIST_ROWS));
    assert_eq!(s.items[5].id, "gt4-x07");
    for _ in 0..9 {
        a.apply(Move(Dir::Down), 0.0);
    }
    let p = a.picker.as_ref().unwrap();
    assert_eq!((p.sel, p.top), (11, 6));
    a.apply(Move(Dir::Up), 0.0);
    assert_eq!(a.picker.as_ref().unwrap().sel, 10);
    // sort by power: the most first
    a.script("sort power", 0.0).unwrap();
    assert_eq!(a.shot().picker.unwrap().items[0].id, "gt4-x11");
}

#[test]
fn the_last_setup_and_the_script_steps() {
    let mut a = arcade();
    assert!(a.script("go", 0.0).is_err());
    a.script("car gt1-a", 0.0).unwrap();
    a.script("course gt4-deepforest", 0.0).unwrap();
    assert!(a.script("course gt2-speed", 0.0).is_err());
    a.script("mode time", 0.0).unwrap();
    a.script("start", 0.0).unwrap();
    assert!(a.grid);
    let d = a.script("go", 0.0).unwrap();
    assert_eq!(
        d,
        Outcome::Drive {
            car: "gt1-a".into(),
            course: "gt4-deepforest".into(),
            owned: None,
            mode: crate::race::RaceMode::TimeTrial,
        }
    );
    a.script("car gt3-c", 0.0).unwrap();
    a.script("course gt2-roma", 0.0).unwrap();
    // Y on the card: the last setup again
    a.apply(ButtonY, 0.0);
    assert_eq!(a.car_pick().unwrap().id, "gt1-a");
    assert_eq!(a.course_pick().unwrap().id, "gt4-deepforest");
    assert!(matches!(a.script("mode split", 0.0), Ok(Outcome::Lobby { before: Mode::TimeTrial, .. })));
    a.script("mode time", 0.0).unwrap();
    assert!(a.script("tab gt1", 0.0).is_err());
    a.script("open course", 0.0).unwrap();
    a.script("tab gt4", 0.0).unwrap();
    assert_eq!(a.shot().picker.unwrap().total, 1);
    a.script("close", 0.0).unwrap();
    assert!(a.picker.is_none());
    // the dump line
    let d = format!("{a:?}");
    assert!(
        d.starts_with("Arcade { mode: TimeTrial, course: Some(\"gt4-deepforest\"), car: Some(\"gt1-a\")"),
        "{d}"
    );
}

#[test]
fn the_car_view_waits_for_the_highlight_to_rest() {
    let mut a = arcade();
    a.script("car gt1-a", 2.0).unwrap();
    assert_eq!(a.shot().car_since, 2.0);
    a.script("open car", 3.0).unwrap();
    // the highlight on the card's car: the same car, no new time
    assert_eq!(a.shot().car_since, 2.0);
    a.apply(Move(Dir::Down), 4.0);
    assert_eq!(a.shot().car_since, 4.0);
}

fn entry(dir: &str, id: &str, name: &str) -> catalog::courses::Entry {
    use ovol::models::records::catalog::{CourseLine, SourceFacts};
    catalog::courses::Entry {
        root: 0,
        volume: ovol::models::container::volume::VolumeName::ALL
            .into_iter()
            .find(|v| v.dir() == dir)
            .unwrap(),
        line: CourseLine {
            id: id.into(),
            names: vec![("en-US".into(), name.into())],
            length_m: None,
            layout: None,
            surface: None,
            reverse_of: None,
            source: SourceFacts {
                edition_of: None,
                region: None,
            },
        },
    }
}

/// The two courses without a finish are off the list, and a recording from before that has them.
#[test]
fn courses_without_a_finish_are_not_offered() {
    let now = crate::pad::Controls::default();
    assert!(offers("gt4-laguna", &now) && offers("gt1-special-stage-city", &now));
    let then = crate::pad::Controls { generation: 4, own_courses: false, ..Default::default() };
    assert!(!offers("gt1-special-stage-city", &then));
    for id in NO_FINISH {
        assert!(!offers(id, &now) && offers(id, &then), "{id}");
        assert!(!offers(&format!("{id}~mod"), &now), "{id} of a mod");
    }
}

/// A mod's courses come last, with its name, where the game's own course of the code is; a new one by its code.
#[test]
fn a_mods_courses_go_after_the_games_own() {
    let of = |id: &str, name: &str, stock: Option<&str>| {
        let mut e = entry(&id[..3], id, name);
        e.line.source.edition_of = stock.map(str::to_string);
        e
    };
    let courses = vec![
        of("gt1-autumn", "AUTUMN RING", None),
        of("gt1-autumn~m", "AUTUMN RING", Some("gt1-autumn")),
        of("gt2-laguna", "Laguna Seca Raceway", None),
        of("gt2-laguna~m", "Laguna Seca Raceway", Some("gt2-laguna")),
        of("gt2-circle30~m", "L_circle30", Some("gt2-circle30")),
        of("gt2-2p_rome~m", "Rome", Some("gt2-2p_rome")),
        of("gt2-lic_x~m", "X", None),
        of("gt2-tahiti_d_new~m", "Tahiti", None),
    ];
    let labels = courses.iter().filter(|e| e.line.id.contains('~')).map(|e| (e.line.id.clone(), "Mod".into())).collect();
    let a = Arcade::of(Lists {
        cars: Vec::new(),
        courses,
        gt2_arcade: vec![("gt2-laguna".into(), false)],
        rally: BTreeSet::from(["gt2-tahiti_d_new~m".to_string()]),
        snow: BTreeSet::new(),
        labels,
    });
    let ids: Vec<(&str, bool)> = a.courses.iter().map(|c| (c.id.as_str(), c.rally)).collect();
    let want = ["gt1-autumn", "gt2-laguna", "gt1-autumn~m", "gt2-laguna~m", "gt2-tahiti_d_new~m"];
    assert_eq!(ids, want.map(|i| (i, i.contains("tahiti"))));
    assert_eq!((a.courses[1].edition.clone(), a.courses[3].edition.clone()), (None, Some("Mod".to_string())));
    assert_eq!(a.course_item(&a.courses[3]).badge.as_deref(), Some("Mod"));
}

/// The course rule (ARCADE2): license and test courses are left out, and GT2's courses its Arcade does not list.
#[test]
fn test_and_license_courses_are_left_out() {
    let gt2: BTreeSet<String> = ["gt2-laguna".to_string(), "gt2-speed".to_string()].into();
    let out = |dir: &str, id: &str, name: &str| left_out(&entry(dir, id, name), &gt2, None);
    assert_eq!(
        out("gt3", "gt3-l-laguna1", "Laguna Seca Test Section"),
        Some("license course")
    );
    assert_eq!(out("gt1", "gt1-autumn-license", "L_A-2"), Some("license course"));
    assert_eq!(out("gt2", "gt2-circle30", "L_circle30"), Some("license course"));
    // (an install without the lists: every GT2 course is kept, its license courses still go)
    let none = |id: &str, name: &str| left_out(&entry("gt2", id, name), &BTreeSet::new(), None);
    assert_eq!((none("gt2-apex", "Apricot Hill"), none("gt2-circle30", "L_circle30")), (None, Some("license course")));
    assert_eq!(out("gt1", "gt1-speed", "TEST COURSE"), Some("test course"));
    assert_eq!(out("gt1", "gt1-maxspeed", "MAX SPEED TEST"), Some("test course"));
    assert_eq!(out("gt2", "gt2-speed", "Test Course"), Some("test course"));
    assert_eq!(
        out("gt4", "gt4-testcourse-100m", "Test Course - 100m"),
        Some("test course")
    );
    assert_eq!(out("gt2", "gt2-2p_autumn", "Autumn Ring"), Some("not in GT2's Arcade"));
    // A player's track mod is named by the player: it goes as its base does, whatever its name says.
    let named = |id: &str, name: &str, of: &str, base: &str| {
        let (mut e, b) = (entry("gt4", id, name), entry("gt4", of, base));
        e.line.source.edition_of = Some(of.to_string());
        let found = catalog::courses::base_name(&e.line, [&b.line]);
        assert_eq!(found.as_deref(), Some(base));
        left_out(&e, &gt2, found.as_deref())
    };
    assert_eq!(named("gt4-tsukuba~x", "Max Speed Tsukuba", "gt4-tsukuba", "Tsukuba Circuit"), None);
    assert_eq!(named("gt4-tsukuba~x", "L_X", "gt4-tsukuba", "Tsukuba Circuit"), None);
    assert_eq!(named("gt4-tsukuba~x", "Test Course Two", "gt4-tsukuba", "Tsukuba Circuit"), None);
    // (a renamed test course is still one; a mod's track of that name with no installed base goes by its name)
    assert_eq!(named("gt4-testcourse~x", "Test Course Mine", "gt4-testcourse", "Test Course"), Some("test course"));
    assert_eq!(out("gt4", "gt4-tsukuba~x", "Max Speed Tsukuba"), Some("test course"));
    for (d, id, n) in [
        ("gt2", "gt2-laguna", "Laguna Seca Raceway"),
        ("gt3", "gt3-laguna", "Laguna Seca Raceway"),
        ("gt1", "gt1-testline", "HIGH SPEED RING"),
        ("gt4", "gt4-lasvegas", "Las Vegas Drag Strip"),
    ] {
        assert_eq!(out(d, id, n), None, "{id}");
    }
}

#[test]
fn arcade_bodies_offered_through_the_body_they_copy() {
    let kg = Some(1200.0);
    assert!(!offered("gt1-arcade-06", kg));
    assert!(!offered("gt1-arcade-00", kg));
    assert!(offered("gt1-car-054", kg));
    assert!(!offered("gt1-car-055", None));
    assert!(!offered("gt3-ro0003", None));
    assert!(!offered("gt4-x0001", None));
    for id in ["gt2-ufc9n", "gt3-am0006", "gt4-x0002"] {
        assert!(offered(id, kg), "{id}");
    }
    assert!(offered("gt2-ufc9n", None));
}

#[test]
fn lengths_as_shown() {
    assert_eq!(length_text(3563.0, Units::Us), "2.21 mi");
    assert_eq!(length_text(3563.0, Units::Metric), "3.56 km");
}
