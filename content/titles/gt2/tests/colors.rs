//! The check of GT2's dealer color lists:
//! (`title_gt2::colors`) against the car models on the disc, against the installed cars' `Car.visual.paints`, and
//! against the garage cars of real memory cards. It prints the counts the proposal quotes and fails only on what the
//! mapping rule depends on:
//!
//! * every model's paint code letters (`.cdp`) are its dealer list's letters, in the same order;
//! * every installed GT2 car has one paint per dealer color, paint `j` named as dealer color `j` is (the disc's name,
//!   else the drawing's `paint j (<letter>)`);
//! * every used-lot row's color letter is in its car's list;
//! * every card car whose body is on the disc has a color letter of that body's list.
//!
//! `cargo test --release -p title-gt2 --test colors -- --ignored --nocapture`. `GT2_DISC` (the disc image, the US
//! Simulation v1.0 image), `GT2_INSTALLED` (the installed OVol, default `~/.cache/gt-legacy/ovol/gt2`), `GT2_CARDS` (a
//! folder of `.mcd` card copies, default `~/.cache/gt-legacy/lots/cards`; no folder: the card part is reported as not
//! run).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use title_gt2::colors::{DealerColors, MOST, place_of};
use title_gt2::draw::cdp;
use title_gt2::rows::{car_code, car_key};
use title_gt2::usedcar::Lots;
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn path(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(default))
}

/// A save's language byte and its garage cars as (car, body, the color word).
type Garage = (u8, Vec<(u32, u32, u32)>);

/// A card's garage: (car, body, the color word at +4) per car, and the save's language byte. GT2 (US)'s file
/// `BASCUS-94455GAME`, the save block past the file's 0x200 header; garage count at 0x3C74, 164-byte cars from
/// 0x3C78 (the game's card import reads the same places).
fn card(b: &[u8]) -> Option<Garage> {
    if b.len() != 131_072 {
        return None;
    }
    let frame = |k: usize| &b[128 * k..128 * k + 128];
    let first = (1..16).find(|&k| frame(k)[0] == 0x51 && frame(k)[10..26] == *b"BASCUS-94455GAME")?;
    let mut file = Vec::new();
    let mut k = first;
    for _ in 0..15 {
        file.extend_from_slice(&b[8192 * k..8192 * k + 8192]);
        let next = u16::from_le_bytes([frame(k)[8], frame(k)[9]]);
        if next == 0xFFFF {
            break;
        }
        k = usize::from(next) + 1;
        if !(1..16).contains(&k) {
            return None;
        }
    }
    let save = file.get(0x200..)?;
    let u32_at = |o: usize| save.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let count = save
        .get(0x3C74..0x3C76)
        .map(|s| i16::from_le_bytes([s[0], s[1]]))?
        .clamp(0, 100);
    let mut cars = Vec::new();
    for i in 0..usize::try_from(count).ok()? {
        let base = 0x3C78 + 164 * i;
        cars.push((u32_at(base)?, u32_at(base + 0x8C)?, u32_at(base + 4)?));
    }
    Some((*save.first()?, cars))
}

fn cards(dir: &Path) -> Vec<Vec<u8>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    files
        .iter()
        .filter(|p| p.extension().is_some_and(|x| x == "mcd" || x == "mcr"))
        .filter_map(|p| std::fs::read(p).ok())
        .collect()
}

#[test]
#[ignore = "needs a GT2 disc image and an installed GT2 OVol"]
fn dealer_colors_map_to_paints() {
    let disc_path = std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image");
    let img = Image::open(&disc_path).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let colors = DealerColors::open(&gt2).expect("the color files");
    let o = Ovol::open(&path("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let mut fail = Vec::new();

    // 1. the lists
    let total: usize = colors.cars.values().map(Vec::len).sum();
    let named: usize = colors.cars.values().flatten().filter(|c| !c.name.is_empty()).count();
    let most = colors.cars.values().map(Vec::len).max().unwrap_or(0);
    let names: BTreeSet<&str> = colors
        .cars
        .values()
        .flatten()
        .map(|c| c.name.as_str())
        .filter(|n| !n.is_empty())
        .collect();
    let fully_named = colors
        .cars
        .values()
        .filter(|l| l.iter().all(|c| !c.name.is_empty()))
        .count();
    let dup = colors
        .cars
        .values()
        .filter(|l| {
            let s: BTreeSet<u8> = l.iter().map(|c| c.code.to_ascii_lowercase()).collect();
            s.len() != l.len()
        })
        .count();
    println!(
        "lists: {} cars, {total} colors ({named} named, {} distinct names), most on a car {most}, {fully_named} cars with every color named, {dup} lists with a letter twice (case folded)",
        colors.cars.len(),
        names.len()
    );
    assert!(most <= MOST && dup == 0);

    // 2. the model's letters, 3. the installed car's paints
    let (mut models, mut same, mut records, mut complete, mut priced, mut priced_complete) = (0, 0, 0, 0, 0, 0);
    let (mut paints, mut paint_named, mut paint_plain, mut code_set, mut one_paint) = (0, 0, 0, 0, 0);
    let mut kinds: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (&key, list) in &colors.cars {
        let code = car_code(key);
        let letters: Vec<u8> = list.iter().map(|c| c.code).collect();
        match gt2
            .file(&format!("carobj/{code}.cdp.gz"))
            .map(title_gt2::gz::maybe_gunzip)
        {
            Some(Ok(d)) => {
                models += 1;
                let t = cdp::parse(&d).expect("a car texture");
                let model: Vec<u8> = t
                    .codes
                    .iter()
                    .map(|c| u8::try_from(u32::from(*c)).unwrap_or(0))
                    .collect();
                if model == letters {
                    same += 1;
                } else {
                    kinds
                        .entry("model letters are not the dealer list's")
                        .or_default()
                        .push(code.clone());
                }
            }
            _ => kinds.entry("no model on the disc").or_default().push(code.clone()),
        }
        let id = format!("gt2-{code}");
        let Some(car) = o.read_record::<Car>(&Key {
            id: id.clone(),
            kind: Kind::Car.tag(),
            sub: 0,
        }) else {
            kinds.entry("no installed car record").or_default().push(code.clone());
            continue;
        };
        let car = car.expect("the car decodes");
        records += 1;
        let p = &car.visual.paints;
        paints += p.len();
        code_set += p.iter().filter(|x| !x.code.is_empty()).count();
        one_paint += usize::from(p.len() == 1);
        // item version 14: each paint's chip is the dealer entry's stored color
        let x = |v: u16| ((v << 3) | (v >> 2)) as u8;
        let chips: Vec<[u8; 3]> = list
            .iter()
            .map(|c| [x(c.swatch & 31), x((c.swatch >> 5) & 31), x((c.swatch >> 10) & 31)])
            .collect();
        if car.paint_swatches.as_ref() != Some(&chips) {
            fail.push(format!("{code}: color chips {:?}, the disc's {chips:?}", car.paint_swatches));
        }
        let mut ok = p.len() == list.len();
        if !ok {
            kinds
                .entry("paint count is not the dealer list's")
                .or_default()
                .push(format!("{code} {} / {}", p.len(), list.len()));
        }
        for (j, (paint, color)) in p.iter().zip(list).enumerate() {
            let plain = format!("paint {j} ({})", char::from(color.code));
            let single = p.len() == 1 && paint.name == "paint 0";
            if !color.name.is_empty() && paint.name == color.name {
                paint_named += 1;
            } else if color.name.is_empty() && (paint.name == plain || single) {
                paint_plain += 1;
            } else if single && !color.name.is_empty() {
                kinds
                    .entry("a one-paint car's paint is not named from the disc")
                    .or_default()
                    .push(format!("{code} {:?} / {:?}", paint.name, color.name));
            } else {
                ok = false;
                kinds
                    .entry("paint name is not the dealer color's")
                    .or_default()
                    .push(format!("{code} {j}: {:?} / {:?}", paint.name, color.name));
            }
            let want = if p.len() == 1 { 0 } else { j as u32 + 1 };
            if paint.variant != want {
                ok = false;
                kinds
                    .entry("paint variant is not its place + 1")
                    .or_default()
                    .push(format!("{code} {j}: {}", paint.variant));
            }
        }
        complete += usize::from(ok);
        if car.description.price.is_some() {
            priced += 1;
            priced_complete += usize::from(ok);
        }
    }
    println!(
        "models: {models} with a .cdp, {same} with the dealer list's letters in the same order\ninstalled: {records} car records, {complete} map completely (one paint per dealer color, in order); of the {priced} with a price, {priced_complete}\npaints: {paints} ({paint_named} carry the disc's name, {paint_plain} the drawing's plain name for a color the disc does not name); Paint.code set on {code_set}; {one_paint} cars with one paint"
    );
    for (k, v) in &kinds {
        println!(
            "  exception: {k}: {} ({})",
            v.len(),
            v.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        );
    }
    if models != same {
        fail.push("a model's letters differ from its dealer list".to_string());
    }
    if records != complete {
        fail.push("an installed car's paints differ from its dealer list".to_string());
    }

    // 4. the used lots' letters
    let lots = Lots::open(&gt2).expect(".usedcar");
    let lot_cars: BTreeSet<u32> = lots.rows.iter().map(|r| r.car).collect();
    let stray = lots
        .rows
        .iter()
        .filter(|r| place_of(colors.of(r.car).iter().map(|c| c.code), r.color).is_none())
        .count();
    let unpriced: Vec<String> = lot_cars
        .iter()
        .filter(|c| {
            o.read_record::<Car>(&Key {
                id: format!("gt2-{}", car_code(**c)),
                kind: Kind::Car.tag(),
                sub: 0,
            })
            .and_then(Result::ok)
            .is_none_or(|car| car.description.price.is_none())
        })
        .map(|c| car_code(*c))
        .collect();
    println!(
        "used lots: {} rows, {} cars, {stray} rows whose letter is not in the car's list, {} cars with no installed record or no new price ({})",
        lots.rows.len(),
        lot_cars.len(),
        unpriced.len(),
        unpriced.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
    );
    if stray != 0 {
        fail.push("a used row's letter is not in its car's list".to_string());
    }

    // 5. real saved cars
    let dir = path("GT2_CARDS", ".cache/gt-legacy/lots/cards");
    let files = cards(&dir);
    if files.is_empty() {
        println!("cards: NOT RUN (no .mcd under {})", dir.display());
    } else {
        let mut seen: BTreeMap<(u32, u32, u32), usize> = BTreeMap::new();
        let (mut read, mut cars) = (0, 0);
        let mut languages = BTreeSet::new();
        for b in &files {
            if let Some((language, garage)) = card(b) {
                read += 1;
                languages.insert(language);
                cars += garage.len();
                for c in garage {
                    *seen.entry(c).or_default() += 1;
                }
            }
        }
        let (mut ok, mut modified, mut modified_own, mut off_disc, mut bad) = (0, 0, 0, Vec::new(), Vec::new());
        let mut places = BTreeSet::new();
        for &(car, body, word) in seen.keys() {
            let letter = u8::try_from(word).unwrap_or(0);
            let list: Vec<u8> = colors.of(body).iter().map(|c| c.code).collect();
            if list.is_empty() {
                off_disc.push(format!("{} {:?}", car_code(body), char::from(letter)));
                continue;
            }
            match place_of(list.iter().copied(), letter) {
                Some(p) => {
                    ok += 1;
                    places.insert(p);
                    if body != car {
                        modified += 1;
                        let road = colors.of(car).iter().map(|c| c.code);
                        modified_own += usize::from(place_of(road, letter).is_some());
                    }
                }
                None => bad.push(format!("{} body {} word {word:#x}", car_code(car), car_code(body))),
            }
        }
        println!(
            "cards: {} files, {read} with a GT2 save (languages {languages:?}), {cars} garage cars, {} distinct (car, body, color); {ok} have a letter of the body's list (places {places:?}), of them {modified} run a racing-modification body ({modified_own} of whose letters are also in the road car's list); {} name a body not on this disc ({}); {} do not map",
            files.len(),
            seen.len(),
            off_disc.len(),
            off_disc.join(", "),
            bad.len()
        );
        for b in &bad {
            println!("  {b}");
        }
        if !bad.is_empty() {
            fail.push("a card car's color is not a letter of its body's list".to_string());
        }
    }
    assert!(car_key("00000").is_some());
    assert!(fail.is_empty(), "{fail:?}");
}
