//! The used lot of every GT Mode day 1 to
//! 600 in every region, the game's own (`title_gt2::usedcar::Lots::lot` on the disc's `.usedcar` and `.carinfoa`)
//! against
//! the earlier port's `UsedCarFile::lot` on the same disc. The earlier port's side is `tools/legacy-ref lots`
//! (`lots.tsv`: a `lot` line per day and region, then its `row` lines: maker list, car, price, color letter).
//!
//! `cargo test -p title-gt2 --test lots -- --ignored --nocapture`. `GT2_DISC` (the disc image, the US
//! Simulation v1.0 image), `GT2_LOTS_REF` (legacy-ref's output folder, default
//! `~/.cache/gt-legacy/lots/legacy-ref`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use title_disc::image::Image;
use title_gt2::usedcar::{Lots, MAKERS, PERIODS, Region, UsedRow, period_of};
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

#[test]
#[ignore = "needs a GT2 disc image and legacy-ref's lots.tsv"]
fn lots_equal_legacy() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let lots = Lots::open(&gt2).expect(".usedcar and .carinfoa");
    let dir = std::env::var_os("GT2_LOTS_REF")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/lots/legacy-ref"));
    let tsv = std::fs::read_to_string(dir.join("lots.tsv")).expect("legacy-ref's lots.tsv");

    // the earlier port's lots: (day, region language, period, rows)
    let mut legacy: Vec<(u32, u8, u8, Vec<UsedRow>)> = Vec::new();
    for line in tsv.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f.as_slice() {
            ["lot", day, region, period, _] => legacy.push((
                day.parse().unwrap(),
                region.parse().unwrap(),
                period.parse().unwrap(),
                Vec::new(),
            )),
            ["row", maker, car, price, color] => {
                let (_, _, period, rows) = legacy.last_mut().expect("a lot line first");
                rows.push(UsedRow {
                    period: *period,
                    maker: maker.parse().unwrap(),
                    car: car.parse().unwrap(),
                    price: price.parse().unwrap(),
                    color: color.parse().unwrap(),
                });
            }
            _ => panic!("lots.tsv: {line:?}"),
        }
    }

    let (mut rows, mut bad) = (0usize, Vec::new());
    let mut seen = BTreeSet::new();
    let mut makers = BTreeSet::new();
    for (day, language, period, want) in &legacy {
        let region = Region::of_language(*language);
        seen.insert((*day, region));
        let got = lots.lot(*day, region);
        rows += got.len();
        makers.extend(got.iter().map(|r| r.maker));
        if period_of(*day) != *period || &got != want {
            bad.push(format!(
                "day {day} {region:?}: {} rows (period {}), legacy {} (period {period})",
                got.len(),
                period_of(*day),
                want.len()
            ));
        }
    }
    // every day 1..=600 in every region was compared, and every maker list is within GT2's 39
    for day in 1..=600 {
        for region in Region::ALL {
            assert!(seen.contains(&(day, region)), "day {day} {region:?} not in lots.tsv");
        }
    }
    assert!(makers.iter().all(|m| usize::from(*m) < MAKERS));
    let stored = lots.rows.len();
    let by_region: Vec<String> = Region::ALL
        .iter()
        .map(|r| {
            let n: usize = (0..PERIODS).map(|p| lots.lot(10 * p as u32, *r).len()).sum();
            format!("{r:?} {n}")
        })
        .collect();
    println!(
        "lots: {} day-region lots, {rows} rows compared, {} differ; {stored} stored rows in {PERIODS} periods, maker lists used {makers:?}; rows sold per 600-day cycle: {}",
        legacy.len(),
        bad.len(),
        by_region.join(", ")
    );
    for b in bad.iter().take(20) {
        println!("  {b}");
    }
    assert!(bad.is_empty() && legacy.len() == 2400);
}

/// The `UsedLots` record (item version 13) says what the disc's rows say: every row's car, price and color letter,
/// in order, and the region flags; a lot of a day is the decoder's.
#[test]
#[ignore = "needs a GT2 disc image"]
fn the_record_holds_every_row() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let lots = Lots::open(&gt2).expect(".usedcar and .carinfoa");
    let colors = title_gt2::colors::DealerColors::open(&gt2).expect("colors");
    let (r, gone) = lots.record(&colors).expect("the record");
    assert!(gone.is_empty(), "{gone:?}");
    assert_eq!((r.lots.len(), usize::from(r.days_per_lot), r.cars.len()), (PERIODS, 10, 198));
    assert!(r.cars.windows(2).all(|w| w[0].car < w[1].car));
    let mut n = 0;
    for day in (0..600).step_by(10) {
        let k = r.lot_of(day).unwrap();
        assert_eq!(k, usize::from(period_of(day)));
        let want = lots.period(period_of(day));
        assert_eq!(r.lots[k].len(), want.len());
        for (a, b) in r.lots[k].iter().zip(want) {
            let car = &r.cars[usize::from(a.car)];
            assert_eq!(car.car, format!("gt2-{}", title_gt2::rows::car_code(b.car).to_ascii_lowercase()));
            assert_eq!((a.price, u32::from(car.hidden)), (b.price, lots.hide_flags(b.car) & 15));
            assert_eq!(colors.of(b.car)[usize::from(a.paint)].code.to_ascii_lowercase(), b.color.to_ascii_lowercase());
            n += 1;
        }
    }
    println!("{n} rows of {} cars equal", r.cars.len());
    assert_eq!(n, 14_271);
}
