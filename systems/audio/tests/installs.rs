//! CARSOUND: every title's install links its cars to `EngineSound` records, and one car per title loads and decodes.
//! Needs installs made with GT1 install 4, GT2 items 10, GT3 data 14, GT4 data 16 under `SOUND_INSTALLS` (default
//! `~/.cache/gt-legacy/ovol`, one folder per title).
//!
//! `cargo test --release -p audio --test installs -- --ignored --nocapture`

use audio::tires::Skid;
use std::path::PathBuf;

use ovol::io::read::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::engine_sound::EngineSound;

fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

#[test]
#[ignore = "needs the four installs with engine sound records (SOUND_INSTALLS)"]
fn every_title_links_its_cars_and_one_car_decodes() {
    let base = std::env::var_os("SOUND_INSTALLS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol")
        });
    for title in ["gt1", "gt2", "gt3", "gt4"] {
        let root = base.join(title);
        let o = Ovol::open(&root).expect("the install");
        let mut ids: Vec<String> = std::fs::read_dir(root.join(title).join("cars"))
            .expect("cars folder")
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".ovf").map(String::from))
            .collect();
        ids.sort();
        let (mut linked, mut missing, mut first) = (0, 0, None);
        for id in &ids {
            let Some(Ok(c)) = o.read_record::<Car>(&key(id, Kind::Car)) else {
                continue;
            };
            let Some(r) = c.engine_sound else { continue };
            match o.read_record::<EngineSound>(&key(&r.part, Kind::EngineSound)) {
                Some(Ok(_)) => {
                    linked += 1;
                    first.get_or_insert(id.clone());
                }
                _ => missing += 1,
            }
        }
        assert_eq!(missing, 0, "{title}: cars naming a record that is not there");
        let car = first.unwrap_or_else(|| panic!("{title}: no car with an engine sound"));
        let b = audio::bank::load(&root, &car, 0).unwrap().expect("its banks");
        let n = |b: &Option<audio::bank::Bank>| b.as_ref().map_or(0, |b| b.recordings.len());
        assert!(n(&b.engine) > 0, "{title} {car}: no engine recordings");
        println!(
            "{title}: {linked} of {} cars linked; {car} plays {} (engine {}, exhaust {:?} {}, blow-off {}, squeal {})",
            ids.len(),
            b.id,
            n(&b.engine),
            b.exhaust_role,
            n(&b.exhaust),
            b.blow_off.is_some(),
            b.squeal.is_some()
        );
    }
}

/// Every title's cars have a squeal, a curb and a dirt sound: GT3's squeal is GT2's recording a little lower, GT4's its
/// own, GT1 has GT2's; alone, without GT2, a title has its own squeal or none.
#[test]
#[ignore = "needs the four installs (SOUND_INSTALLS)"]
fn every_titles_tires_are_heard() {
    let base = std::env::var_os("SOUND_INSTALLS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol"));
    let [gt1, gt2, gt3, gt4] = ["gt1", "gt2", "gt3", "gt4"].map(|t| base.join(t));
    let shelf = audio::bank::Shelf::new(&[gt1.clone(), gt2.clone(), gt3.clone(), gt4.clone()]);
    let car = |root: &PathBuf, id: &str| shelf.load(root, id, 0).unwrap().expect("its banks");
    let cars = [(&gt2, "gt2-nr34n"), (&gt1, "gt1-arcade-00"), (&gt3, "gt3-li0002"), (&gt4, "gt4-chev0016")];
    let [two, one, three, four] = cars.map(|(r, id)| {
        let b = car(r, id);
        assert_eq!(b.loops_error, None, "{id}");
        let l = b.loops.as_ref().expect("the loops");
        // (GT3's and GT4's cars have their own)
        let own = b.own.as_ref().is_some_and(|o| o.rumble.is_some() && o.loose.is_some() && o.dirt.is_some() && o.road.is_some() && o.cabin.is_some() && o.wind.is_some());
        assert_eq!((l[1].is_some(), l[2].is_some(), own), if b.skid == Skid::Still { (true, true, false) } else { (false, false, true) }, "{id}");
        assert_eq!((l[0].is_some(), b.blow_off.is_some()), (false, !id.starts_with("gt1")), "{id}: no whine, the turbo's blow-off");
        b.squeal.expect("a squeal")
    });
    assert_eq!((one.pitch, &one.samples), (two.pitch, &two.samples));
    assert_eq!((three.pitch, &three.samples), (967, &two.samples));
    assert_eq!((four.pitch, four.samples.len(), four.loop_start), (2418, 22_988, Some(14_588)));
    // (`clash` and `clash2`, one for both in GT2)
    let lengths = cars.map(|(r, id)| car(r, id).crash.map(|c| (c.wall.samples.len(), c.car.samples.len())));
    println!("the crashes: {lengths:?}");
    assert!(lengths.iter().all(Option::is_some) && lengths[0] == lengths[1]);
    let skid = cars.map(|(r, id)| car(r, id).skid);
    assert_eq!(skid, [Skid::Still, Skid::Still, Skid::Gt3, Skid::Gt4]);
    let alone = audio::bank::Shelf::default();
    let own = |r| alone.tires(r).unwrap();
    assert!(own(&gt1).squeal.is_none() && own(&gt3).squeal.is_some() && own(&gt4).squeal.is_some());
    // the blow-off is the title's, with or without GT2
    for root in [&gt3, &gt4] {
        let t = own(root);
        assert!(t.why.is_none() && t.loops.is_some_and(|l| l[0].is_none() && l[1].is_none()));
        assert!(t.blow_off.is_some_and(|b| b.loop_start.is_none() && b.samples.len() >= 7952));
    }
}
