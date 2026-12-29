//! `part-effects <GT2 OVol> <out folder> [<OVol root of another title> ...]`: measures what GT2's part rows
//! change on GT2's cars (the library's notes say how) and writes into the out folder:
//!
//! * `part-effects.json`: the data file (per shop item: offers, prices, every changed value's median and spread,
//!   the generated operations); what an install can read later;
//! * `part-effects.md`: the tables;
//! * `proposals.md`: the generated options for a few cars of each other OVol root given (three per title: the
//!   lowest, middle and highest power of its cars with a mass and an engine curve). A proposal only: nothing is
//!   written into any install.
//!
//! Deterministic: the same install gives the same files.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::tuning::{How, Offered};
use ovol::models::records::value::Value;
use part_rules::measure::{Change, Effects, GROUPS};
use part_rules::metrics::METRICS;
use part_rules::rule::{Operand, Rule, from_install, generate, peak, r4};
use serde_json::{Value as J, json};

fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

fn tri(x: Option<[f64; 3]>) -> J {
    x.map_or(J::Null, |v| json!([r4(v[0]), r4(v[1]), r4(v[2])]))
}

fn how(h: How) -> &'static str {
    match h {
        How::Set => "set",
        How::Scale => "scale",
        How::Add => "add",
    }
}

fn data_file(e: &Effects, rs: &[Rule]) -> J {
    let items: Vec<J> = e
        .items
        .iter()
        .zip(rs)
        .map(|(it, r)| {
            let ch = |c: &Change| {
                json!({"name": c.name, "unit": c.unit, "cars": c.cars, "changed": c.changed,
                       "ratio": tri(c.ratio), "delta": tri(c.delta)})
            };
            let ops: Vec<J> = r
                .ops
                .iter()
                .map(|o| match o.operand {
                    Operand::Fixed(v) => json!({"path": o.path, "how": how(o.how), "value": r4(v)}),
                    Operand::Spread(k) => json!({"path": o.path, "how": how(o.how), "spread_exponent": r4(k)}),
                })
                .collect();
            json!({
                "item": it.item, "kind": it.kind, "stage": it.stage,
                "offered": it.offered, "own_row": it.own, "same_as_stock": it.same_as_stock,
                "offer_rate": it.offer_rate.iter().map(|x| x.map_or(J::Null, |v| json!(r4(v)))).collect::<Vec<_>>(),
                "price": tri(it.price), "price_share": tri(it.price_share),
                "price_by_car_price": it.price_by_car_price.iter().map(|x| x.map_or(J::Null, |v| json!(v))).collect::<Vec<_>>(),
                "price_by_power": it.price_by_power.iter().map(|x| x.map_or(J::Null, |v| json!(v))).collect::<Vec<_>>(),
                "spread_exponent": tri(it.spread_exponent),
                "spec": it.spec.iter().map(ch).collect::<Vec<_>>(),
                "row": it.row.iter().map(ch).collect::<Vec<_>>(),
                "ops": ops,
                "not_generated": r.not_generated,
            })
        })
        .collect();
    json!({
        "format": "gt-legacy part-effects 1",
        "cars": e.cars,
        "left_out": e.left_out,
        "groups": GROUPS,
        "group_cars": e.group_cars,
        "price_edges": e.price_edges,
        "power_edges_kw": e.power_edges.map(r4),
        "items": items,
    })
}

fn pct(r: f64) -> String {
    let p = (r - 1.0) * 100.0;
    if p.abs() < 0.05 {
        "0".into()
    } else {
        format!("{p:+.1}%")
    }
}

fn num(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{x:.0}")
    } else {
        format!("{x:.3}")
    }
}

fn change_cell(c: &Change, scale: bool) -> String {
    if scale {
        c.ratio.map_or("-".into(), |r| {
            format!("{} ({} .. {})", pct(r[1]), pct(r[0]), pct(r[2]))
        })
    } else {
        c.delta.map_or("-".into(), |d| {
            format!("{} ({} .. {})", num(d[1]), num(d[0]), num(d[2]))
        })
    }
}

/// Values shown as a difference rather than a ratio.
const AS_DELTA: &[&str] = &[
    "rev_limit_rpm",
    "redline_rpm",
    "power_rpm",
    "gear_count",
    "ratios_adjustable",
    "lsd_kind_f",
    "lsd_kind_r",
    "camber_f",
    "camber_r",
    "ride_f",
    "ride_r",
    "downforce_f",
    "downforce_r",
    "auto_level",
    "boost_gauge",
    "boost_1",
    "boost_2",
    "tcs_level",
    "asc_level",
];

fn tables(e: &Effects, rs: &[Rule]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "Cars measured: {} ({} left out). Groups: {}.\n",
        e.cars,
        e.left_out.len(),
        GROUPS
            .iter()
            .zip(e.group_cars)
            .map(|(g, n)| format!("{g} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        s,
        "Car price quarters (credits): up to {}, {}, {}, above. Stock shown power quarters (kW): up to {:.1}, {:.1}, {:.1}, above.\n",
        e.price_edges[0], e.price_edges[1], e.price_edges[2], e.power_edges[0], e.power_edges[1], e.power_edges[2]
    );
    let _ = writeln!(s, "### Offers and prices\n");
    let _ = writeln!(
        s,
        "| Item | Kind | Stage | Offered | Own row | Offer rate ({}) | Price median (p10 .. p90) | Price / car price | By car price quarter | By power quarter |",
        GROUPS.join(" / ")
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|---|---|");
    let opt = |x: Option<f64>| x.map_or("-".to_string(), |v| format!("{v:.0}"));
    for it in &e.items {
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            it.item,
            it.kind,
            it.stage,
            it.offered,
            it.own,
            it.offer_rate
                .iter()
                .map(|x| x.map_or("-".into(), |v| format!("{:.0}%", v * 100.0)))
                .collect::<Vec<_>>()
                .join(" / "),
            it.price
                .map_or("-".into(), |p| format!("{:.0} ({:.0} .. {:.0})", p[1], p[0], p[2])),
            it.price_share.map_or("-".into(), |p| format!(
                "{:.2}% ({:.2}% .. {:.2}%)",
                p[1] * 100.0,
                p[0] * 100.0,
                p[2] * 100.0
            )),
            it.price_by_car_price
                .iter()
                .map(|x| opt(*x))
                .collect::<Vec<_>>()
                .join(" / "),
            it.price_by_power
                .iter()
                .map(|x| opt(*x))
                .collect::<Vec<_>>()
                .join(" / "),
        );
    }
    let _ = writeln!(
        s,
        "\n### What each item changes (race spec, cars where the row differs from stock)\n"
    );
    let _ = writeln!(
        s,
        "Ratios as a percent change, differences in the value's unit; median (10th .. 90th percentile). Only values the item changes on at least 10% of the measured cars.\n"
    );
    let _ = writeln!(s, "| Item | Kind | Stage | Measured | Changes |");
    let _ = writeln!(s, "|---|---|---|---|---|");
    for it in &e.items {
        let n = it.offered - it.same_as_stock;
        let cells: Vec<String> = it
            .spec
            .iter()
            .filter(|c| c.changed * 10 >= c.cars.max(1))
            .map(|c| {
                let unit = METRICS.iter().find(|m| m.name == c.name).map_or("", |m| m.unit);
                let d = AS_DELTA.contains(&c.name.as_str());
                format!(
                    "{} {}{}",
                    c.name,
                    change_cell(c, !d),
                    if d { format!(" {unit}") } else { String::new() }
                )
            })
            .collect();
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} |",
            it.item,
            it.kind,
            it.stage,
            n,
            if cells.is_empty() {
                "nothing".into()
            } else {
                cells.join("; ")
            }
        );
    }
    let _ = writeln!(s, "\n### Row fields against the car's stock row (same table)\n");
    let _ = writeln!(s, "| Item | Kind | Stage | Fields changed (median ratio, p10 .. p90) |");
    let _ = writeln!(s, "|---|---|---|---|");
    for it in &e.items {
        let cells: Vec<String> = it
            .row
            .iter()
            .filter(|c| c.changed * 10 >= c.cars.max(1))
            .map(|c| format!("{} {}", c.name, change_cell(c, c.ratio.is_some())))
            .collect();
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} |",
            it.item,
            it.kind,
            it.stage,
            if cells.is_empty() {
                "nothing".into()
            } else {
                cells.join("; ")
            }
        );
    }
    let _ = writeln!(s, "\n### The generated operations\n");
    let _ = writeln!(s, "| Item | Kind | Stage | Operations | GT2 changes not generated |");
    let _ = writeln!(s, "|---|---|---|---|---|");
    for r in rs {
        let ops: Vec<String> = r
            .ops
            .iter()
            .map(|o| match o.operand {
                Operand::Fixed(v) => format!("`{}` {} {}", o.path, how(o.how), r4(v)),
                Operand::Spread(k) => format!("`{}` set (spread exponent {})", o.path, r4(k)),
            })
            .collect();
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} |",
            r.item,
            r.kind,
            r.stage,
            if ops.is_empty() { "none".into() } else { ops.join("; ") },
            if r.not_generated.is_empty() {
                "-".into()
            } else {
                r.not_generated.join(", ")
            }
        );
    }
    s
}

/// Three cars of a root: the lowest, middle and highest power among those with a mass and an engine curve.
fn picks(o: &Ovol) -> Vec<Car> {
    let Some(Ok(cat)) = o
        .read_each::<Catalog>(&key(CATALOG_ID, Kind::Catalog))
        .into_iter()
        .map(|x| x.1)
        .find(|x| x.as_ref().is_ok_and(|c| !c.cars.is_empty()))
    else {
        return Vec::new();
    };
    let mut cars: Vec<(f64, Car)> = cat
        .cars
        .iter()
        .filter_map(|l| o.read_record::<Car>(&key(&l.id, Kind::Car))?.ok())
        .filter(|c| c.spec.body.mass_kg.is_some())
        .filter_map(|c| peak(&c.spec).map(|p| (p.0, c)))
        .collect();
    cars.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    if cars.is_empty() {
        return Vec::new();
    }
    let n = cars.len();
    let mut idx = vec![0, n / 2, n - 1];
    idx.dedup();
    idx.into_iter().map(|i| cars[i].1.clone()).collect()
}

fn proposal(car: &Car, e: &Effects, rs: &[Rule]) -> String {
    let t = generate(car, e, rs);
    let mut s = String::new();
    let name = car
        .description
        .names
        .iter()
        .find(|n| n.0 == "en-US")
        .or(car.description.names.first())
        .map_or("", |n| n.1.as_str());
    let (kw, _) = peak(&car.spec).unwrap_or((0.0, 0.0));
    let grip = |a: usize| {
        car.spec.tires[a]
            .compound
            .as_ref()
            .and_then(|c| c.grip)
            .map_or("-".into(), |g| format!("{g:.3}"))
    };
    let sold = t.parts.iter().filter(|p| p.offered == Offered::Sold).count();
    let _ = writeln!(
        s,
        "#### `{}` {name}\n\nPrice {}, curve peak {kw:.1} kW, mass {} kg, grip {} / {}; {sold} of 50 items offered.\n",
        car.id,
        car.description.price.map_or("none".into(), |p| p.to_string()),
        car.spec.body.mass_kg.map_or("-".into(), |m| format!("{m:.0}")),
        grip(0),
        grip(1),
    );
    let _ = writeln!(
        s,
        "| Item | Price | Operations | Curve peak kW | Mass kg | Grip front |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|");
    for (i, p) in t.parts.iter().enumerate() {
        if p.offered != Offered::Sold {
            continue;
        }
        let mut spec = car.spec.clone();
        let mut err = None;
        let mut filled: Vec<String> = Vec::new();
        for op in &p.effect {
            match vehicle::spec::apply(&mut spec, op) {
                Ok(()) => {}
                // the record has no value there: at run time `Tuned` applies it on the filled spec
                Err(x) if x == "no value to change" => filled.push(op.path.clone()),
                Err(x) => err = Some(format!("{}: {x}", op.path)),
            }
        }
        let ops: Vec<String> = p
            .effect
            .iter()
            .map(|o| match &o.value {
                Value::Number(v) => format!("{} {} {}", o.path, how(o.how), r4(*v)),
                Value::List(l) => format!(
                    "{} set [{}]",
                    o.path,
                    l.iter()
                        .map(|x| match x {
                            Value::Number(v) => format!("{v:.3}"),
                            _ => "?".into(),
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                v => format!("{} {:?}", o.path, v),
            })
            .collect();
        let (kw1, _) = peak(&spec).unwrap_or((0.0, 0.0));
        let g1 = spec.tires[0]
            .compound
            .as_ref()
            .and_then(|c| c.grip)
            .map_or("-".into(), |g| format!("{g:.3}"));
        let _ = writeln!(
            s,
            "| {i} {} {} | {} | {} | {kw1:.1} | {} | {g1} |",
            p.kind,
            p.stage,
            p.price.map_or("-".into(), |x| x.to_string()),
            match err {
                Some(x) => format!("error: {x}"),
                None if ops.is_empty() => "none".into(),
                None if filled.is_empty() => ops.join("; "),
                None => format!(
                    "{} (on the filled value, the record has none: {})",
                    ops.join("; "),
                    filled.join(", ")
                ),
            },
            spec.body.mass_kg.map_or("-".into(), |m| format!("{m:.0}")),
        );
    }
    s.push('\n');
    s
}

fn run(args: &[String]) -> Result<(), String> {
    let [gt2, out, others @ ..] = args else {
        return Err("usage: part-effects <GT2 OVol> <out folder> [<OVol root of another title> ...]".into());
    };
    let o = Ovol::open(Path::new(gt2)).map_err(|e| format!("{gt2}: {e}"))?;
    let (e, rs) = from_install(&o).map_err(|e| format!("{gt2}: {e}"))?;
    let out = Path::new(out);
    std::fs::create_dir_all(out).map_err(|x| format!("{}: {x}", out.display()))?;
    let put = |name: &str, text: String| {
        let p = out.join(name);
        std::fs::write(&p, text).map_err(|x| format!("{}: {x}", p.display()))
    };
    let data = serde_json::to_string_pretty(&data_file(&e, &rs)).map_err(|x| x.to_string())?;
    put("part-effects.json", data + "\n")?;
    put("part-effects.md", tables(&e, &rs))?;
    let mut prop = String::new();
    for root in others {
        let other = Ovol::open(Path::new(root)).map_err(|x| format!("{root}: {x}"))?;
        let cars = picks(&other);
        let _ = writeln!(prop, "### {root}: {} cars\n", cars.len());
        for c in &cars {
            prop.push_str(&proposal(c, &e, &rs));
        }
    }
    put("proposals.md", prop)?;
    println!(
        "part-effects: {} cars measured, {} left out, {} items, {} with generated operations; {}",
        e.cars,
        e.left_out.len(),
        e.items.len(),
        rs.iter().filter(|r| !r.ops.is_empty()).count(),
        out.display()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
