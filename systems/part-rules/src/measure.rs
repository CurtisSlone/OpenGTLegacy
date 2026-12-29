//! What GT2's part rows change, measured on GT2's own cars.
//!
//! **Measuring** ([`measure`]). For every car of GT2's car database (`gt2-classic-cars`, 618 rows) and every shop
//! item the car is offered (`title_gt2::shop`, GT2's `80076480`): the car's stock set-up and race spec (GT2's
//! builder, `cardb::build`), then the same set-up with the item's row in its slot (both tire slots for tires) and
//! that row's default settings (`stock_setup_parts`), and its race spec. Each [`METRICS`] value is taken from both
//! specs (shown power and torque through GT2's own `80075840`); the item's row is also compared field by field
//! with the car's stock row of the same table (every field but owner, price and stage). Per item: for each
//! value, how many cars it changes, the median and the 10th / 90th percentile (nearest rank) of the ratio
//! fitted / stock and of the difference. A car whose found row is its stock row is counted and left out of the
//! medians (fitting it changes nothing).
//!
//! **Prices.** Per item: how many cars get the car's own row and how many the generic car `00000`'s, the median
//! price and its spread, the median of price / car price, and the median price in each quarter of GT2's car
//! prices and of GT2's stock shown power (quartile edges over the cars with a price, resp. a power).
//!
//! **Offers.** Per item, the share of GT2's cars offered it, by group ([`GROUPS`]): road or race (`DbCar` race
//! flag) and NA or turbo (the stock spec's boost gauge).

use std::collections::BTreeMap;

use cardb::RaceSpec;
use cardb::build::{race_spec, stock_parts, stock_setup, stock_setup_parts};
use cardb::gearbox::{GearFillTable, race_init_refill};
use cardb::tune::PartKind;
use ovol::models::records::gt2_rows::{CarRows, DbCar};
use title_gt2::shop::{ITEMS, Shop};

use crate::metrics::{METRICS, fields, ix, row_text, slot, spread, values};

/// One value's change over the cars an item was measured on.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub name: String,
    pub unit: String,
    /// Cars measured (row differs from stock).
    pub cars: usize,
    /// Cars where the value changed.
    pub changed: usize,
    /// 10th, 50th, 90th percentile of fitted / stock (cars with a non-zero stock value).
    pub ratio: Option<[f64; 3]>,
    /// The same of fitted - stock.
    pub delta: Option<[f64; 3]>,
}

fn change(name: &str, unit: &str, pairs: &[(f64, f64)]) -> Change {
    let mut r: Vec<f64> = pairs.iter().filter(|p| p.0 != 0.0).map(|p| p.1 / p.0).collect();
    let mut d: Vec<f64> = pairs.iter().map(|p| p.1 - p.0).collect();
    Change {
        name: name.into(),
        unit: unit.into(),
        cars: pairs.len(),
        changed: pairs.iter().filter(|p| p.0 != p.1).count(),
        ratio: spread(&mut r),
        delta: spread(&mut d),
    }
}

/// What one item does across GT2's cars.
#[derive(Clone, Debug, Default)]
pub struct ItemEffect {
    pub item: u8,
    pub kind: &'static str,
    pub stage: u8,
    /// Cars offered it.
    pub offered: usize,
    /// Of those, the car's own row; the rest the generic car's.
    pub own: usize,
    /// Of those, the row found is the car's stock row (left out of the medians).
    pub same_as_stock: usize,
    /// The race spec values ([`METRICS`] order; only those some car changes).
    pub spec: Vec<Change>,
    /// The row fields against the car's stock row (only those some car changes).
    pub row: Vec<Change>,
    /// 10th, 50th, 90th percentile of the price.
    pub price: Option<[f64; 3]>,
    /// The same of price / car price (cars with a price).
    pub price_share: Option<[f64; 3]>,
    /// Median price per quarter of GT2's car prices (None: no car of that quarter offered it).
    pub price_by_car_price: [Option<f64>; 4],
    /// Median price per quarter of GT2's stock shown power.
    pub price_by_power: [Option<f64>; 4],
    /// Share of cars offered it, per group ([`group`] order).
    pub offer_rate: [Option<f64>; 4],
    /// 10th, 50th, 90th percentile of ln(fitted spread) / ln(stock spread) (spread: 1st gear / top gear), over the
    /// cars where the spread changed.
    pub spread_exponent: Option<[f64; 3]>,
}

/// The groups of the offer rule: road NA, road turbo, race NA, race turbo.
pub const GROUPS: [&str; 4] = ["road NA", "road turbo", "race NA", "race turbo"];

/// A car's group index.
pub fn group(race: bool, turbo: bool) -> usize {
    usize::from(race) * 2 + usize::from(turbo)
}

/// Everything measured.
#[derive(Clone, Debug, Default)]
pub struct Effects {
    /// Cars measured (stock spec built).
    pub cars: usize,
    /// Cars left out, with why.
    pub left_out: Vec<String>,
    /// Cars per group.
    pub group_cars: [usize; 4],
    /// Quartile edges (25th, 50th, 75th percentile, nearest rank) of GT2's car prices and stock shown power (kW).
    pub price_edges: [f64; 3],
    pub power_edges: [f64; 3],
    /// Per item 0..49.
    pub items: Vec<ItemEffect>,
}

pub(crate) fn band(edges: &[f64; 3], x: f64) -> usize {
    edges.iter().filter(|e| x > **e).count()
}

fn edges(v: &[f64]) -> [f64; 3] {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return [0.0; 3];
    }
    let n = v.len();
    let at = |p: f64| v[((p * n as f64).ceil() as usize).clamp(1, n) - 1];
    [at(0.25), at(0.5), at(0.75)]
}

struct Sample {
    car_price: f64,
    power: f64,
    own: bool,
    same: bool,
    price: f64,
    spec: Vec<(f64, f64)>,
    row: Vec<(String, f64, f64)>,
}

/// The race spec GT2 races with: the builder's spec with race init's gearbox refill (`800346EC`: an adjustable
/// box with an auto level gets its ratios from the fill at that level).
fn raced(rows: &CarRows, t: &cardb::tune::Tune, fill: &GearFillTable) -> Result<RaceSpec, String> {
    let (mut s, _) = race_spec(rows, t).map_err(|e| e.to_string())?;
    race_init_refill(&mut s, fill);
    Ok(s)
}

/// Measures every item on every GT2 car of `rows`; `fill` is GT2's gearbox fill table (`Gt2Classic` tables).
pub fn measure(rows: &CarRows, fill: &GearFillTable) -> Effects {
    let shop = Shop::new(rows);
    let mut out = Effects::default();
    let mut samples: Vec<Vec<Sample>> = (0..ITEMS.len()).map(|_| Vec::new()).collect();
    let mut offered_by_group = vec![[0usize; 4]; ITEMS.len()];
    let mut cars: Vec<(&DbCar, Vec<f64>, usize)> = Vec::new();
    for c in &rows.cars {
        let built = stock_setup(rows, c)
            .map_err(|e| e.to_string())
            .and_then(|t| raced(rows, &t, fill));
        let s0 = match built {
            Ok(x) => x,
            Err(e) => {
                out.left_out.push(format!("{:#x}: stock spec: {e}", c.id));
                continue;
            }
        };
        let Some(v0) = values(&s0) else {
            out.left_out.push(format!("{:#x}: no engine curve", c.id));
            continue;
        };
        let g = group(c.upgrades_flag != 0, s0.engine.turbo.gauge_max_x10 != 0);
        cars.push((c, v0, g));
    }
    out.cars = cars.len();
    for (_, _, g) in &cars {
        out.group_cars[*g] += 1;
    }
    let prices: Vec<f64> = cars
        .iter()
        .filter(|c| c.0.price > 0)
        .map(|c| f64::from(c.0.price))
        .collect();
    let powers: Vec<f64> = cars.iter().map(|c| c.1[ix("power_kw")]).filter(|p| *p > 0.0).collect();
    out.price_edges = edges(&prices);
    out.power_edges = edges(&powers);
    let generic = title_gt2::rows::car_key("00000").unwrap_or(0);
    for (c, v0, g) in &cars {
        let stock = stock_parts(c);
        for (item, &(kind, _)) in ITEMS.iter().enumerate() {
            let it = u8::try_from(item).unwrap_or(u8::MAX);
            let Some(index) = shop.find_item(c.id, it) else {
                continue;
            };
            let Some(price) = shop.item_price(c.id, it) else {
                continue;
            };
            let Some(k) = slot(kind) else { continue };
            offered_by_group[item][*g] += 1;
            let own = shop.find_item(generic, it) != Some(index) || c.id == generic;
            let idx = u16::try_from(index).unwrap_or(u16::MAX);
            let mut parts = stock;
            parts.set(k, idx);
            if kind == "tires" {
                parts.set(PartKind::TiresRear, idx);
            }
            let same = parts == stock;
            let fitted = stock_setup_parts(rows, parts, c.maker)
                .map_err(|e| e.to_string())
                .and_then(|t| raced(rows, &t, fill));
            let Some(v1) = fitted.ok().and_then(|s| values(&s)) else {
                out.left_out
                    .push(format!("{:#x}: item {item}: fitted spec not built", c.id));
                continue;
            };
            let stock_row = row_text(rows, kind, usize::from(stock.get(k))).map(|t| fields(&t));
            let fit_row = row_text(rows, kind, index).map(|t| fields(&t));
            let row = match (stock_row, fit_row) {
                (Some(a), Some(b)) => a
                    .into_iter()
                    .zip(b)
                    .filter(|(x, _)| !matches!(x.0.as_str(), "owner" | "price" | "stage"))
                    .map(|(x, y)| (x.0, x.1, y.1))
                    .collect(),
                _ => Vec::new(),
            };
            samples[item].push(Sample {
                car_price: f64::from(c.price),
                power: v0[ix("power_kw")],
                own,
                same,
                price: f64::from(price),
                spec: v0.iter().copied().zip(v1).collect(),
                row,
            });
        }
    }
    for (item, &(kind, stage)) in ITEMS.iter().enumerate() {
        let s = &samples[item];
        let measured: Vec<&Sample> = s.iter().filter(|x| !x.same).collect();
        let spec = METRICS
            .iter()
            .enumerate()
            .map(|(m, def)| {
                let pairs: Vec<(f64, f64)> = measured.iter().map(|x| x.spec[m]).collect();
                change(def.name, def.unit, &pairs)
            })
            .filter(|c| c.changed > 0)
            .collect();
        let mut by_field: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        for x in &measured {
            for (n, a, b) in &x.row {
                if !by_field.contains_key(n) {
                    order.push(n.clone());
                }
                by_field.entry(n.clone()).or_default().push((*a, *b));
            }
        }
        let row = order
            .iter()
            .filter_map(|n| by_field.get(n).map(|p| change(n, "", p)))
            .filter(|c| c.changed > 0)
            .collect();
        let sp = ix("gear_spread");
        let mut exps: Vec<f64> = measured
            .iter()
            .map(|x| x.spec[sp])
            .filter(|(a, b)| *a > 1.0 && *b > 1.0 && a != b)
            .map(|(a, b)| b.ln() / a.ln())
            .collect();
        let mut price: Vec<f64> = s.iter().map(|x| x.price).collect();
        let mut share: Vec<f64> = s
            .iter()
            .filter(|x| x.car_price > 0.0)
            .map(|x| x.price / x.car_price)
            .collect();
        let med = |v: Vec<f64>| -> Option<f64> {
            let mut v = v;
            spread(&mut v).map(|x| x[1])
        };
        let mut by_price = [None; 4];
        let mut by_power = [None; 4];
        for b in 0..4 {
            by_price[b] = med(s
                .iter()
                .filter(|x| x.car_price > 0.0 && band(&out.price_edges, x.car_price) == b)
                .map(|x| x.price)
                .collect());
            by_power[b] = med(s
                .iter()
                .filter(|x| x.power > 0.0 && band(&out.power_edges, x.power) == b)
                .map(|x| x.price)
                .collect());
        }
        let mut rate = [None; 4];
        for (gi, r) in rate.iter_mut().enumerate() {
            if out.group_cars[gi] > 0 {
                *r = Some(offered_by_group[item][gi] as f64 / out.group_cars[gi] as f64);
            }
        }
        out.items.push(ItemEffect {
            item: u8::try_from(item).unwrap_or(u8::MAX),
            kind,
            stage,
            offered: s.len(),
            own: s.iter().filter(|x| x.own).count(),
            same_as_stock: s.iter().filter(|x| x.same).count(),
            spec,
            row,
            price: spread(&mut price),
            price_share: spread(&mut share),
            price_by_car_price: by_price,
            price_by_power: by_power,
            offer_rate: rate,
            spread_exponent: spread(&mut exps),
        });
    }
    out
}
