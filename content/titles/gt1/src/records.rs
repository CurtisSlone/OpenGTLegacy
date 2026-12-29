//! GT1's data records from the disc (installer step 3), as far as GT1's readers go: each car's spec and
//! description from its CARINF rows ([`crate::rows::fill_car`]), the row reference that names them, and the
//! catalog line built from those. The rest of a car record (its drawing) waits for the ported converters (step 4).
//!
//! Not built here (no reader yet): which CAR.DAT body a SPEC code draws (SYSTEM.DAT's
//! body list, which gives the content IDs `gt1-car-<body>`), car names, makers and years, course records (no GT1
//! course reader beyond the layout fill of the header's grid, timing and length).

use ovol::format::{Error, sha256};
use ovol::models::records::car::Description;
use ovol::models::records::catalog::{CarLine, Region, SourceFacts};
use ovol::models::records::model::RowRef;
use ovol::models::records::spec::CarSpec;

use crate::rows::{Database, fill_car};

/// The file the car rows come from, as the part's origin names it.
pub const CARINF: &str = "CARINF.DAT";

/// One car's data as GT1's readers build it.
#[derive(Clone, Debug)]
pub struct CarData {
    /// The five-character car code (`ac2rn`).
    pub code: String,
    /// The stock car as the physics reads it.
    pub spec: CarSpec,
    /// What the car is (the readers fill the price only).
    pub description: Description,
    /// The SPEC row it was read from (no row number: GT1 finds a car's SPEC record by its code).
    pub rows: Vec<RowRef>,
    /// Its SPEC record number (1-based, as rows.rs keys it).
    pub spec_record: u32,
    /// Its engine and stock exhaust sound banks (SPEC +0x176, +0x180; crate::sound).
    pub sound: Option<(u16, u16)>,
}

/// The SPEC record number (1-based, as rows.rs keys it) of `code`.
pub fn spec_record(db: &Database, code: &str) -> Option<u32> {
    (1..)
        .map_while(|k| db.rows.get("SPEC", k).map(|r| (k, r)))
        .find(|(_, r)| r.get(..5) == Some(code.as_bytes()))
        .and_then(|x| u32::try_from(x.0).ok())
}

/// Car `code`'s data from CARINF.
pub fn car(db: &Database, code: &str) -> Result<CarData, Error> {
    let (mut spec, mut description) = (CarSpec::default(), Description::default());
    fill_car(db, code, &mut spec, &mut description)?;
    let k = spec_record(db, code).ok_or_else(|| Error(format!("{code}: no SPEC record")))?;
    let row = db
        .rows
        .get("SPEC", i64::from(k))
        .ok_or_else(|| Error(format!("{code}: SPEC {k} unreadable")))?;
    let rows = vec![RowRef {
        file: CARINF.into(),
        table: "SPEC".into(),
        row: None,
        sha: Some(sha256(row)),
    }];
    Ok(CarData {
        code: code.to_string(),
        spec,
        description,
        rows,
        spec_record: k,
        sound: crate::sound::banks_of(row),
    })
}

/// Every car code's data, in code order (a code that fails is an error for that code only).
pub fn cars(db: &Database) -> Vec<(String, Result<CarData, Error>)> {
    db.cars.keys().map(|c| (c.clone(), car(db, c))).collect()
}

/// The catalog line of car `id` built from its data (`serial`: the disc it was found on, for the region).
pub fn car_line(id: &str, c: &CarData, serial: &str) -> CarLine {
    CarLine {
        id: id.to_string(),
        description: c.description.clone(),
        power_w: c.spec.engine.rated.power_w,
        torque_nm: c.spec.engine.rated.torque_nm,
        mass_kg: c.spec.body.mass_kg,
        length_m: c.spec.body.length_m,
        displacement_cc: c.spec.engine.rated.displacement_cc,
        layout: c.spec.drivetrain.layout,
        source: SourceFacts {
            edition_of: id.split_once('~').map(|(a, _)| a.to_string()),
            region: Region::of_serial(serial),
        },
    }
}
