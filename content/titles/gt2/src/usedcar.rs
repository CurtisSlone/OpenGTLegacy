//! GT2's used-car lots: `/.usedcar` (`UCAR`,
//! stored gzipped) read into typed rows through the `MenuUsedCar*` layouts, and the lot a GT Mode day shows.
//!
//! * The file: an 8-byte head, 61 offsets (60 periods and the file's end), each period block 39 maker lists
//!   (`{offset, count}`, then the lists' 8-byte rows: the car's code, the price in the low 24 bits and the color's
//!   code letter in the top byte).
//! * The period of a day: `(day / 10) % 60`, unsigned (ovl4 `80013628` -> `800224CC`): a new lot every 10 days, the
//!   same 60 lots every 600 days, no random draw.
//! * The lot: the period's lists in order, without the cars not sold in the save's region (`800224CC`'s filter,
//!   resident `80060A80` on the car's `.carinfoa` hide flags; a car with no `.carinfoa` entry takes entry 0's flags,
//!   as GT2's lookup `80060934` answers 0 on a miss). Nothing is sorted. The row's price is the used price itself.
//!
//! [`Lots::lot`] is the pure function: a day and a region in, the rows out.

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::used_lots::{UsedLotCar, UsedLots, UsedRow as LotRow};

use crate::colors::DealerColors;
use crate::layouts::{MenuUsedCarEntry, MenuUsedCarGroup, MenuUsedCarHead, MenuUsedCarWeek};
use crate::{names, rows as cardb};

/// The files the record is made from, as its origin names them.
pub const INPUTS: [&str; 4] = [".usedcar", ".carinfoa", ".carcolor", ".cclatain"];

/// Periods in the file.
pub const PERIODS: usize = 60;
/// GT Mode days a period lasts.
pub const DAYS_PER_PERIOD: u32 = 10;
/// Maker lists in a period (the `DbCar` maker byte's range: the makers' `gt2` codes, [`names::MakerNames`]).
pub const MAKERS: usize = 39;

/// The save's region as GT2's filter tells it apart (the save's language byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Region {
    /// Language 0.
    Japan,
    /// Language 1.
    Us,
    /// Language 2.
    PalEnglish,
    /// Any other language.
    PalOther,
}

impl Region {
    /// The four regions.
    pub const ALL: [Region; 4] = [Region::Japan, Region::Us, Region::PalEnglish, Region::PalOther];

    /// The region of a save's language byte (`80060A80`: 0, 1, 2, anything else).
    pub fn of_language(language: u8) -> Region {
        match language {
            0 => Region::Japan,
            1 => Region::Us,
            2 => Region::PalEnglish,
            _ => Region::PalOther,
        }
    }

    /// The `.carinfoa` hide flag this region asks (bit 0 Japan, 1 US, 3 PAL English, 2 the other PAL languages).
    pub fn hide_bit(self) -> u32 {
        match self {
            Region::Japan => 1,
            Region::Us => 2,
            Region::PalEnglish => 8,
            Region::PalOther => 4,
        }
    }

    /// A car with these `.carinfoa` hide flags is sold here (a set bit hides it).
    pub fn sells(self, hide_flags: u32) -> bool {
        hide_flags & self.hide_bit() == 0
    }
}

/// One used car of a lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsedRow {
    /// The period (0..59).
    pub period: u8,
    /// The maker list (0..38: the `DbCar` maker byte).
    pub maker: u8,
    /// The car (GT2's packed car code).
    pub car: u32,
    /// The used price, credits.
    pub price: u32,
    /// The color's code letter (ASCII), one of the car's `.carinfoa` paint codes.
    pub color: u8,
}

/// A packed car code's content ID (`gt2-q2mon`).
fn content_id(car: u32) -> String {
    format!("gt2-{}", cardb::car_code(car).to_ascii_lowercase())
}

/// The period a GT Mode day shows: `(day / 10) % 60`.
pub fn period_of(day: u32) -> u8 {
    u8::try_from((day / DAYS_PER_PERIOD) % PERIODS as u32).unwrap_or(0)
}

fn at<'a>(d: &'a [u8], o: usize, n: usize, what: &str) -> Result<&'a [u8], Error> {
    o.checked_add(n)
        .and_then(|e| d.get(o..e))
        .ok_or_else(|| Error(format!(".usedcar {what}: short at {o:#x}")))
}

/// `/.usedcar` (gunzipped) as rows, in period, maker list and list order.
pub fn rows(d: &[u8]) -> Result<Vec<UsedRow>, Error> {
    let head = MenuUsedCarHead::read(at(d, 0, MenuUsedCarHead::SIZE, "head")?).map_err(|e| Error(e.0))?;
    if head.magic != u32::from_le_bytes(*b"UCAR") {
        return Err(Error(".usedcar: not UCAR".into()));
    }
    let week = |p: usize| -> Result<usize, Error> {
        let o = MenuUsedCarHead::SIZE + MenuUsedCarWeek::SIZE * p;
        let w = MenuUsedCarWeek::read(at(d, o, MenuUsedCarWeek::SIZE, "period offset")?).map_err(|e| Error(e.0))?;
        usize::try_from(w.offset).map_err(|_| Error(format!(".usedcar period {p}: offset")))
    };
    let mut out = Vec::new();
    for p in 0..PERIODS {
        let (a, b) = (week(p)?, week(p + 1)?);
        let blk = d
            .get(a..b)
            .ok_or_else(|| Error(format!(".usedcar period {p}: spans {a:#x}..{b:#x}")))?;
        for m in 0..MAKERS {
            let g = MenuUsedCarGroup::read(at(
                blk,
                MenuUsedCarGroup::SIZE * m,
                MenuUsedCarGroup::SIZE,
                "maker list",
            )?)
            .map_err(|e| Error(e.0))?;
            for k in 0..usize::from(g.count) {
                let o = usize::from(g.offset) + MenuUsedCarEntry::SIZE * k;
                let e = MenuUsedCarEntry::read(at(blk, o, MenuUsedCarEntry::SIZE, "row")?).map_err(|e| Error(e.0))?;
                out.push(UsedRow {
                    period: u8::try_from(p).unwrap_or(u8::MAX),
                    maker: u8::try_from(m).unwrap_or(u8::MAX),
                    car: e.code,
                    price: e.price,
                    color: u8::try_from(e.paint).unwrap_or(0),
                });
            }
        }
    }
    Ok(out)
}

/// The lots and what the region filter reads.
#[derive(Clone, Debug, Default)]
pub struct Lots {
    /// Every row, in period, maker list and list order.
    pub rows: Vec<UsedRow>,
    /// Each period's range in `rows`.
    periods: Vec<std::ops::Range<usize>>,
    /// The `.carinfoa` hide flags by car.
    hide: BTreeMap<u32, u32>,
    /// Entry 0's hide flags (what GT2's lookup answers for a car with no entry).
    hide_missing: u32,
}

impl Lots {
    /// The lots from the rows and each car's `.carinfoa` hide flags (`first`: entry 0's).
    pub fn new(rows: Vec<UsedRow>, hide: BTreeMap<u32, u32>, first: u32) -> Lots {
        let mut periods = Vec::with_capacity(PERIODS);
        let mut start = 0;
        for p in 0..PERIODS {
            let n = rows
                .get(start..)
                .unwrap_or(&[])
                .iter()
                .take_while(|r| usize::from(r.period) == p)
                .count();
            periods.push(start..start + n);
            start += n;
        }
        Lots {
            rows,
            periods,
            hide,
            hide_missing: first,
        }
    }

    /// The lots from `/.usedcar` (gunzipped) and `/.carinfoa`.
    pub fn read(usedcar: &[u8], carinfoa: &[u8]) -> Result<Lots, Error> {
        let info = names::carinfo(carinfoa)?;
        let first = info.values().find(|i| i.index == 0).map_or(0, |i| i.region);
        let hide = info.iter().map(|(k, i)| (*k, i.region)).collect();
        Ok(Lots::new(rows(usedcar)?, hide, first))
    }

    /// The lots from a disc's files.
    pub fn open(disc: &dyn DiscFiles) -> Result<Lots, Error> {
        let file = |f: &str| disc.file(f).ok_or_else(|| Error(format!("{f}: not in this image")));
        let used = crate::gz::maybe_gunzip(file(".usedcar")?)?;
        Lots::read(&used, &file(".carinfoa")?)
    }

    /// A car's `.carinfoa` hide flags as GT2 finds them.
    pub fn hide_flags(&self, car: u32) -> u32 {
        self.hide.get(&car).copied().unwrap_or(self.hide_missing)
    }

    /// A period's rows as stored (no region filter).
    pub fn period(&self, period: u8) -> &[UsedRow] {
        self.periods
            .get(usize::from(period) % PERIODS)
            .and_then(|r| self.rows.get(r.clone()))
            .unwrap_or(&[])
    }

    /// The lots as the `UsedLots` record (ID `gt2-used-lots`): no row left out (the region flags are kept beside each
    /// car), a row's color letter as the car's paint. A row whose letter the car's color list does not have is left out,
    /// with a line for it (none on the US Simulation disc). An error: a car with more than 65,535 others.
    pub fn record(&self, colors: &DealerColors) -> Result<(UsedLots, Vec<String>), Error> {
        let ids: BTreeMap<String, u32> = self.rows.iter().map(|r| (content_id(r.car), r.car)).collect();
        let cars: Vec<UsedLotCar> = ids
            .iter()
            .map(|(id, code)| UsedLotCar {
                car: id.clone(),
                hidden: u8::try_from(self.hide_flags(*code) & 0xF).unwrap_or(0),
            })
            .collect();
        let mut gone = Vec::new();
        let mut row = |r: &UsedRow| -> Result<Option<LotRow>, Error> {
            let id = content_id(r.car);
            let at = cars.binary_search_by(|c| c.car.cmp(&id)).map_err(|_| Error(format!("used lot: {id}")))?;
            let codes = colors.of(r.car).iter().map(|c| c.code);
            let Some(paint) = crate::colors::place_of(codes, r.color).and_then(|p| u8::try_from(p).ok()) else {
                gone.push(format!("lot {}: {id} has no color {:#04x}", r.period, r.color));
                return Ok(None);
            };
            Ok(Some(LotRow {
                car: u16::try_from(at).map_err(|_| Error("used lots: too many cars".into()))?,
                price: r.price,
                paint,
            }))
        };
        let lots = self
            .periods
            .iter()
            .map(|p| self.rows.get(p.clone()).unwrap_or(&[]).iter().filter_map(|r| row(r).transpose()).collect())
            .collect::<Result<Vec<_>, Error>>()?;
        let lots = UsedLots {
            days_per_lot: u16::try_from(DAYS_PER_PERIOD).unwrap_or(u16::MAX),
            cars,
            lots,
        };
        Ok((lots, gone))
    }

    /// The lot GT Mode day `day` shows in `region`: the day's period, each maker list in order without the cars not
    /// sold there.
    pub fn lot(&self, day: u32, region: Region) -> Vec<UsedRow> {
        self.period(period_of(day))
            .iter()
            .filter(|r| region.sells(self.hide_flags(r.car)))
            .copied()
            .collect()
    }
}

#[cfg(test)]
mod tests;
