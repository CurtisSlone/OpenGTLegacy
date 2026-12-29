//! `car_dump <ovol> <id>...`: a car record's description, spec, rows and tuning as Debug text (a look, not a gate).
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let o = Ovol::open(std::path::Path::new(&a[0])).expect("open");
    if a.len() == 1 {
        for (_, v) in &o.volumes {
            for i in 0..v.index.len() {
                let r = v.index.row(i);
                if r.kind == Kind::Car.tag() {
                    println!("{}", v.index.id(r.id));
                }
            }
        }
        return;
    }
    if a[1] == "census" {
        let mut n = std::collections::BTreeMap::<String, usize>::new();
        let mut ids = Vec::new();
        for (_, v) in &o.volumes {
            for i in 0..v.index.len() {
                let r = v.index.row(i);
                if r.kind == Kind::Car.tag() {
                    ids.push(v.index.id(r.id).to_string());
                }
            }
        }
        for id in &ids {
            let k = Key {
                id: id.clone(),
                kind: Kind::Car.tag(),
                sub: 0,
            };
            let Some(Ok(c)) = o.read_record::<Car>(&k) else {
                *n.entry("unreadable".into()).or_default() += 1;
                continue;
            };
            let s = &c.spec;
            let mut f = |k: &str, b: bool| {
                if b {
                    *n.entry(k.into()).or_default() += 1
                }
            };
            f("all", true);
            f(&format!("kind {:?}", c.description.kind), true);
            f("diffs", s.diffs[0].is_some());
            f("toe", s.axles[0].toe_rad.is_some());
            f("spring_index", s.axles[0].spring_index.is_some());
            f("spring_npm", s.axles[0].spring_npm.is_some());
            f("turbo", s.engine.turbo.is_some());
            f("mass", s.body.mass_kg.is_some());
            f("torque_curve", s.engine.torque_curve.is_some());
            f("ratios", s.gearbox.ratios.is_some());
            f("tires size", s.tires[0].size.width_m.is_some());
            f("compound", s.tires[0].compound.is_some());
            f("tuning", c.tuning.is_some());
            f("rows", !c.rows.is_empty());
            f("sound", c.engine_sound.is_some());
            f("lods", !c.visual.lods.is_empty());
            f("wheels", !c.visual.wheels.is_empty());
            f("box_m", s.body.box_m.is_some());
            f("steer bands", s.steering.bands.is_some());
            f("surface", s.surface_grip.is_some());
            f("brakes", s.brakes.torque_nm[0].is_some());
            f("length", s.body.length_m.is_some());
            f("variant_of", c.description.variant_of.is_some());
        }
        for (k, v) in n {
            println!("{k}: {v}");
        }
        return;
    }
    for id in &a[1..] {
        let k = Key {
            id: id.clone(),
            kind: Kind::Car.tag(),
            sub: 0,
        };
        let c: Car = o.read_record(&k).expect("none").expect("decode");
        println!(
            "{id}\n{:#?}\n{:#?}\n{:#?}\n{:#?}\n{:#?}",
            c.description, c.spec, c.rows, c.tuning, c.engine_sound
        );
        println!("wheels {:?}", c.visual.wheels);
        println!("lods {:?}", c.visual.lods);
        println!("placement {:?}", c.visual.placement);
    }
}

/// `census`: per title the count of records holding a few fields.
#[allow(dead_code)]
pub fn census() {}
