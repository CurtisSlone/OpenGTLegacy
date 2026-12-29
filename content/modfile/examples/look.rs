//! Prints what an installed car says of itself: `look <ovol root of one title> <car id>`. For checking an install
//! by hand after a mod was added.

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::gt2_classic::{CARS_ID, Gt2Classic};
use ovol::models::records::origin::Origin;
use ovol::models::records::texture::TexSet;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (Some(root), Some(id)) = (a.get(1), a.get(2)) else {
        eprintln!("look <ovol root of one title> <car id>");
        std::process::exit(2);
    };
    let key = |kind: Kind| Key { id: id.clone(), kind: kind.tag(), sub: 0 };
    let o = match Ovol::open(std::path::Path::new(root)) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{root}: {e}");
            std::process::exit(1);
        }
    };
    match o.read_record::<Car>(&key(Kind::Car)) {
        Some(Ok(c)) => {
            println!("{}: names {:?} label {:?}", c.id, c.description.names, c.description.label);
            println!("  mass {:?} kg, power {:?} W, price {:?}", c.spec.body.mass_kg, c.spec.engine.rated.power_w, c.description.price);
            println!("  paints {:?}", c.visual.paints.iter().map(|p| (&p.name, p.variant)).collect::<Vec<_>>());
            println!("  tuning {}", if c.tuning.is_some() { "yes" } else { "no" });
        }
        other => println!("{id}: no car ({:?})", other.map(|r| r.err().map(|e| e.to_string()))),
    }
    if let Some(Ok(t)) = o.read_record::<TexSet>(&key(Kind::TexSet)) {
        println!("  textures {}", t.textures.len());
    }
    if let Some(Ok(g)) = o.read_record::<Origin>(&key(Kind::Origin)) {
        println!("  found on {:?}", g.found_on.iter().map(|f| (&f.disc, &f.code)).collect::<Vec<_>>());
        for s in &g.made_by {
            println!("  made by {} {:?} {:?}", s.tool.name, s.tool.version, s.settings);
        }
        println!("  parts {:?}", g.parts.iter().map(|p| &p.role).collect::<Vec<_>>());
    }
    // A GT2 car: the mass in the rows the classic physics reads (its mod's own record, else the game's).
    if let Some(code) = id.strip_prefix("gt2-") {
        let (code, tag) = code.split_once('~').map_or((code, None), |(c, t)| (c, Some(t)));
        let rows_id = tag.map_or(CARS_ID.to_string(), |t| format!("{CARS_ID}~{t}"));
        let key = Key { id: rows_id.clone(), kind: Kind::Gt2Classic.tag(), sub: 0 };
        const A: &[u8] = b"-0123456789abcdefghijklmnopqrstuvwxyz";
        let n = code.bytes().try_fold(0u32, |c, b| A.iter().position(|&x| x == b).map(|p| (c << 6) | p as u32));
        if let Some(Ok(c)) = o.read_record::<Gt2Classic>(&key)
            && let Some(db) = &c.cars
            && let Some(car) = db.cars.iter().find(|c| Some(c.id) == n)
        {
            let mass = db.chassis.get(usize::from(car.part_chassis)).map(|r| r.mass);
            let front = db.tires_front.get(usize::from(car.part_tires_front)).map(|t| t.size);
            let rim = front.and_then(|s| db.tire_size.get(usize::from(s))).map(|s| s.rim);
            println!("  rows {rows_id}: chassis row {} of {} mass {mass:?}, front rim {rim:?}, models {}", car.part_chassis, db.chassis.len(), c.models.as_ref().map_or(0, Vec::len));
        }
    }
    for (name, v) in &o.volumes {
        let c: Option<Catalog> = v.read_record(&Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 }).and_then(Result::ok);
        if let Some(c) = c {
            let mods = c.cars.iter().filter(|l| l.id.contains('~')).count();
            let line = c.cars.iter().find(|l| l.id == *id);
            println!("  catalog of {}: {} cars, {mods} of mods; this car: {:?}", name.dir(), c.cars.len(), line.map(|l| (l.mass_kg, &l.source.edition_of, &l.description.label)));
        }
    }
}
