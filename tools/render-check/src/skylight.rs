//! The sky light census: every installed course's sky light as the game derives it at load, one TSV row a
//! course, and a summary of where each course's sun comes from.
//!
//! ```text
//! render-check skylight <ovol root>.. > census.tsv     (summary on standard error)
//! ```
//!
//! Per course: title, id, time, the sun's source and direction (azimuth from +x toward +z, elevation, degrees), the
//! painted sky's brightest spot and its angle to the stored sun (GT3 / GT4), the sun's diffuse and specular, the
//! sky's ambient, the extra lights as sun shares, the open level and floor, the light the cars take (its open level
//! at the reference normal, sun and ambient), the shade levels, the env source, lamps; the sky probe: the dome's
//! read time and coverage, the probe's build time, the mean sky luma (none: `-`). Reads only. The summary adds the
//! probes' build times per title.

use std::path::Path;

use ovol::models::container::kind::Kind;
use ovol::models::records::course::Course;
use ovol::models::records::texture::TexSet;
use crate::common::{Res, catalogs, open_root, read};
use draw::{CourseLook, RaceCarLight, Report, SunSource, Title, azimuth_elevation, open_level};

fn title_of(id: &str) -> Option<Title> {
    match id.get(..3) {
        Some("gt1") => Some(Title::Gt1),
        Some("gt2") => Some(Title::Gt2),
        Some("gt3") => Some(Title::Gt3),
        Some("gt4") => Some(Title::Gt4),
        _ => None,
    }
}

fn angle(a: [f32; 3], b: [f32; 3]) -> f32 {
    let n = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    let d = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (n(a) * n(b));
    d.clamp(-1.0, 1.0).acos().to_degrees()
}

fn mean(c: [f32; 3]) -> f32 {
    (c[0] + c[1] + c[2]) / 3.0
}

#[derive(Default)]
struct Tally {
    n: usize,
    near_az: usize,
    near_3d: usize,
    sources: std::collections::BTreeMap<String, usize>,
}

/// Runs the census over the roots `roots`.
pub fn run(roots: &[String]) -> Res<()> {
    if roots.is_empty() {
        return Err("usage: render-check skylight <ovol root>..".into());
    }
    println!(
        "title\tid\ttime\tsun_source\tsun_az\tsun_el\tpainted_az\tpainted_el\tpainted_vs_stored_deg\
         \tpainted_vs_stored_az\tsun_diffuse\tsun_specular\tsky_ambient\textra_shares\texposure\topen\tfloor\
         \tcar_open_level\tcar_sun\tcar_ambient\tcar_floor\tshade\tenv\tlamps\tprobe_dome_ms\tprobe_ms\
         \tprobe_covered\tprobe_sky_luma"
    );
    let mut probe_ms: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
    let mut tally: std::collections::BTreeMap<String, Tally> = Default::default();
    for r in roots {
        let o = open_root(Path::new(r))?;
        let mut ids = Vec::new();
        match catalogs(&o) {
            Ok(all) => ids.extend(all.into_iter().flat_map(|(_, c)| c.courses).map(|c| c.id)),
            Err(e) => eprintln!("{r}: {e}"),
        }
        for id in ids {
            let course: Course = match read(&o, &id, Kind::Course, 0) {
                Ok(Some(c)) => c,
                Ok(None) => {
                    eprintln!("{id}: no course record");
                    continue;
                }
                Err(e) => {
                    eprintln!("{e}");
                    continue;
                }
            };
            let ts: Option<TexSet> = read(&o, &id, Kind::TexSet, 0).ok().flatten();
            let title = title_of(&id);
            let look = CourseLook::of(&course, ts.as_ref(), &mut Report::default());
            let l = RaceCarLight::of_course(&course, title, look.sun);
            let s = &l.sky;
            let (az, el) = azimuth_elevation(s.sun.toward);
            let (paz, pel) = s.painted.map_or((f32::NAN, f32::NAN), azimuth_elevation);
            let (d3, daz) = match (s.sun.source, s.painted) {
                (SunSource::Course, Some(p)) => {
                    let daz = ((az - paz + 180.0).rem_euclid(360.0) - 180.0).abs();
                    (angle(s.sun.toward, p), daz)
                }
                _ => (f32::NAN, f32::NAN),
            };
            let shares: Vec<String> = s.extra.iter().flatten().map(|x| format!("{:.2}", x.share)).collect();
            let e = l.exposure.filter(|e| e.is_finite() && *e > 0.0).unwrap_or(1.0);
            let shown = l.drawn().scaled(e);
            let probe = look
                .dome
                .as_ref()
                .map(|d| (d, draw::SkyProbe::build(d, s.shining())));
            if let Some((d, p)) = &probe {
                probe_ms
                    .entry(id.get(..3).unwrap_or("own").to_string())
                    .or_default()
                    .push(d.ms + p.ms);
            }
            let probe_cols = probe.map_or("-\t-\t-\t-".to_string(), |(d, p)| {
                format!(
                    "{:.1}\t{:.1}\t{:.2}\t{:.3}",
                    d.ms,
                    p.ms,
                    d.covered,
                    d.mean_luma() * d.exposure
                )
            });
            println!(
                "{}\t{id}\t{:?}\t{:?}\t{az:.0}\t{el:.0}\t{paz:.0}\t{pel:.0}\t{d3:.0}\t{daz:.0}\t{:.3}\t{:.3}\t{:.3}\
                 \t{}\t{e:.2}\t{}\t{:.2}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:?}\t{:?}\t{}\t{probe_cols}",
                title.map_or("own", |t| match t {
                    Title::Gt1 => "gt1",
                    Title::Gt2 => "gt2",
                    Title::Gt3 => "gt3",
                    Title::Gt4 => "gt4",
                }),
                s.time,
                s.sun.source,
                mean(s.sun.color),
                mean(s.sun.specular),
                mean(s.sky_up),
                if shares.is_empty() {
                    "-".into()
                } else {
                    shares.join(",")
                },
                s.open.map_or("-".into(), |v| format!("{v:.3}")),
                s.floor,
                open_level(&shown),
                mean(shown.color),
                mean(shown.ambient),
                shown.floor,
                s.shade.map(|x| (x * 100.0).round() / 100.0),
                s.env,
                s.lamps,
            );
            let t = tally
                .entry(format!(
                    "{} {:?}",
                    title.map_or("own".into(), |t| format!("{t:?}")),
                    s.time
                ))
                .or_default();
            *t.sources.entry(format!("{:?}", s.sun.source)).or_default() += 1;
            if d3.is_finite() {
                t.n += 1;
                t.near_az += usize::from(daz <= 30.0);
                t.near_3d += usize::from(d3 <= 30.0);
            }
        }
    }
    eprintln!("title time: sun sources | GS painted spot within 30 deg of the stored sun (azimuth / 3D)");
    for (k, t) in &tally {
        let src: Vec<String> = t.sources.iter().map(|(s, n)| format!("{s} {n}")).collect();
        let near = if t.n > 0 {
            format!(
                "{}/{} ({:.0}%) / {}/{} ({:.0}%)",
                t.near_az,
                t.n,
                100.0 * t.near_az as f32 / t.n as f32,
                t.near_3d,
                t.n,
                100.0 * t.near_3d as f32 / t.n as f32
            )
        } else {
            "-".into()
        };
        eprintln!("{k}: {} | {near}", src.join(", "));
    }
    for (t, v) in &probe_ms {
        let mut v = v.clone();
        v.sort_by(f32::total_cmp);
        eprintln!(
            "{t}: sky probes {}: build (dome + probe) median {:.1} ms, max {:.1} ms",
            v.len(),
            v[v.len() / 2],
            v[v.len() - 1]
        );
    }
    Ok(())
}
