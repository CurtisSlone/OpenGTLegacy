//! What the entry rules ask of a car and its parts do not change: its year, its maker and the maker's country, its
//! kind, whether it is open, its length, whether it has a supercharger, and its figures as bought. The catalog's value
//! where the car's record has one; else the game's own derived ones: the kind and the year of the figures file
//! (`data/mixed-cars.tsv`), the country and the open cars of the themes file (`data/car-themes.tsv`). What none of them
//! says is None, and an event that asks for it refuses the car.

use ovol::models::records::car::{Car, CarKind};

use crate::mixed::data::Line;

/// The facts of a car as it comes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub year: Option<i64>,
    /// ISO 3166, two capital letters.
    pub country: Option<String>,
    pub kind: Option<CarKind>,
    pub open: Option<bool>,
    pub length_mm: Option<i64>,
    /// By the car's name: no title's record says it.
    pub supercharger: bool,
    /// The maker's id.
    pub maker: Option<String>,
    /// The maker's figures for the car as bought: power in whole hp, peak torque in whole N.m, displacement in
    /// cm^3, and its weight in kg.
    pub power_hp: Option<i64>,
    pub torque_nm: Option<i64>,
    pub displacement_cc: Option<i64>,
    pub weight_kg: Option<i64>,
}

impl Known {
    /// Of record `car`, its line of the figures file and its tags (none: the car is in no tags file).
    pub fn of(car: &Car, line: Option<&Line>, tags: &[String]) -> Known {
        let (d, b, rated) = (&car.description, &car.spec.body, &car.spec.engine.rated);
        let name = catalog::courses::display_name(&d.names).unwrap_or_default().to_lowercase();
        let country = tags.iter().find_map(|t| t.strip_prefix("country="));
        // (GT2 gives a length only by the model's box)
        let length = b.length_m.or(b.box_m.map(|x| x[0])).filter(|m| *m > 0.5);
        Known {
            year: d.year.or(line.and_then(|l| l.year)).map(i64::from),
            country: country.map(str::to_uppercase),
            kind: d.kind.or(line.and_then(|l| l.kind)),
            open: (!tags.is_empty()).then(|| tags.iter().any(|t| t == "open")),
            length_mm: length.map(|m| (m * 1000.0).round() as i64),
            supercharger: ["kompressor", "supercharge", "super charge"].iter().any(|w| name.contains(w)),
            maker: d.maker.clone(),
            power_hp: rated.power_w.filter(|w| *w > 0.0).map(engine_core::units::whole_hp),
            torque_nm: rated.torque_nm.filter(|t| *t > 0.0).map(|t| t.round() as i64),
            displacement_cc: rated.displacement_cc.filter(|cc| *cc > 0.0).map(|cc| cc.round() as i64),
            weight_kg: b.mass_kg.filter(|m| *m > 0.0).map(|m| m.round() as i64),
        }
    }
}

/// The kind as the entry rules name it.
pub fn kind_word(k: CarKind) -> &'static str {
    match k {
        CarKind::Road => "road",
        CarKind::Race => "race",
        CarKind::Rally => "rally",
    }
}
