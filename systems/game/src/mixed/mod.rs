//! Mixed fields: the five opponents of an event or of an Arcade Single Race drawn from one pool of every installed
//! title's cars.
//!
//! * [`data`]: what is known of each car, apart from any rule: the catalog's facts, the game's derived tags and the
//!   measured pace ([`data::Figures`], the shipped file `data/mixed-cars.tsv`, made by `tools/mixed-cars`);
//! * [`themes`]: what an event's name asks for and GT2 does not check, and the cars' tags (`data/car-themes.tsv`);
//! * [`climbs`]: which cars cannot climb which courses, from two measured figures (`data/climbs.tsv`);
//! * [`pick`]: the rule: what an event asks for and the draw of five cars as fast as GT2's own opponents;
//! * [`title`]: the fields of GT1's, GT3's and GT4's events, whose records name the opponents' cars;
//! * [`entry`]: a picked car as a race entry and as the race draws it.
//!
//! A drawn field is part of the race's request ([`Rival`], the words `field ...`), so a recording names its cars and
//! another install replays the same ones. A request with no field has GT2's own.

pub mod climbs;
pub mod data;
pub mod entry;
#[cfg(test)]
pub(crate) mod live;
pub mod kit;
pub mod pick;
pub mod rivals;
pub mod themes;
pub mod title;

use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::records::event::Event;
use ovol::models::records::gt2_classic::EventSource;
use profile_classic::load::ClassicData;

/// The opponents of a race; the most there can be.
pub const PLACES: usize = 5;
pub const MOST: usize = race::grid::MOST - 1;

/// One opponent of a drawn field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rival {
    /// GT2's own pick for this place, from the event's list on the race's seed.
    Listed,
    /// A car of the pool on its stock set-up, by content ID, in the paint the number names (`menu::paint::key`; None:
    /// as installed), with the graded parts of these serial numbers on ([`kit`]).
    Car { id: String, paint: Option<u32>, parts: Vec<String> },
}

impl Rival {
    /// A car as it comes.
    pub fn car(id: &str, paint: Option<u32>) -> Rival {
        Rival::Car { id: id.into(), paint, parts: Vec::new() }
    }

    /// The car's content ID (None: GT2's pick).
    pub fn id(&self) -> Option<&str> {
        if let Rival::Car { id, .. } = self { Some(id) } else { None }
    }
}

/// Whether the `k`th opponent of a race's field has brand parts.
pub fn tuned(field: Option<&[Rival]>, k: usize) -> bool {
    matches!(field.and_then(|f| f.get(k)), Some(Rival::Car { parts, .. }) if !parts.is_empty())
}

/// A field as its one word in a request (`gt4-a:3,listed,gt1-b+DH-MF1-P3-2-X`, a car's parts after it; `-`: GT2's own).
pub fn words(field: &[Rival]) -> String {
    let one = |r: &Rival| match r {
        Rival::Listed => "listed".to_string(),
        Rival::Car { id, paint, parts } => {
            let paint = paint.map_or(String::new(), |p| format!(":{p}"));
            let parts: String = parts.iter().map(|s| format!("+{s}")).collect();
            format!("{id}{paint}{parts}")
        }
    };
    if field.is_empty() { "-".into() } else { field.iter().map(one).collect::<Vec<_>>().join(",") }
}

/// The field a word names.
pub fn parse(w: &str) -> Result<Vec<Rival>, String> {
    if w == "-" {
        return Ok(Vec::new());
    }
    let one = |t: &str| -> Result<Rival, String> {
        let bad = || format!("field car {t:?}: ID[:PAINT][+PART...] or listed");
        if t == "listed" {
            return Ok(Rival::Listed);
        }
        let mut with = t.split('+');
        let car = with.next().unwrap_or_default();
        let parts: Vec<String> = with.map(str::to_string).collect();
        for s in &parts {
            career::parts::decode(s).map_err(|e| format!("field car {t:?}: {e}"))?;
        }
        let (id, paint) = match car.split_once(':') {
            Some((id, p)) => (id, Some(p.parse().map_err(|_| bad())?)),
            None => (car, None),
        };
        if !id.contains('-') || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~')) {
            return Err(bad());
        }
        Ok(Rival::Car { id: id.into(), paint, parts })
    };
    let v: Vec<Rival> = w.split(',').map(one).collect::<Result<_, _>>()?;
    if v.len() > MOST {
        return Err(format!("a field of {} cars: at most {MOST}", v.len()));
    }
    Ok(v)
}

/// A field drawn for an event, and how (for the log).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub field: Vec<Rival>,
    pub notes: Vec<String>,
}

/// Draws the field of `event` (GT2's record `native`) on `seed`, with everything read from the installs.
pub fn draw_from(roots: &[PathBuf], event: &Event, native: &str, seed: u32, profile: data::Profile) -> Result<Drawn, String> {
    let (o, classic) = classic_of(roots)?;
    let pool = data::Pool::read(roots);
    draw(&mut entry::Maker::new(roots, &o, &classic)?, &classic, &pool, event, native, seed, profile)
}

/// Draws the field of `event` (GT2's record `native`) on `seed`, for the classic or modern physics. An event the pool
/// cannot serve (dirt, a rule that is not known) gets an empty field: GT2's own.
pub fn draw(
    maker: &mut entry::Maker<'_>,
    classic: &ClassicData,
    pool: &data::Pool,
    event: &Event,
    native: &str,
    seed: u32,
    profile: data::Profile,
) -> Result<Drawn, String> {
    let want = match pick::Wants::of(event, pool) {
        Ok(w) => w.of_listed(classic, native, pool),
        Err(why) => return Ok(Drawn { field: Vec::new(), notes: vec![format!("GT2's own field: {why}")] }),
    };
    let picks = listed_picks(classic, native, seed)?;
    climbs::drawn(pool, &climbs::courses_of(event), profile, |pool| {
        fill(maker, pool, &want, EventSource::GtMode, &picks, seed, profile)
    })
}

/// Draws the field of an Arcade Single Race: each place's car is as fast as the one GT2 picked for it (`picks`, its
/// Arcade opponent records from 1: those of the player's class), none is the player's own (`player`, a content ID) and none one that
/// cannot climb the course `course`.
pub fn draw_arcade(
    maker: &mut entry::Maker<'_>,
    pool: &data::Pool,
    player: Option<&str>,
    course: &str,
    picks: &[u16],
    seed: u32,
    profile: data::Profile,
) -> Result<Drawn, String> {
    let want = pick::Wants::arcade(player, pool);
    climbs::drawn(pool, &[course], profile, |pool| fill(maker, pool, &want, EventSource::Arcade, picks, seed, profile))
}

/// A car of the pool for each of GT2's `picks` of `src`, and its paint.
fn fill(
    maker: &mut entry::Maker<'_>,
    pool: &data::Pool,
    want: &pick::Wants,
    src: EventSource,
    picks: &[u16],
    seed: u32,
    profile: data::Profile,
) -> Result<Drawn, String> {
    let targets: Vec<Option<data::Pace>> = picks.iter().map(|e| pool.figures.listed(src, *e, profile)).collect();
    let mut notes = Vec::new();
    let got = pick::draw(&pool.cars, want, &targets, profile, seed, &mut |c| maker.raced(c));
    let mut field = Vec::new();
    let mut paints = pick::Dice::new(seed, 2);
    for g in got {
        let Some(k) = g else {
            field.push(Rival::Listed);
            continue;
        };
        let c = &pool.cars[k];
        let list = menu::paint::read(&*Ovol::shared(&c.root).map_err(|e| e.to_string())?, &c.id)?;
        let n = list.len().max(1);
        field.push(Rival::car(&c.id, menu::paint::key(&c.id, &list, paints.below(n))));
    }
    let listed = field.iter().filter(|r| **r == Rival::Listed).count();
    if listed > 0 {
        notes.push(format!("{listed} place(s) from GT2's own list: the pool has no other car as fast that may enter"));
    }
    Ok(Drawn { field, notes })
}

/// GT2's classic data and the volume it is in: the first root that has it.
pub fn classic_of(roots: &[PathBuf]) -> Result<(std::sync::Arc<Ovol>, ClassicData), String> {
    let mut why = Vec::new();
    for r in roots {
        match Ovol::shared(r) {
            Ok(o) => match ClassicData::read(&o) {
                Ok(d) => return Ok((o, d)),
                Err(e) => why.push(format!("{}: {e}", r.display())),
            },
            Err(e) => why.push(format!("{}: {e}", r.display())),
        }
    }
    Err(if why.is_empty() { "no OVol roots".into() } else { why.join("; ") })
}

/// The opponent records (from 1) GT2 itself picks for `native` on `seed`, the player's place left out.
pub fn listed_picks(data: &ClassicData, native: &str, seed: u32) -> Result<Vec<u16>, String> {
    let src = EventSource::GtMode;
    let ev = data.event(src, native).ok_or_else(|| format!("no GT Mode event {native}"))?;
    let cat = data.catalog(src).map_err(|e| e.0)?;
    let picks = race::field::draw_field(&cat, &data.cars, &ev.cars, &[], PLACES + 1, seed);
    Ok(picks.iter().skip(1).map(|p| p.entry).collect())
}

#[cfg(test)]
mod tests;
