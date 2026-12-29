//! Mixed fields' tool. It reads the installs and writes numbers of the game's own.
//!
//! ```text
//! mixed-cars [--ovol DIR] [--jobs N] [--no-rescue] STEP
//!   pace OUT.tsv [--courses A,B]   every car and every opponent GT2's events and Arcade list, alone with the game's AI for two
//!                        laps of each reference course on both physics; the derived tags; the figures file
//!                        (systems/game/data/mixed-cars.tsv)
//!   themes OUT.tsv [NAMES]  the cars' tags and the events' themes (systems/game/data/car-themes.tsv), from the installs
//!                        and data/themes-by-hand.txt; GT2's own opponents against their event's theme;
//!                        NAMES: a list of the tagged cars' names to read through
//!   check OUT.tsv [SEEDS]  every GT Mode event's field on SEEDS seeds (8) against its rules, and the counts
//!   arcade OUT.tsv [SEEDS] the Arcade's Single Race: the fields of a spread of player cars on every level against its
//!                        rules, then five races of each class, level and three courses against GT2's
//!   races OUT.tsv [SEEDS]  the events' races, GT2's field against the mixed one, on both physics
//!   titles OUT.tsv [SEEDS] the other titles' events: which are offered, each one's fields, and
//!                        every race of it built on both physics
//!   leagues OUT.tsv [SEEDS [DRIVES [WORD]]]  the leagues' own events: the cars that may enter, the fields
//!                        on SEEDS seeds (40) against the rules, with each other title than GT2 left out too, and every
//!                        round driven to the finish by the AI with DRIVES fields (0), in OUT.races.tsv
//!   long OUT.tsv WORDS [WEAR [SEEDS [SAVES [MINUTES]]]]  the Endurance League's races with one of WORDS (commas) in their ID, driven
//!                        whole (or for MINUTES) on the league's physics: finishers, stops, stints, grip, memory; each saved SAVES (1) times
//!                        on the way and gone on with to the same end. WEAR: wear speeds with commas (`-`: the league's own)
//!   cars OUT.tsv [LEVELS [UNDER_S]]  every car of the pool with its figures as raced and its tags, to plan events with (it has the installs'
//!                        names: not for the repository); LEVELS with commas: timed on each, on a race's tires; UNDER_S:
//!                        only the cars whose modern pace is under it
//!   tuned OUT.tsv CARS LEVELS LIMITS  GT2 cars with GT Auto's parts on up to each power limit (hp): their laps
//!   titlecourses OUT.tsv [WORD]  every course those events are raced on, a lap of it with six AI cars on both physics
//!   courses OUT.tsv [WORD]  every imported course in Arcade's Single Race, two laps with six AI cars on both physics
//!   record OUT.tsv       what was done to every imported course's racing lines, and their checksums, from the install
//!                        (systems/course/data/race-lines.tsv)
//!   lines [WORD]         every imported course's racing lines as GT2's loader places them on the route
//!   corners OUT.tsv CAR COURSES  how wide an AI car alone runs of its line at each bend (with commas; GT2's own
//!                        by their file names)
//!   follow COURSE CAR PHYSICS FROM TO  one AI car alone over a stretch of the course, against what its line asks
//!   rescues OUT.tsv WORDS  a car put back right at the lap line on every course with one of WORDS (with commas; `all`) in
//!                        its ID: its laps against the way it drove. `rescueraces OUT.tsv EVENT COURSE [SEEDS
//!                        [turns]]`: the second race of a league's event on COURSE, as it comes (`turns`: with each car that
//!                        may enter as the player's)
//!   rescueplaces OUT.tsv WORDS  a race for each place of those courses where the rescue of generation 4 misplaces a car (six
//!                        at most), with it and with today's: how long its distance, its place and the player's are wrong,
//!                        and its laps
//!   ends OUT.tsv WORDS   every course with one of WORDS (with commas; `all`) in its ID raced for half a minute, and cars
//!                        put past its ends and far beside it: what panics, hangs or is nowhere
//!   stuck OUT.tsv IDS [CARS]  where the AI's cars come to a stand on courses IDS (with commas), alone and in a field
//!   standing OUT FIELDS [WORDS]  the leagues' rounds again, with what came before every car that stood or was put back:
//!                        WORDS with commas, each with + between parts, against
//!                        `event/round/seed/physics/course/`. `--on COURSE`: on that course; `--modern-fields`: classic
//!                        races modern's fields; `--set KNOBS`, `--test corner=0.95,brake=1.2,look=0.7,two,out,straight,level=amateur`:
//!                        counter-tests, in this tool only; `--trace N`: all of car N's samples too
//!   trail OUT.tsv COURSE SEED LEVEL CAR SECONDS  an Arcade race of six: every sample of one car
//!   drops OUT.tsv [WORDS [CAR [SEEDS [SECONDS]]]]  whether every course's grid places and cars have road under them at the start
//!   starts OUT.tsv [WORD]  how the cars stand on every course's grid against its line
//!   grids OUT.tsv [WORDS [SEEDS [SECONDS]]]  how the cars stand on the imported courses' grids against the road and the walls, their first
//!                        half minute, and a plot's data
//!   clutch OUT.tsv COURSE CARS  a player's car stopped in the middle of a gear change, with modern's clutch rule and without
//!   driver OUT FIELDS [WORDS [LEVELS [band]]]  what the computer driver does in the leagues' races: laps,
//!                        spins, cars put back, every contact between cars and every pass; LEVELS with commas (`own`: the
//!                        league's); the rubber band is off without `band`
//!   grip OUT.tsv CARS LEVELS [SURFACE [dirt]]  what cars can do on a flat plane against what the computer driver reckons with
//!   limit OUT.tsv CARS LEVELS COURSES  cars alone: today's flying lap, with faster bends, and the line at the car's own grip
//!   cost COURSE CAR LEVELS  what a tick of an Arcade race of six takes, and the computer driver's part of it
//!   big OUT.tsv COURSES SIZES LEVELS [LAPS [CAR [rolling]]]  Arcade races of more cars than six (size 0: the
//!                        standard grid): finishers, contacts, cars put back, what a tick takes, and the rolling start
//!   wheels OUT.tsv WORDS SEEDS  cars with a wheel that finds no road for 3 s, on modern, in an Arcade race of six
//!   road OUT.tsv [WORD]  the room beside the main line of the courses the leagues race on
//!   open OUT.tsv COURSES [CARS]  races, time trials and free drives on open courses: finish times, cars put back, and one held on
//!                        the grid
//!   slopes OUT.tsv       how steep the grids are
//!   steep OUT.tsv        how steep every course's line gets, over 20 m to 1 km
//!   leftout OUT.tsv SEEDS [COURSE]  the fields that differ by the rule for cars that cannot climb, and which car was left out
//!   climbs OUT.tsv LAUNCHES.tsv  the weak cars and the steep courses, from what `launches` wrote for all four levels
//!                        (systems/game/data/climbs.tsv)
//!   launches OUT.tsv LEVELS [COURSE]  every car's pull from a stand, its grip measured on COURSE's surface
//!   slow OUT.tsv CARS LEVELS COURSES  three laps of each car (with commas; a field of cars with +) with both drivers: laps, times, put-backs
//!   same OUT.tsv LEVELS COURSES SEEDS SECONDS  Arcade races with the rule for slow cars and without it, tick beside tick
//!   paceof OUT.tsv CARS  `pace`'s lines for these cars alone
//!   uses COURSES         the events that name one of COURSES
//!   gridside COURSE     the road under each grid place, 6 m to each side
//!   pits list OUT.tsv [endurance | IDS]  the imported courses' pit roads as the records have them
//!   pits lanes OUT.tsv [endurance | IDS]  the lanes made of them against the road, the walls and GT2's reading
//!   pits dump DIR IDS    the lanes' road, walls and lines as text, to draw from
//!   pits races OUT.tsv KM [endurance | IDS [SEEDS]]  six AI cars with tire wear and without, on both physics, for KM
//!                        (0: the event's own length): entries, stops, what stands, lap times
//!   titleraces OUT.tsv [WORD | all | long | rally | on=IDS [SEEDS]]  a sample of them driven to the finish by the AI (WORD: those
//!                        whose ID has it; rally: the rallies on SEEDS seeds, 3; on: every race on those courses, SEEDS fields)
//! ```
//!
//! `--no-rescue`: on classic no car is put back on an imported course, as before that rule.
//!
//! `--late-braking`: the AI brakes for the next node of its line alone on an imported course, as GT2's own does and as
//! before that rule.
//!
//! `--old-lines`: the lines of 39726e4, as a recording without `ai-lines` has them (no car is put back then).
//! `--old-laps`: a car put back at the lap line can win a lap, as in recordings of generation 3.
//! `--old-places`: one put back can get another place's distance or no road, as in recordings of generation 4.
//!
//! `--old-slow`: cars that get away slowly stand, as in recordings without `slow-cars`.
//!
//! `--without gt3,gt4`: as if those games were not installed (GT2 always is).
//! `--ovol`: the folder with `gt1` to `gt4` (default `~/.cache/gt-legacy/ovol`, read only). The same installs and the
//! same physics give the same file.

mod arcade;
mod big;
mod check;
mod ends;
mod clutch;
mod drivers;
mod drops;
mod grids;
mod imported;
mod kits;
mod leagues;
mod limits;
mod long;
mod open;
mod pace;
mod pits;
mod plan;
mod races;
mod rescue;
mod slow;
mod standing;
mod stuck;
mod themes;
mod titles;

use std::path::PathBuf;
use std::sync::Arc;

use game::mixed::entry::Maker;
use game::pad::Controls;
use game::race::{DriveRequest, RaceSession, build_on};
use ovol::io::Ovol;
use physics::PhysicsModel;
use profile_classic::load::{self, ClassicData, RaceBuild};

pub type Res<T> = Result<T, String>;

/// This tool's version, written in the file: a new one for anything that changes the figures.
pub const VERSION: u32 = 3;

/// What every step reads.
pub struct Ctx {
    pub roots: Vec<PathBuf>,
    pub gt2: Arc<Ovol>,
    pub data: ClassicData,
    pub jobs: usize,
    /// Whether classic puts a car that stands back, as the game does ([`profile_classic::ai::recovery_fix::OwnAi`]).
    pub rescue: bool,
    /// Whether the AI brakes for two nodes, as the game's does ([`profile_classic::ai::recovery_fix::OwnAi::brake_two`]).
    pub early: bool,
    /// The imported courses' lines as recordings without `ai-lines` have them.
    pub old_lines: bool,
    /// The AI's rescue as recordings of this generation have it (`Controls::generation`).
    pub generation: u8,
    /// Cars that get away slowly do (`Controls::slow_cars`).
    pub slow_cars: bool,
    /// What a counter-test changes ([`standing::Tests`]; nothing by default).
    pub tests: standing::Tests,
}

impl Ctx {
    /// The race of `req` as the game builds it, with this run's options.
    pub fn race(&self, req: &DriveRequest, controls: &Controls) -> Res<RaceSession> {
        let mut controls = Controls { ai_lines: controls.ai_lines && !self.old_lines, ..controls.clone() };
        controls.generation = self.generation;
        controls.slow_cars = self.slow_cars;
        // (GT2's driver, unless `--test own`)
        controls.computer_driver = self.tests.version();
        controls.difficulty = self.tests.hard;
        self.tests.physics(&mut controls.physics);
        let mut s = build_on(&self.roots, &self.roots[0], &self.gt2, &self.data, req, &controls)?;
        if let Some(a) = s.model.own_ai() {
            a.brake_two = self.early;
            if !self.rescue {
                a.reset_s = 0.0;
            }
        }
        self.tests.apply(&mut s);
        Ok(s)
    }

    pub fn maker(&self) -> Res<Maker<'_>> {
        Maker::new(&self.roots, &self.gt2, &self.data)
    }

    /// `f` on every item, on the jobs' threads, the answers in the items' order.
    pub fn each<T: Sync, R: Send>(&self, items: &[T], f: impl Fn(&mut Maker<'_>, &T) -> R + Sync) -> Res<Vec<R>> {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let parts: Vec<Res<Vec<(usize, R)>>> = std::thread::scope(|s| {
            let work: Vec<_> = (0..self.jobs)
                .map(|_| {
                    s.spawn(|| {
                        let mut m = self.maker()?;
                        let mut v = Vec::new();
                        loop {
                            let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(x) = items.get(k) else { return Ok(v) };
                            v.push((k, f(&mut m, x)));
                        }
                    })
                })
                .collect();
            work.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a job stopped".into()))).collect()
        });
        let mut all: Vec<(usize, R)> = parts.into_iter().collect::<Res<Vec<_>>>()?.into_iter().flatten().collect();
        all.sort_by_key(|x| x.0);
        Ok(all.into_iter().map(|x| x.1).collect())
    }
}

/// `--set`: knobs of modern's for the whole run.
static SET: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The physics of a profile as the game has it by default, with `--set`'s knobs.
pub fn choice(p: game::mixed::data::Profile) -> physics::PhysicsChoice {
    match p {
        game::mixed::data::Profile::Classic => physics::PhysicsChoice::classic(),
        game::mixed::data::Profile::Modern => {
            let mut m = physics::PhysicsChoice::modern();
            m.modern.set = SET.get().cloned().unwrap_or_default();
            m
        }
    }
}

/// Runs race `b` on `course` until cars `from` on have finished, or for `minutes`: their times, ms (None: not
/// finished). The rubber band is off and a player's car stands on its brakes.
pub fn run(
    data: &ClassicData,
    course: &course::Course,
    b: &RaceBuild,
    physics: &physics::PhysicsChoice,
    from: usize,
    minutes: u32,
) -> Res<Vec<Option<u32>>> {
    run_on(data, course, b, physics, from, minutes, false)
}

/// [`run`]; `race_tires`: on the level's tires as a race has them, new and cold and wearing
/// ([`modern_core::setup::level_tires`]).
pub fn run_on(
    data: &ClassicData,
    course: &course::Course,
    b: &RaceBuild,
    physics: &physics::PhysicsChoice,
    from: usize,
    minutes: u32,
    race_tires: bool,
) -> Res<Vec<Option<u32>>> {
    let mut w = load::build_world(&data.tables, course, b).map_err(|e| e.0)?;
    w.race.rubber_band.enabled = false;
    w.race.slow_cars = true;
    if race_tires && physics.model == physics::ModelKind::Modern {
        modern_core::setup::level_tires(&mut w, &physics.modern.globals()?);
    }
    let mut m = profiles::load(w, physics, 0)?;
    // (the game's own driver has the cars, as it has the opponents; the balanced style's)
    let d = computer_driver::Drivers::of(m.world(), &computer_driver::Styles::default(), false);
    m.world_mut().race.drivers = d.map(|d| Box::new(d) as Box<dyn profile_classic::hooks::OwnDrivers>);
    for _ in 0..30 * 60 * minutes {
        m.tick(&[physics::model::DriverInput { brake: 1.0, ..Default::default() }]);
        if m.cars().iter().any(|c| !c.speed.is_finite()) {
            return Err("a speed is no number".into());
        }
        if m.world().cars.laps.rows.iter().skip(from).all(|l| l.finish_time.is_some()) {
            break;
        }
    }
    Ok(m.world().cars.laps.rows.iter().skip(from).map(|l| l.finish_time.map(|t| t.0)).collect())
}

fn main() {
    if let Err(e) = go() {
        eprintln!("mixed-cars: {e}");
        std::process::exit(1);
    }
}

fn go() -> Res<()> {
    let mut base = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let (mut jobs, mut courses) = (4, pace::COURSES.map(str::to_string));
    let (mut words, mut rescue, mut early, mut old_lines, mut generation) = (Vec::new(), true, true, false, game::pad::GENERATION);
    let mut slow_cars = true;
    let (mut tests, mut course, mut as_modern) = (standing::Tests::default(), None, false);
    let mut without: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{a}: a value"));
        match a.as_str() {
            "--ovol" => base = value()?.into(),
            "--jobs" => jobs = value()?.parse().map_err(|_| "--jobs: a number")?,
            "--courses" => {
                let v: Vec<String> = value()?.split(',').map(str::to_string).collect();
                courses = v.try_into().map_err(|_| "--courses: two of GT2's courses")?;
            }
            "--no-rescue" => rescue = false,
            "--old-slow" => slow_cars = false,
            "--late-braking" => early = false,
            "--old-lines" => old_lines = true,
            "--old-laps" => generation = 3,
            "--old-places" => generation = 4,
            "--test" => tests.parse(&value()?)?,
            "--set" => {
                tests.set = value()?;
                SET.get_or_init(|| tests.set.clone());
            }
            "--trace" => tests.trace = Some(value()?.parse().map_err(|_| "--trace: a car's number")?),
            "--on" => course = Some(value()?),
            "--without" => without = value()?.split(',').map(str::to_string).collect(),
            "--modern-fields" => as_modern = true,
            _ => words.push(a),
        }
    }
    let titles = ["gt2", "gt1", "gt3", "gt4"].iter().filter(|t| !without.iter().any(|w| w == *t));
    let roots: Vec<PathBuf> = titles.map(|t| base.join(t)).collect();
    let (gt2, data) = game::mixed::classic_of(&roots)?;
    let c = Ctx { roots, gt2, data, jobs: jobs.max(1), rescue, early, old_lines, generation, slow_cars, tests };
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    let seeds = |s: Option<&&str>, d: u32| s.map_or(Ok(d), |n| n.parse::<u32>()).map_err(|_| "SEEDS: a number".to_string());
    match w[..] {
        ["pace", out] => pace::write(&c, out.as_ref(), &courses),
        ["rivals", out, ref rest @ ..] => kits::rivals(&c, out.as_ref(), seeds(rest.first(), 2)?, rest.get(1).map_or("", |w| w)),
        ["check", out, ref rest @ ..] => check::write(&c, out.as_ref(), seeds(rest.first(), 8)?),
        ["arcade", out, ref rest @ ..] => arcade::write(&c, out.as_ref(), seeds(rest.first(), 8)?),
        ["themes", out, ref rest @ ..] => themes::write(&c, out.as_ref(), rest.first().map(|n| n.as_ref())),
        ["races", out, ref rest @ ..] => races::write(&c, out.as_ref(), seeds(rest.first(), 1)?),
        ["titles", out, ref rest @ ..] => titles::write(&c, out.as_ref(), seeds(rest.first(), 4)?),
        ["leagues", out, ref rest @ ..] => {
            leagues::write(&c, out.as_ref(), seeds(rest.first(), 40)?, seeds(rest.get(1), 0)?, rest.get(2).map_or("", |w| w))
        }
        ["cars", out, ref rest @ ..] => {
            let under = rest.get(1).map(|s| s.parse::<f64>().map_err(|_| "UNDER_S: seconds".to_string())).transpose()?;
            plan::cars(&c, out.as_ref(), rest.first().copied().unwrap_or(""), under)
        }
        ["tuned", out, cars, levels, limits] => plan::tuned(&c, out.as_ref(), cars, levels, limits),
        ["titleentry", out] => titles::entries(&c, out.as_ref()),
        ["titlecourses", out, ref rest @ ..] => titles::courses(&c, out.as_ref(), rest.first().copied()),
        ["courses", out, ref rest @ ..] => imported::courses(&c, out.as_ref(), rest.first().copied()),
        ["record", out] => imported::record(&c, out.as_ref()),
        ["lines", ref rest @ ..] => imported::lines(&c, rest.first().copied()),
        ["stuck", out, ids, ref rest @ ..] => stuck::stuck(&c, out.as_ref(), ids, seeds(rest.first(), 5)?),
        ["ends", out, words] => ends::ends(c, out.as_ref(), words),
        ["rescueplaces", out, words] => rescue::places(c, out.as_ref(), words),
        ["standing", out, n, ref rest @ ..] => {
            standing::write(&c, out.as_ref(), seeds(Some(&n), 3)?, rest.first().map_or("-", |w| w), course.as_deref(), as_modern)
        }
        ["clutch", out, course, cars] => clutch::clutch(&c, out.as_ref(), course, cars),
        ["open", out, courses, ref rest @ ..] => open::open(&c, out.as_ref(), courses, rest.first().map_or("gt2-dvpgn", |w| w)),
        ["climbs", out, launches] => slow::climbs(&c, out.as_ref(), launches),
        ["leftout", out, seeds, ref rest @ ..] => {
            slow::leftout(&c, out.as_ref(), seeds.parse().map_err(|_| "leftout: SEEDS")?, rest.first().copied())
        }
        ["steep", out] => slow::steep(&c, out.as_ref()),
        ["slopes", out] => slow::slopes(&c, out.as_ref()),
        ["launches", out, levels] => slow::launches(&c, out.as_ref(), levels, "testline"),
        ["launches", out, levels, course] => slow::launches(&c, out.as_ref(), levels, course),
        ["slow", out, cars, levels, courses] => slow::slow(&c, out.as_ref(), cars, levels, courses),
        ["same", out, levels, courses, n, s] => slow::same(&c, out.as_ref(), levels, courses, seeds(Some(&n), 1)?, f64::from(seeds(Some(&s), 60)?)),
        ["paceof", out, cars] => pace::of(&c, out.as_ref(), &courses, cars),
        ["kits", out, cars, seed] => kits::write(&c, out.as_ref(), seeds(Some(&cars), 1)? as usize, seeds(Some(&seed), 1)?),
        ["uses", courses] => open::uses(&c, courses),
        ["grids", out, ref rest @ ..] => {
            grids::grids(&c, out.as_ref(), rest.first().map_or("", |w| w), seeds(rest.get(1), 1)?, f64::from(seeds(rest.get(2), 30)?))
        }
        ["startmap", out, id, ref rest @ ..] => {
            let at = |k: usize, d| rest.get(k).copied().unwrap_or(d);
            drops::map(&c, out.as_ref(), id, at(0, "classic"), at(1, "race") == "free", f64::from(seeds(rest.get(2), 6)?))
        }
        ["holes", out, ref rest @ ..] => drops::holes(&c, out.as_ref(), rest.first().map_or("", |w| w)),
        ["drops", out, ref rest @ ..] => {
            let at = |k: usize, d| rest.get(k).copied().unwrap_or(d);
            drops::drops(&c, out.as_ref(), at(0, ""), at(1, "gt2-dvpgn"), seeds(rest.get(2), 1)?, f64::from(seeds(rest.get(3), 3)?))
        }
        ["starts", out, ref rest @ ..] => standing::starts(&c, out.as_ref(), rest.first().map_or("", |w| w)),
        ["rescues", out, words] => rescue::forced(&c, out.as_ref(), words),
        ["rescueraces", out, event, course, ref rest @ ..] => {
            rescue::races(&c, out.as_ref(), event, course, seeds(rest.first(), 30)?, rest.get(1) == Some(&"turns"))
        }
        ["corners", out, car, courses] => stuck::corners(&c, out.as_ref(), car, courses),
        ["follow", id, car, p, from, to] => {
            let m = |v: &str| v.parse::<f64>().map_err(|e| format!("{v}: {e}"));
            let p = if p == "modern" { game::mixed::data::Profile::Modern } else { game::mixed::data::Profile::Classic };
            stuck::follow(&c, id, car, p, m(from)?, m(to)?)
        }
        ["titleraces", out, ref rest @ ..] => titles::races(&c, out.as_ref(), rest.first().copied(), seeds(rest.get(1), 3)?),
        ["long", out, words, ref rest @ ..] => {
            let ask = long::Ask {
                words,
                wear: rest.first().copied().unwrap_or("-"),
                seeds: seeds(rest.get(1), 1)?,
                saves: seeds(rest.get(2), 1)?,
                minutes: seeds(rest.get(3), 0)?,
            };
            long::write(&c, out.as_ref(), &ask)
        }
        ["pits", "list", out, ref rest @ ..] => pits::list(&c, out.as_ref(), rest.first().copied()),
        ["pits", "lanes", out, ref rest @ ..] => pits::lanes(&c, out.as_ref(), rest.first().copied()),
        ["pits", "races", out, km, ref rest @ ..] => {
            pits::races(&c, out.as_ref(), km, rest.first().copied(), seeds(rest.get(1), 1)?)
        }
        ["driver", out, ref rest @ ..] => {
            let at = |k: usize, d| rest.get(k).copied().unwrap_or(d);
            drivers::write(&c, out.as_ref(), seeds(rest.first(), 1)?, at(1, "-"), at(2, "own"), at(3, "") == "band")
        }
        ["road", out, ref rest @ ..] => drivers::road(&c, out.as_ref(), rest.first().map_or("", |w| w)),
        ["trail", out, course, seed, level, car, seconds] => {
            standing::trail(&c, out.as_ref(), course, seeds(Some(&seed), 1)?, level, seeds(Some(&car), 1)? as usize, f64::from(seeds(Some(&seconds), 60)?))
        }
        ["wheels", out, words, ref rest @ ..] => drivers::wheels(&c, out.as_ref(), words, seeds(rest.first(), 3)?),
        ["grip", out, cars, levels, ref rest @ ..] => {
            limits::grips(&c, out.as_ref(), cars, levels, seeds(rest.first(), 0)?.min(6) as u8, rest.get(1) == Some(&"dirt"))
        }
        ["big", out, courses, sizes, levels, ref rest @ ..] => {
            let car = rest.get(1).copied().unwrap_or("gt2-dvpgn");
            big::big(&c, out.as_ref(), courses, sizes, levels, seeds(rest.first(), 3)?.min(99) as u8, car, rest.get(2) == Some(&"rolling"))
        }
        ["cost", course, car, levels] => limits::cost(&c, course, car, levels),
        ["alone", out, cars, levels, courses, ref rest @ ..] => limits::alones(&c, out.as_ref(), cars, levels, courses, !rest.is_empty()),
        ["gridside", course] => grids::side(&c, course),
        ["turned", out, cars, levels, courses] => limits::turned(&c, out.as_ref(), cars, levels, courses),
        ["limit", out, cars, levels, courses] => limits::limits(&c, out.as_ref(), cars, levels, courses),
        ["pits", "dump", out, ids] => pits::dump(&c, out.as_ref(), ids),
        _ => Err("pace OUT.tsv, themes OUT.tsv [NAMES], check OUT.tsv [SEEDS], arcade OUT.tsv [SEEDS], races OUT.tsv [SEEDS], titles OUT.tsv [SEEDS], leagues OUT.tsv [SEEDS [DRIVES [WORD]]], long OUT.tsv WORDS [WEAR [SEEDS [SAVES [MINUTES]]]], kits OUT.tsv CARS SEED, rivals OUT.tsv [SEEDS [WORD]], titleentry OUT.tsv, titlecourses OUT.tsv [WORD], courses OUT.tsv [WORD], record OUT.tsv, lines [WORD], rescues OUT.tsv WORDS, rescueraces OUT.tsv EVENT COURSE [SEEDS [turns]], ends OUT.tsv WORDS, stuck OUT.tsv IDS [CARS], standing OUT FIELDS [WORDS], starts OUT.tsv [WORD], drops OUT.tsv [WORDS [CAR [SEEDS [SECONDS]]]], grids OUT.tsv [WORDS [SEEDS [SECONDS]]], open OUT.tsv COURSES [CARS], uses COURSES, clutch OUT.tsv COURSE CARS, follow COURSE CAR PHYSICS FROM TO, corners OUT.tsv CAR COURSES, pits list | lanes OUT.tsv [endurance | IDS], pits dump DIR IDS, pits races OUT.tsv KM [IDS [SEEDS]] or titleraces OUT.tsv [WORD | all | long | rally | on=IDS [SEEDS]]".into()),
    }
}
