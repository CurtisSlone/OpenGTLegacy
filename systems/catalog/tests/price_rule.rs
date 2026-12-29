//! The price rule against a saved report of the prices it must give (section 6: every car with a spec and no
//! price).
//! `GTL_INSTALLED`: the folder of gt1 .. gt4; `GTL_PRICE_REPORT`: the report.

use std::path::PathBuf;

use catalog::price::{From, computed};

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED) and the saved price report (GTL_PRICE_REPORT)"]
fn the_rule_gives_the_studys_prices() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy");
    let base = std::env::var_os("GTL_INSTALLED").map_or(home.join("ovol"), PathBuf::from);
    let report = std::env::var_os("GTL_PRICE_REPORT").map_or(home.join("lots/prices/report.txt"), PathBuf::from);
    let paths: Vec<PathBuf> = ["gt1", "gt2", "gt3", "gt4"].iter().map(|t| base.join(t)).collect();
    let ovols: Vec<_> = paths
        .iter()
        .map(|p| ovol::io::Ovol::shared(p).expect("an install"))
        .collect();
    let roots: Vec<catalog::Root<'_>> = paths.iter().zip(&ovols).map(|(path, ovol)| catalog::Root { path, ovol }).collect();
    let cars = catalog::cars::Installed::read(&roots).cars;
    let t = std::time::Instant::now();
    let got = computed(&cars);
    println!("{} cars priced in {:.1} ms", got.len(), t.elapsed().as_secs_f64() * 1000.0);

    let text = std::fs::read_to_string(&report).expect("the report");
    let (mut seen, mut wrong) = (0, Vec::new());
    for l in text.lines().filter(|l| l.contains(" stored ") || l.contains(" no value ")) {
        // `ID NAME .. stored N rule PRICE fit PRICE (twin A, B | like A P, B P, C P)`
        let Some((head, rest)) = l.split_once(" rule ") else { continue };
        let id = head.split_whitespace().next().unwrap_or_default();
        let price: u32 = rest.split_whitespace().next().unwrap_or_default().replace(',', "").parse().expect("a price");
        let how = rest.split_once('(').map_or("", |(_, h)| h.trim_end_matches(')'));
        seen += 1;
        let ok = got.get(id).is_some_and(|g| {
            let (twin, ids) = match &g.from {
                From::Twins(v) => (true, v),
                From::Similar(v) => (false, v),
            };
            let mut named: Vec<&str> = how.split([' ', ',']).filter(|w| w.contains('-')).collect();
            let mut ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            if twin {
                named.sort_unstable();
                ids.sort_unstable();
            }
            g.price == price && twin == how.starts_with("twin") && named == ids
        });
        if !ok {
            wrong.push(format!("{l}\n    here: {:?}", got.get(id)));
        }
    }
    assert!(wrong.is_empty(), "{} of {seen} differ:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!((seen, got.len()), (127, 127));
}
