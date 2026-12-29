//! The generated readers and fills, end to end on the made-up title.

use std::collections::BTreeMap;

use layout_fixture::layouts::{self, Fill, FillError, Value};
use ovol::models::records::car::{CarKind, Description};
use ovol::models::records::paths::Paths;
use ovol::models::records::spec::CarSpec;

struct Ctx {
    rows: BTreeMap<(String, i64), Vec<u8>>,
    spec: CarSpec,
    desc: Description,
}

impl Fill for Ctx {
    fn row(&mut self, s: &str, key: i64) -> Result<Option<Vec<u8>>, FillError> {
        Ok(self.rows.get(&(s.to_string(), key)).cloned())
    }
    fn set(&mut self, path: &str, v: Value) -> Result<(), FillError> {
        let r = if let Some(p) = path.strip_prefix("car.spec.") {
            self.spec.set(p, &v)
        } else if let Some(p) = path.strip_prefix("car.description.") {
            self.desc.set(p, &v)
        } else {
            return Err(FillError(format!("{path}: not a car path")));
        };
        r.map_err(|e| FillError(e.0))
    }
}

#[test]
fn fill_follows_links_and_rules() {
    let tires = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/samples/FixTire/a")).unwrap();
    let mut rows = BTreeMap::new();
    for c in tires.chunks(2) {
        let k = layouts::key_of("FixTire", c).unwrap().unwrap();
        rows.insert(("FixTire".to_string(), k), c.to_vec());
    }
    let mut ctx = Ctx {
        rows,
        spec: CarSpec::default(),
        desc: Description::default(),
    };
    let car = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/samples/FixCar/a")).unwrap();
    assert_eq!(layouts::ROOTS, &[("FixCar", "car"), ("FixRunway", "course")]);
    layouts::fill("FixCar", &car, "", &mut ctx).unwrap().unwrap();
    assert_eq!(ctx.spec.body.mass_kg, Some(1430.0));
    assert_eq!(ctx.spec.tires[0].size.width_m, Some(0.245));
    assert_eq!(ctx.spec.tires[1].size.width_m, Some(0.275));
    assert_eq!(ctx.desc.kind, Some(CarKind::Race));
    assert_eq!(ctx.desc.year, Some(1998));
    // a missing linked row is an error, not a silent gap
    let mut bad = car.clone();
    bad[4] = 9;
    assert!(layouts::fill("FixCar", &bad, "", &mut ctx).unwrap().is_err());
    // the bytes read back exactly
    let r = layouts::FixCar::read(&car).unwrap();
    assert_eq!(r.write(), car);
}

#[test]
fn when_and_also() {
    let g = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/samples/FixGear/a")).unwrap();
    let mut ctx = Ctx {
        rows: BTreeMap::new(),
        spec: CarSpec::default(),
        desc: Description::default(),
    };
    // two gears: the third slot (0) is past the count and fills nothing; 255 = no center split
    layouts::fill("FixGear", &g[..6], "", &mut ctx).unwrap().unwrap();
    assert_eq!(ctx.spec.gearbox.ratios, Some(vec![3.5, 2.0]));
    assert_eq!(ctx.spec.drivetrain.center_split, None);
    // one byte, three paths
    let i = &ctx.spec.body.inertia;
    assert_eq!(
        (i.yaw_kgm2, i.pitch_kgm2, i.roll_kgm2),
        (Some(1500.0), Some(1500.0), Some(750.0))
    );
    let mut ctx = Ctx {
        rows: BTreeMap::new(),
        spec: CarSpec::default(),
        desc: Description::default(),
    };
    layouts::fill("FixGear", &g[6..], "", &mut ctx).unwrap().unwrap();
    assert_eq!(ctx.spec.gearbox.ratios, Some(vec![3.5, 2.0, 1.0]));
    assert_eq!(ctx.spec.drivetrain.center_split, Some(0.5));
}

/// A made-up runway: its header points at two lamps by offset and count; each fills the next lamp of the list.
#[test]
fn offset_links_fill_lists() {
    use ovol::models::records::course::Lighting;
    struct File {
        file: Vec<u8>,
        lighting: Lighting,
    }
    impl Fill for File {
        fn row(&mut self, _: &str, _: i64) -> Result<Option<Vec<u8>>, FillError> {
            Ok(None)
        }
        fn set(&mut self, path: &str, v: Value) -> Result<(), FillError> {
            let p = path
                .strip_prefix("course.lighting.")
                .ok_or_else(|| FillError(path.into()))?;
            self.lighting.set(p, &v).map_err(|e| FillError(e.0))
        }
        fn bytes_at(&mut self, offset: usize, len: usize) -> Result<Option<Vec<u8>>, FillError> {
            Ok(self.file.get(offset..offset + len).map(<[u8]>::to_vec))
        }
    }
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/samples");
    let mut file = std::fs::read(format!("{dir}/FixRunway/a")).unwrap();
    file.extend(std::fs::read(format!("{dir}/FixLamp/a")).unwrap());
    let mut ctx = File {
        file: file.clone(),
        lighting: Lighting::default(),
    };
    layouts::fill("FixRunway", &file[..4], "", &mut ctx).unwrap().unwrap();
    let k: Vec<(u8, bool)> = ctx.lighting.lamps.iter().map(|l| (l.kind, l.distance_law)).collect();
    assert_eq!(k, [(1, true), (3, false)]);
    // an offset past the file is an error, not a silent gap
    file[0] = 9;
    let mut ctx = File {
        file: file.clone(),
        lighting: Lighting::default(),
    };
    assert!(layouts::fill("FixRunway", &file[..4], "", &mut ctx).unwrap().is_err());
}

#[test]
fn after_and_from_self_links() {
    use ovol::models::records::course::Lighting;
    struct File {
        file: Vec<u8>,
        here: Vec<usize>,
        lighting: Lighting,
    }
    impl Fill for File {
        fn row(&mut self, _: &str, _: i64) -> Result<Option<Vec<u8>>, FillError> {
            Ok(None)
        }
        fn set(&mut self, path: &str, v: Value) -> Result<(), FillError> {
            let p = path
                .strip_prefix("course.lighting.")
                .ok_or_else(|| FillError(path.into()))?;
            self.lighting.set(p, &v).map_err(|e| FillError(e.0))
        }
        fn bytes_at(&mut self, offset: usize, len: usize) -> Result<Option<Vec<u8>>, FillError> {
            Ok(self.file.get(offset..offset + len).map(<[u8]>::to_vec))
        }
        fn here(&self) -> Option<usize> {
            self.here.last().copied()
        }
        fn enter(&mut self, at: usize) {
            self.here.push(at);
        }
        fn leave(&mut self) {
            self.here.pop();
        }
    }
    // 4 bytes before the header; the header at 4 (2 lamps after it, one more 8 bytes from its start); lamps at 8,
    // 10 and 12.
    let file = vec![0, 0, 0, 0, 2, 0, 8, 0, 1, 1, 3, 0, 5, 1];
    let mut ctx = File {
        file: file.clone(),
        here: vec![4],
        lighting: Lighting::default(),
    };
    layouts::fill("FixBlock", &file[4..8], "", &mut ctx).unwrap().unwrap();
    let k: Vec<(u8, bool)> = ctx.lighting.lamps.iter().map(|l| (l.kind, l.distance_law)).collect();
    assert_eq!(k, [(1, true), (3, false), (5, true)]);
    assert_eq!(
        ctx.here,
        [4],
        "each linked instance leaves the position stack as it found it"
    );
    // with no known position (a row fill), these links are an error, not a fill at the file start
    let mut ctx = File {
        file: file.clone(),
        here: vec![],
        lighting: Lighting::default(),
    };
    assert!(layouts::fill("FixBlock", &file[4..8], "", &mut ctx).unwrap().is_err());
}

#[test]
fn inverted_fields() {
    // every field but `plain` and `word` is stored inverted (`"invert": true`): reads give the real values, writes
    // give the stored bytes back, and the fill sees the real values
    let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/samples/FixSave/a")).unwrap();
    let r = layouts::FixSave::read(&b).unwrap();
    assert_eq!(r.year, 1998);
    assert_eq!(r.mass, 1430.0);
    assert_eq!(r.kind, layouts::FixSaveKind::Race);
    assert_eq!(r.plain, 5);
    assert_eq!(&r.maker, b"GT3\0");
    assert_eq!(r.delta, -3);
    assert_eq!(r.word, 0x1234);
    assert_eq!(r.gain, 2.5);
    assert_eq!(r.write(), b);
    let mut ctx = Ctx {
        rows: BTreeMap::new(),
        spec: CarSpec::default(),
        desc: Description::default(),
    };
    layouts::fill("FixSave", &b, "", &mut ctx).unwrap().unwrap();
    assert_eq!(ctx.desc.year, Some(1998));
    assert_eq!(ctx.spec.body.mass_kg, Some(1430.0));
    assert_eq!(ctx.desc.kind, Some(CarKind::Race));
    assert_eq!(ctx.desc.maker.as_deref(), Some("GT3"));
    // a changed value writes back inverted
    let mut r2 = r.clone();
    r2.year = 2001;
    let w = r2.write();
    assert_eq!(u16::from_le_bytes([w[0], w[1]]), !2001u16);
    assert_eq!(w[2..], b[2..]);
}

#[test]
fn layouts_pass_the_gate() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/layouts");
    for name in [
        "FixCar",
        "FixTire",
        "FixGear",
        "FixRunway",
        "FixLamp",
        "FixBlock",
        "FixSave",
    ] {
        let p = std::path::Path::new(dir).join(format!("{name}.json"));
        assert!(layout_check::check(&p).unwrap(), "{name} passes");
    }
}
