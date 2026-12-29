//! The vehicle system: a car record's spec through its decorators ([`spec`]: `RecordSpec` -> `Filled` ->
//! `Tuned`), and the GT2 presenter that turns it into one car's own GT2 rows and model box for GT2's classic
//! physics. GT2's tables are never appended to; nothing is read but the records.

pub mod base;
pub mod body;
pub mod fields;
pub mod fit;
pub mod fitted;
pub mod gt1;
pub mod gt2;
pub mod gt3;
pub mod gt4;
pub mod rows;
pub mod seat;
pub mod spec;
pub mod writes;

use ovol::io::Ovol;
use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::gt2_classic::CarModelBox;
use ovol::models::records::tuning::PartOption;

pub use base::Gt2Base;
pub use rows::{CarRowSet, PartRows, RaceStart};
pub use spec::{Filled, RecordSpec, SpecLayer, Tuned, VehicleSpec};

/// The stand-in hull fitted to an imported car's body.
pub const HULL: &str = "hnann";

/// A car presented to GT2's physics.
#[derive(Clone, Debug)]
pub struct Presented {
    /// The filled, tuned spec the rows were made from (the stock car's values; `tuned` also lists the fitted
    /// options' operations, which act on the rows: [`fitted`]).
    pub spec: VehicleSpec,
    /// The car's own GT2 rows: its stock set-up, then the fitted options' operations.
    pub rows: CarRowSet,
    /// The fitted hull's model box.
    pub model: CarModelBox,
    /// The axles the model box was fitted to: GT2's wheel centers at rest (the car draw seats the body on them,
    /// [`seat`]).
    pub axles: [fit::AxleFit; 2],
    /// The car's GT2 code (`zz01n` road, `zz01r` race).
    pub car_code: u32,
    /// The GT2 car that filled what the record lacks (`uv12n`).
    pub donor: String,
    /// What the presenter borrowed, mapped or could not carry.
    pub notes: Vec<String>,
}

/// The part kinds' order the stock options are applied in (GT2's set-up slot order).
pub const KIND_ORDER: &[&str] = &[
    "brake",
    "brake_controller",
    "steer",
    "chassis",
    "engine",
    "drivetrain",
    "gear",
    "suspension",
    "lsd",
    "tires_front",
    "tires_rear",
    "lightweight",
    "racing_modify",
    "port_polish",
    "engine_balance",
    "displacement",
    "computer",
    "na_tune",
    "turbo_kit",
    "flywheel",
    "clutch",
    "propeller_shaft",
    "muffler",
    "intercooler",
    "asc",
    "tcs",
    "wheel",
];

/// Presents imported cars to GT2 (reads GT2's car rows once, and each chosen donor's car record).
pub struct Presenter<'a> {
    pub base: std::sync::Arc<Gt2Base>,
    /// GT2's volume, for the donors' car records.
    gt2: &'a Ovol,
}

impl<'a> Presenter<'a> {
    /// From GT2's installed volume (the car rows and model boxes; the donor's car record when presenting).
    pub fn new(gt2: &'a Ovol) -> Result<Presenter<'a>, String> {
        Ok(Presenter::on(std::sync::Arc::new(Gt2Base::read(gt2)?), gt2))
    }

    /// On GT2's data read before (a caller that presents many cars reads it once).
    pub fn on(base: std::sync::Arc<Gt2Base>, gt2: &'a Ovol) -> Presenter<'a> {
        Presenter { base, gt2 }
    }

    /// The spec through its decorators, with `donor`'s GT2 spec filling what the record lacks.
    pub fn vehicle_spec(&self, car: &Car, donor: &str) -> Result<(VehicleSpec, Vec<String>), String> {
        let from = self
            .base
            .donor_record(Some(self.gt2), donor)
            .map(|d| d.spec)
            .ok_or_else(|| format!("{donor}: no GT2 car record"))?;
        let mut skipped = Vec::new();
        let fitted = car
            .tuning
            .as_ref()
            .map(|t| spec::stock_options(t, KIND_ORDER, &mut skipped))
            .unwrap_or_default();
        let v = Tuned {
            inner: Filled {
                inner: RecordSpec { car },
                from,
                donor: format!("gt2-{donor}"),
            },
            fitted,
        }
        .vehicle_spec()?;
        Ok((v, skipped))
    }

    /// One car record presented stock: its spec, own rows and model box.
    pub fn present(&self, car: &Car) -> Result<Presented, String> {
        self.present_fitted(car, &[])
    }

    /// One car record presented with part options fitted (the career's parts: options of the car's own
    /// `tuning.parts`, [`fitted::options_of`]). The stock car is presented as [`Presenter::present`] does, then
    /// the options' operations change its rows in [`fitted`]'s fixed order; the model box is fitted after, so the
    /// body sits at the ride height the rows drive. With no option the result is [`Presenter::present`]'s, byte
    /// for byte.
    pub fn present_fitted(&self, car: &Car, options: &[PartOption]) -> Result<Presented, String> {
        let mut notes = Vec::new();
        let title = car.id.split('-').next().unwrap_or("");
        // a blank GT3 or GT4 record (a car file with no rows of its own and no linked car: no mass, no spec) is not
        // presented: the donor would stand in whole (GT1 refuses these on its own values, `gt1::rows`)
        if matches!(title, "gt3" | "gt4") && car.spec.body.mass_kg.is_none() {
            return Err(format!(
                "{}: a blank record (no spec of its own: the title gives this car file no rows and no linked car)",
                car.id
            ));
        }
        let donor = match title {
            "gt4" => gt4::donor(&self.base, car, &mut notes),
            "gt3" => gt3::donor(&self.base, car, &mut notes),
            "gt1" => gt1::donor(&self.base, car, &mut notes),
            _ => return Err(format!("{}: no GT2 presenter for this title", car.id)),
        };
        let (mut v, skipped) = self.vehicle_spec(car, &donor)?;
        if title == "gt3" {
            gt3::drawn(car, &mut v, &mut notes);
        }
        notes.extend(skipped.into_iter().map(|s| format!("tuning: {s}")));
        notes.extend(v.filled.iter().map(|p| format!("filled {p}")));
        let race = v.kind == CarKind::Race;
        let own = if race { "zz01r" } else { "zz01n" };
        let code = base::car_code(own).ok_or("own code")?;
        let rows = match title {
            "gt4" => gt4::rows(&self.base, car, &v, &donor, code, &mut notes)?,
            "gt3" => gt3::rows(&self.base, car, &v, &donor, code, &mut notes)?,
            "gt1" => gt1::rows(&self.base, car, &v, &donor, code, &mut notes)?,
            _ => unreachable!(),
        };
        let mut rows = rows;
        if !options.is_empty() {
            let done = fitted::apply(&mut rows, options).map_err(|e| format!("{}: fitted: {e}", car.id))?;
            v.tuned.extend(done.tuned);
            notes.extend(done.notes.into_iter().map(|n| format!("fitted: {n}")));
        }
        let (model, axles) = self.model(car, &v, &rows, code)?;
        Ok(Presented {
            spec: v,
            rows,
            model,
            axles,
            car_code: code,
            donor,
            notes,
        })
    }

    /// The hull fitted to the car's body box and axles, and the axles.
    fn model(
        &self,
        car: &Car,
        v: &VehicleSpec,
        rows: &CarRowSet,
        code: u32,
    ) -> Result<(CarModelBox, [fit::AxleFit; 2]), String> {
        let s = &v.spec;
        let (lo, hi) = body::body_box(car)?;
        let radius = |k: usize| -> Result<f64, String> {
            let t = &s.tires[k].size;
            Ok(gt2::need(t.rim_m, "tires.size.rim_m")? / 2.0
                + gt2::need(t.width_m, "tires.size.width_m")? * gt2::need(t.aspect, "tires.size.aspect")?)
        };
        let axles = fit::axles(
            gt2::need(s.body.wheelbase_m, "body.wheelbase_m")?,
            [
                gt2::need(s.body.track_m[0], "body.track_m.0")?,
                gt2::need(s.body.track_m[1], "body.track_m.1")?,
            ],
            [radius(0)?, radius(1)?],
            // the ride heights GT2's physics drives: the rows' (whole millimeters, at most 255: a GT4 truck's 0.40 m
            // rides at 0.255 m), so the drawn body sits on the wheel centers physics puts the wheels at
            {
                gt2::need(s.body.ride_height_m[0], "body.ride_height_m.0")?;
                gt2::need(s.body.ride_height_m[1], "body.ride_height_m.1")?;
                [
                    f64::from(rows.parts.suspension.ride_f) * gt2::MM,
                    f64::from(rows.parts.suspension.ride_r) * gt2::MM,
                ]
            },
            [rows.parts.tire_size[0].width, rows.parts.tire_size[1].width],
        );
        Ok((fit::model_box(code, self.base.model(HULL)?, lo, hi, &axles), axles))
    }
}
