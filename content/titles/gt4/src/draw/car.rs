//! A GT4 car's drawing records from its disc files:
//! the CAR4 body (`GT4.VOL/car/lod/<code>`, models 0 and 1 per LOD, the shadow model), every `Pat0` paint
//! (`<code>.pat`), the wheels (CAR4's rim and tire models) placed on the SpecDB's axles, the lamps of the car's info
//! block, and how the model sits on its wheels.
//!
//! * the **day** view (switch variable 7 case 0) is the body set; the **lamps-lit** case (variable 7 = 1: what GT4
//!   draws at dusk and night) is the night set, when the body has that switch; the brake lamps (variable 0) are
//!   the materials' alt texture in both;
//! * the frame: meters, +y up, -z front, the ground at y = 0: the tires touch it and the body is lifted by the stock
//!   ride height, the wheel centers at `R - q` over the body's origin and the tires' middles on the hubs
//!   ([`super::wheels`]; 0.185 m for a car with no SpecDB row);
//! * paints' names from the car's VARIATION rows (by color order, the paint index + 1).

use ovol::format::Error;
use ovol::models::records::car::{CarLight, PaintLighting, Placement, Visual, VmBlocks};
use ovol::models::records::draw::{DrawFacts, DrawTitle, LodLaw, LodOp, SwitchCase, WheelInputs, WheelOrigin};
use ovol::models::records::texture::TexSet;

use super::mdls::{f32at, u32at};
use super::scene;
use super::view::{self, Axle, CarIn, VAR_LAMPS};
use super::walk::Picks;

pub use super::wheels::{DEFAULT_LIFT, Rule as WheelRule};

/// A car's drawing records: its visual, its drawing facts and its textures (the shared ones, then the left-out
/// passes' ones).
#[derive(Clone, Debug, PartialEq)]
pub struct CarDrawing {
    pub visual: Visual,
    /// The lighting materials (CAR4 slots 2, 4, 7 and 8, the body's, the rims' and the tires' `MDLS` tables one after
    /// the other, CARLIGHT2): one table for every paint, the
    /// night set's the same table (its materials name their own entries).
    pub paint_lighting: Option<PaintLighting>,
    pub draw: DrawFacts,
    pub textures: TexSet,
}

/// What a car's drawing reads from SpecDB: its axles, its stock ride heights and its paints' names by color order;
/// and the wheel placement rule.
#[derive(Clone, Debug, Default)]
pub struct CarRows {
    pub axles: Option<(Axle, Axle)>,
    /// The stock ride heights, front and rear (meters; SUSPENSION +4, +10).
    pub ride: Option<[f32; 2]>,
    pub rule: WheelRule,
    /// (color order, name).
    pub colors: Vec<(u32, String)>,
}

/// The lamp records of the car info block (CAR4 slot 0): +0x18 five (count, offset) pairs; the first three are lamp
/// groups of 0x70-byte records (a 4x4 matrix, then the glow's point at +8). Kinds 0 head, 1 tail, 2 brake; positions
/// lifted `lift` as the body is; at most 16 a group, each coordinate finite and within 10 m.
pub fn lamps(car4: &[u8], lift: f32) -> Vec<CarLight> {
    let mut out = Vec::new();
    let Ok(secs) = view::car4(car4) else { return out };
    let Some(info) = secs.iter().find(|s| s.0 == 0).and_then(|s| car4.get(s.1..s.1 + s.2)) else {
        return out;
    };
    let u = |o: usize| u32at(info, o).ok();
    let f = |o: usize| f32at(info, o).ok();
    for kind in 0..3u8 {
        let k = usize::from(kind);
        let (Some(n), Some(off)) = (u(0x18 + 8 * k), u(0x1C + 8 * k)) else {
            continue;
        };
        for i in 0..n.min(16) as usize {
            let p = off as usize + i * 0x70;
            let (Some(x), Some(y), Some(z)) = (f(p + 8), f(p + 12), f(p + 16)) else {
                continue;
            };
            if [x, y, z].iter().all(|v| v.is_finite() && v.abs() < 10.0) {
                out.push(CarLight {
                    kind,
                    position: [x, y + lift, z],
                });
            }
        }
    }
    out
}

/// A placement value as the converted OVol holds it: legacy wrote the f32 widened to f64 as JSON text (shortest
/// form) and the v1 -> v2 conversion read it back with `serde_json`'s default float parsing, which is not always
/// correctly rounded (166 of the 807 cars have a value one f64 step off). The same text through the same parser
/// gives the same f64; the f32 widened when the text does not parse.
fn json_f64(x: f32) -> f64 {
    let w = f64::from(x);
    serde_json::to_string(&w)
        .ok()
        .and_then(|t| serde_json::from_str::<f64>(&t).ok())
        .unwrap_or(w)
}

/// Builds car `code`'s drawing records from the disc (`GT4.VOL/car/lod/<code>` and its `.pat` when there is one).
pub fn from_disc(gt4: &crate::vol::Gt4Disc, sdb: &crate::data::Specdb, code: &str) -> Result<CarDrawing, Error> {
    from_disc_with(gt4, code, &sdb.draw_rows(code))
}

/// [`from_disc`] with given SpecDB facts (a car file with no SpecDB row drawn on the axles of the linked car with its
/// body).
pub fn from_disc_with(gt4: &crate::vol::Gt4Disc, code: &str, rows: &CarRows) -> Result<CarDrawing, Error> {
    let path = format!("{}{code}", crate::data::CAR_LOD);
    let car4 = gt4.contents(&path)?;
    let pat_path = format!("{path}.pat");
    let pat = if gt4.members.contains_key(&pat_path) {
        Some(gt4.contents(&pat_path)?)
    } else {
        None
    };
    car(&car4, pat.as_deref(), rows).map_err(|e| Error(format!("{code}: {}", e.0)))
}

/// Builds a car's drawing records from its car file, its paint file and its SpecDB facts.
pub fn car(car4: &[u8], pat: Option<&[u8]>, rows: &CarRows) -> Result<CarDrawing, Error> {
    let lift = super::wheels::lift(rows.axles, rows.ride, rows.rule);
    let mut input = CarIn {
        car4,
        pat,
        picks: Picks::new(),
        axles: rows.axles,
        lift,
        rule: rows.rule,
    };
    let day = view::build(&input, "day")?;
    input.picks.insert(VAR_LAMPS, 1);
    let lit = view::build(&input, "night")?;
    let has_lamps = lit.switches.iter().any(|s| s.1 == VAR_LAMPS);
    let mut table = scene::StateTable::default();
    let mut a = scene::assemble(&day, has_lamps.then_some(&lit), &mut table);
    let extra = |v: &view::View| -> view::View { v.extra.as_deref().cloned().unwrap_or_default() };
    let (day_x, lit_x) = (extra(&day), extra(&lit));
    let mut night_facts = a.night_facts.take();
    if let Some(f) = night_facts.as_mut() {
        f.cases = vec![SwitchCase {
            var: VAR_LAMPS,
            case: 1,
        }];
    }
    let xtex = scene::assemble_extra(
        &day_x,
        has_lamps.then_some(&lit_x),
        a.textures.len(),
        &mut a.body_facts,
        night_facts.as_mut(),
        &mut table,
    );
    // the LOD law per level: GT4's program switches (op 0x07) met on the body's walks (models 0 and 1, the day and
    // the lamps-lit walk); the thresholds are not traced
    let lods = (0..a.lods.len())
        .map(|k| {
            let mut switches: Vec<LodOp> = Vec::new();
            for v in [&day, &lit] {
                for (model, o) in v.lod_ops.get(k).into_iter().flatten() {
                    let op = LodOp {
                        model: *model,
                        operands: o.operands,
                        levels: o.levels,
                    };
                    if !switches.contains(&op) {
                        switches.push(op);
                    }
                }
            }
            LodLaw::GsSphere {
                level: k as u8,
                switches,
                lod_dist: None,
            }
        })
        .collect();
    let wheels = rows.axles.map(|(f, r)| WheelInputs {
        axle_z_m: [f.z, r.z],
        tire_radius_m: [f.radius, r.radius],
        tire_width_m: [f.width, r.width],
        rim_radius_m: [f.rim_radius, r.rim_radius],
        half_tread_m: [f.x, r.x],
        hub_inset_m: [f.inset, r.inset],
        ride_height_m: rows.ride,
        camber_rad: None,
        origin: WheelOrigin::OuterFace,
        rule: match rows.rule {
            WheelRule::Game => "gt4-game".into(),
            WheelRule::Legacy13 => "gt4-legacy13".into(),
        },
    });
    let mut paints = a.paints;
    for p in &mut paints {
        if let Some((_, n)) = rows.colors.iter().find(|c| c.0 == p.variant) {
            p.name = n.clone();
        }
    }
    let visual = Visual {
        lods: a.lods,
        body: a.body,
        paints,
        wheels: a.wheels,
        lights: lamps(car4, lift),
        night: a.night,
        placement: Some(Placement {
            lift_m: Some(json_f64(lift)),
            wheel_center_y_m: Some(json_f64(super::wheels::centre_over_origin(rows.axles, lift, rows.rule))),
            lod0_lowest_y_m: Some(json_f64(day.lod0_box.0[1])),
            axles_from_rows: rows.axles.is_some(),
            vm_blocks: VmBlocks::AtWheels,
        }),
    };
    let draw = DrawFacts {
        title: DrawTitle::Gt4,
        states: table.states,
        body: a.body_facts,
        night: night_facts,
        lods,
        wheels,
        lamps: Vec::new(),
    };
    let mut textures = a.textures;
    textures.extend(xtex);
    let lit = view::lit_table(car4)?;
    let paint_lighting = (!lit.is_empty()).then_some(lit).map(|t| PaintLighting {
        body: vec![t.clone()],
        night: if visual.night.is_some() { vec![t] } else { Vec::new() },
    });
    Ok(CarDrawing {
        paint_lighting,
        visual,
        draw,
        textures: TexSet { textures },
    })
}
