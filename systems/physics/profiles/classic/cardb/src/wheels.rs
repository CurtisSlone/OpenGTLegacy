//! GT2's wheel shop on the car rows: which wheels it sells (`DbWheel` rows with an id; the pages of its nine shops
//! list 180 of the 192), what one costs, the cars it refuses (ovl4 `gt_buy_wheels` 80018100), and a wheel put in a
//! set-up's first word (80021AF8, 80021B24). Wheels change nothing but the car's look.

use ovol::models::records::gt2_rows::{CarRows, DbWheel};

use super::build::{self, BuildError};
use super::ids::CarId;
use super::tune::{PartKind, Tune};
use vehicle::rows::row;

/// What any wheel costs, credits. The car's value does not grow by it.
pub const PRICE: i64 = 2_000;

/// The cars the shop refuses (ovl4 `80050AFC`).
const REFUSED: [&str; 8] = ["gb0cn", "gbc3n", "gbc8n", "gb28n", "gb2cn", "gb52n", "gb74n", "gb84n"];

/// The wheels on the disc that no shop page lists.
const NOT_SOLD: [&str; 12] = [
    "bb003--g", "bb007--s", "en004-5s", "en004-5w", "oz011--w", "ra004-5z", "ra007-5s", "sp007-5w", "sp010--b",
    "sp010--s", "sp010--t", "sp013--t",
];

/// The maker letters of a key, by their number in the id (ovl4 `80050898`).
const MAKERS: [&str; 9] = ["bb", "br", "du", "en", "fa", "oz", "ra", "sp", "yo"];

/// A wheel the shop sells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wheel {
    /// Its row in `DbWheel`.
    pub row: u16,
    /// Its id there: the key packed ([`key_of`]).
    pub id: u32,
}

/// What a wheel's key says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// Its maker's letters and its number (`en`, 4).
    pub maker: &'static str,
    pub number: u16,
    /// Its bolts, when the key names them.
    pub bolts: Option<u8>,
    /// Its finish's letter.
    pub finish: char,
}

impl std::fmt::Display for Key {
    /// The key as the disc's files spell it (`en004-5s`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bolts = self.bolts.map_or('-', |b| char::from(b'0' + b.min(9)));
        write!(f, "{}{:03}-{bolts}{}", self.maker, self.number, self.finish)
    }
}

/// The key packed in a wheel's id (boot `80011570`): the maker in the top 4 bits, the number from bit 16, the bolts
/// (4, 5, 6: 1 to 3) from bit 13, the finish's letter. None: no wheel of the shop.
pub fn key_of(id: u32) -> Option<Key> {
    let finish = char::from(id as u8);
    Some(Key {
        maker: MAKERS.get((id >> 28) as usize)?,
        number: ((id >> 16) & 0xFFF) as u16,
        bolts: match (id >> 13) & 7 {
            0 => None,
            b @ 1..=3 => Some(b as u8 + 3),
            _ => return None,
        },
        finish: finish.is_ascii_lowercase().then_some(finish)?,
    })
}

/// The wheels the shop sells, by maker, number, bolts and finish.
pub fn sold(db: &CarRows) -> Vec<Wheel> {
    let mut v: Vec<Wheel> = db
        .wheel
        .iter()
        .enumerate()
        .filter(|(_, r)| key_of(r.id).is_some_and(|k| !NOT_SOLD.contains(&k.to_string().as_str())))
        .filter_map(|(i, r)| Some(Wheel { row: u16::try_from(i).ok()?, id: r.id }))
        .collect();
    v.sort_by_key(|w| (w.id, w.row));
    v.dedup_by_key(|w| w.id);
    v
}

/// Does the shop refuse car `car`?
pub fn refuses(car: u32) -> bool {
    REFUSED.iter().any(|c| CarId::from_code(c) == Some(CarId(car)))
}

/// The id of the wheel on a set-up (None: the car's own).
pub fn fitted(t: &Tune) -> Option<u32> {
    Some(t.wheel & !(31 << 8)).filter(|id| *id != 0)
}

/// The set-up word of a row: its id, and how far out the wheel stands, which is another one on a racing body.
fn word(r: &DbWheel, racing: bool) -> u32 {
    r.id | u32::from(if racing { r.variant_rm } else { r.variant } & 31) << 8
}

/// Puts wheel `row` on car `car`'s set-up (None: the car's own wheel back). `t` changes only when it worked.
pub fn fit(db: &CarRows, car: u32, t: &mut Tune, wheel: Option<u16>) -> Result<(), BuildError> {
    let stock = build::stock_parts(build::car_row(db, car)?).get(PartKind::Wheel);
    let index = wheel.unwrap_or(stock);
    let r = row(&db.wheel, "DbWheel", index)?;
    let racing = row(&db.racing_modify, "DbRacingModify", t.parts.get(PartKind::RacingModify))?.stage > 0;
    t.wheel = word(r, racing);
    t.parts.set(PartKind::Wheel, index);
    Ok(())
}

#[cfg(test)]
mod tests;
