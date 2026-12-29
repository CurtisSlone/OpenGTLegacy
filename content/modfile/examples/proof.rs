//! The proof over an install: every car exported and read back is no edit and gives its base records again, and
//! an edit of each kind comes back as exactly that edit. And the mod file: an untouched car gives none, an edited
//! one gives the folder's changes back and holds no run of the car's own data (`pack::found_of_base`). Reads only;
//! one car at a time; writes nothing.
//!
//! `proof <ovol root of one title> [more roots]` (a root holds the title's volume folders). A line a title, then
//! the failures by stage.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use modfile::Faults;
use modfile::edit::{CarBase, Edit, apply_car, diff_car, export_car};
use modfile::paints::PaintOp;
use modfile::texture::{self, Picture};
use ovol::format::codec::encode_blocks;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::gt2_classic::{CARS_ID, Gt2Classic};
use ovol::models::records::gt2_rows::CarRows;
use ovol::models::records::texture::TexSet;

type Files = BTreeMap<String, Vec<u8>>;

#[derive(Default)]
struct Tally {
    cars: usize,
    bytes: u64,
    files: usize,
    /// Stage to (passed, skipped as the car has no such thing).
    stages: BTreeMap<&'static str, (usize, usize)>,
    /// Stage to the failures: (car, why).
    failed: BTreeMap<&'static str, Vec<(String, String)>>,
    notes: BTreeMap<String, usize>,
    /// The bytes of the edited cars' mod file members, and of the largest.
    packed: (u64, u64),
    /// Palette entries the tinted pictures' mod files held.
    entries: usize,
}

impl Tally {
    fn pass(&mut self, stage: &'static str) {
        self.stages.entry(stage).or_default().0 += 1;
    }
    fn skip(&mut self, stage: &'static str) {
        self.stages.entry(stage).or_default().1 += 1;
    }
    fn fail(&mut self, stage: &'static str, car: &str, why: String) {
        self.stages.entry(stage).or_default();
        self.failed.entry(stage).or_default().push((car.to_string(), why));
    }
    fn note(&mut self, what: &str) {
        *self.notes.entry(what.to_string()).or_default() += 1;
    }
}

/// GT2's 5-character car code as its number (6 bits a character).
fn car_code(s: &str) -> Option<u32> {
    ovol::models::records::codes::pack_code(s)
}

fn read(base: &CarBase<'_>, files: &Files, skip: &BTreeSet<String>) -> (Edit, Faults) {
    let mut f = Faults::default();
    let e = diff_car(base, files, skip, "cars/x/", &texture::plain, &mut f);
    (e, f)
}

fn said(f: &Faults) -> String {
    f.0.iter().map(|x| format!("{}: {}", x.file, x.text)).collect::<Vec<_>>().join(" | ")
}

fn text(files: &Files, name: &str) -> String {
    files.get(name).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default()
}

/// Every file but `name`: the fast path for the files this edit did not touch.
fn others(files: &Files, name: &str) -> BTreeSet<String> {
    files.keys().filter(|k| k.as_str() != name).cloned().collect()
}

/// One changed line of a text file: the edit must be `want` ops, apply, and the new records must export the
/// player's text again.
fn line_edit(
    base: &CarBase<'_>,
    files: &Files,
    file: &str,
    from: &str,
    to: &str,
    count: impl Fn(&Edit) -> bool,
) -> Result<(), String> {
    let old = text(files, file);
    if !old.contains(from) {
        return Err(format!("no line '{from}'"));
    }
    let new = old.replacen(from, to, 1);
    let mut mine = files.clone();
    mine.insert(file.to_string(), new.clone().into_bytes());
    let (edit, faults) = read(base, &mine, &others(files, file));
    if !faults.0.is_empty() {
        return Err(format!("'{to}': {}", said(&faults)));
    }
    if !count(&edit) {
        return Err(format!("'{to}': not that one edit: {edit:?}").chars().take(400).collect());
    }
    let done = apply_car(base, &edit, &texture::plain).map_err(|e| format!("'{to}': apply: {e}"))?;
    let after = CarBase {
        car: &done.car,
        textures: &done.textures,
        rows: done.rows.as_ref().zip(base.rows.map(|r| r.1)),
    };
    let again: Files = export_car(&after)?.into_iter().collect();
    // The same lines with the same values (the comment column moves with a value's length).
    let (a, b) = (value_lines(&text(&again, file)), value_lines(&new));
    if a != b {
        let diff = a.iter().zip(&b).find(|(x, y)| x != y);
        return Err(format!("'{to}': the new records export other text: {diff:?}").chars().take(400).collect());
    }
    Ok(())
}

fn bump(value: &str) -> Option<String> {
    if let Ok(n) = value.parse::<i64>() {
        return Some(if n > 0 { n - 1 } else { n + 1 }.to_string());
    }
    let x = value.parse::<f64>().ok()?;
    // Half the value: exact in the stored type and inside any limit that holds the value and zero's side.
    Some(format!("{}", x * 0.5)).filter(|s| s != value)
}

/// The value lines of a text file: (the whole line's start `name = value`, name, value).
fn value_lines(t: &str) -> Vec<(String, String, String)> {
    t.lines()
        .skip(1)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let (name, rest) = l.split_once(" = ")?;
            let value = rest.split("  #").next()?.trim_end();
            Some((format!("{name} = {value}"), name.to_string(), value.to_string()))
        })
        .collect()
}

fn first_shown(p: &Picture) -> Option<usize> {
    p.rgba.chunks_exact(4).position(|c| c[3] != 0)
}

/// A color no texel of the picture has.
fn unused(p: &Picture) -> [u8; 4] {
    let have: BTreeSet<[u8; 4]> = p.rgba.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    (0..=255u8)
        .map(|k| [k, 255 - k, 77, 255])
        .find(|c| !have.contains(c))
        .unwrap_or([1, 2, 3, 255])
}

/// The picture with a tint over all of it: every shown texel another color, the same color always the same.
fn tinted(p: &Picture) -> Picture {
    let mut out = p.clone();
    for c in out.rgba.chunks_exact_mut(4).filter(|c| c[3] != 0) {
        (c[0], c[2]) = (c[0] / 2 + 100, c[2] / 2);
    }
    out
}

/// What the mod file of a tinted palette picture must be: no picture at all, and one line that names each changed
/// palette entry once. The pattern stays in the game, so the game's picture cannot be got back from the file.
fn colors_only(members: &[(String, Vec<u8>)], name: &str) -> Result<usize, String> {
    if let Some((file, _)) = members.iter().find(|m| m.0.ends_with(".png")) {
        return Err(format!("the mod file holds the picture {file}"));
    }
    let lines = members.iter().find(|m| m.0 == "pictures.txt").map(|m| String::from_utf8_lossy(&m.1).into_owned()).ok_or("no pictures.txt")?;
    let mut rest = lines.lines().skip(1);
    let (line, more) = (rest.next().unwrap_or_default(), rest.count());
    let items = line.strip_prefix(&format!("entries {name} = ")).filter(|_| more == 0).ok_or_else(|| format!("pictures.txt: {}", line.chars().take(80).collect::<String>()))?;
    let places: Vec<&str> = items.split(' ').filter_map(|i| i.rsplit_once(':')).filter(|(_, c)| c.len() == 8).map(|(at, _)| at).collect();
    let distinct: BTreeSet<&str> = places.iter().copied().collect();
    if places.len() != items.split(' ').count() || distinct.len() != places.len() {
        return Err("an entry is not palette:index:color, or is there twice".into());
    }
    Ok(places.len())
}

/// The mod file of the car with a tint over a whole palette picture, and one texel of another picture painted.
fn tint_file(base: &CarBase<'_>, files: &Files, t: &mut Tally) {
    use modfile::pack;
    const STAGE: &str = "mod file: a tint is colors only";
    let id = base.car.id.clone();
    let shown = |f: &(&String, &Vec<u8>)| texture::read_png(f.1).ok().filter(|p| first_shown(p).is_some());
    let Some((name, pic)) = files.iter().filter(|f| f.0.contains(".p") && f.0.ends_with(".png")).find_map(|f| Some((f.0.clone(), shown(&f)?))) else {
        return t.skip(STAGE);
    };
    let mut mine = files.clone();
    let new = tinted(&pic);
    if new == pic {
        return t.skip(STAGE);
    }
    mine.insert(name.clone(), texture::png(&new).unwrap_or_default());
    let same: BTreeSet<String> = files.keys().filter(|k| **k != name).cloned().collect();
    let done = pack::car_members(base, &(mine.clone(), same.clone()), &texture::plain).and_then(|(m, whole)| {
        let n = colors_only(&m, &name)?;
        if !whole.is_empty() {
            return Err(format!("said to be whole: {whole:?}"));
        }
        match pack::found_of_base(base, &m)? {
            0 => Ok(n),
            runs => Err(format!("{runs} runs of the car's data")),
        }
    });
    match done {
        Ok(n) => {
            t.pass(STAGE);
            t.entries += n;
        }
        Err(e) => return t.fail(STAGE, &id, e.chars().take(300).collect()),
    }
    // One painted texel of another picture beside the tint: that one goes as a patch, the tint still as colors.
    const BOTH: &str = "mod file: a tint and a painted texel";
    let Some((other, mut pic)) = files.iter().filter(|f| *f.0 != name && f.0.ends_with(".png")).find_map(|f| Some((f.0.clone(), shown(&f)?))) else {
        return t.skip(BOTH);
    };
    let (at, fresh) = (first_shown(&pic).unwrap_or(0), unused(&pic));
    pic.rgba[at * 4..at * 4 + 4].copy_from_slice(&fresh);
    mine.insert(other.clone(), texture::png(&pic).unwrap_or_default());
    let same: BTreeSet<String> = same.into_iter().filter(|k| *k != other).collect();
    match pack::car_members(base, &(mine, same), &texture::plain) {
        Ok((m, _)) if m.iter().any(|x| x.0 == name) => t.fail(BOTH, &id, "the tinted picture is in the mod file".into()),
        Ok((m, _)) => match pack::found_of_base(base, &m) {
            Ok(0) => t.pass(BOTH),
            other => t.fail(BOTH, &id, format!("{other:?} runs of the car's data")),
        },
        Err(e) => t.fail(BOTH, &id, e.chars().take(300).collect()),
    }
}

/// The mod file of the car: none for the untouched folder; for a folder with a name, paint, palette and picture
/// change, members that give the folder's changes back (checked as they are made) and hold nothing of the car.
fn mod_file(base: &CarBase<'_>, files: &Files, t: &mut Tally) {
    use modfile::pack;
    let id = base.car.id.clone();
    match pack::car_members(base, &(files.clone(), BTreeSet::new()), &texture::plain) {
        Ok((m, _)) if m.is_empty() => t.pass("mod file: untouched"),
        Ok((m, _)) => t.fail("mod file: untouched", &id, format!("{} members", m.len())),
        Err(e) => t.fail("mod file: untouched", &id, e),
    }
    let mut mine = files.clone();
    let mut touched: BTreeSet<&str> = BTreeSet::new();
    let mut line = |file: &'static str, start: &str, end: &str, to: &dyn Fn(&str) -> String| {
        let old = text(&mine, file);
        let at = value_lines(&old).into_iter().find(|(_, n, _)| n.starts_with(start) && n.ends_with(end));
        if let Some((line, name, value)) = at {
            let new = old.replacen(&format!("{line}\n"), &format!("{name} = {}\n", to(&value)), 1);
            if new != old {
                mine.insert(file.to_string(), new.into_bytes());
                touched.insert(file);
            }
        }
    };
    let flip = |v: &str| format!("{}{}", if v.starts_with("5a") { "a5" } else { "5a" }, v.get(2..).unwrap_or(""));
    line("specs.txt", "name.", "", &|_| "Proof Car #1".to_string());
    line("paints.txt", "paint.0.", ".name", &|_| "Proof Blue".to_string());
    line("paints.txt", "paint.0.", ".chip", &flip);
    // (a list with one item changed and a note of the player's beside it)
    line("paints.txt", "palette.", "", &|v| format!("{}  # my note", flip(v)));
    line("paints.txt", "lit.", ".diffuse", &|v| format!("{}  # my note", if v.starts_with("0.5 ") { v.replacen("0.5", "0.25", 1) } else { format!("0.5 {}", v.split_once(' ').map_or("", |x| x.1)) }));
    // (a list one item longer, or shorter where it is full: every other item is the car's own)
    let mut longer = false;
    let specs: Vec<String> = text(&mine, "specs.txt")
        .lines()
        .map(|l| {
            let Some(rest) = l.strip_prefix("car.spec.engine.torque_curve = ") else { return l.to_string() };
            let v = rest.split("  #").next().unwrap_or(rest).trim_end();
            let points: Vec<&str> = v.split(' ').collect();
            let last = points.last().and_then(|p| p.split(':').next()).and_then(|r| r.parse::<f64>().ok()).unwrap_or(0.0);
            // (three GT2 cars' own curves have an rpm that falls, 7200 then 6800: a changed line that keeps it is
            // refused, as it should be, so the line is left alone there)
            let rpms: Vec<f64> = points.iter().filter_map(|p| p.split(':').next()?.parse().ok()).collect();
            if rpms.windows(2).any(|w| w[1] < w[0]) {
                return l.to_string();
            }
            // (one GT4 car's own torque is over what a changed line may hold, 1311 N.m: left alone too)
            if points.iter().filter_map(|p| p.split(':').nth(1)?.parse::<f64>().ok()).any(|t| t > 1311.0) {
                return l.to_string();
            }
            longer = true;
            // (the most points the line's own comment allows: "2 to 16 points")
            let most = rest.split_once(" to ").and_then(|c| c.1.split(' ').next()).and_then(|n| n.parse::<usize>().ok()).unwrap_or(16);
            // (some GT2 curves end in their last point repeated: a changed line must have rpm rising, so there the
            // repeats go; else one point more, or one less where the line is full)
            let rpm = |p: &&str| p.split(':').next().map(str::to_string);
            let mut keep = points.len();
            while keep > 2 && rpm(&points[keep - 1]) == rpm(&points[keep - 2]) {
                keep -= 1;
            }
            if keep < points.len() {
                format!("car.spec.engine.torque_curve = {}", points[..keep].join(" "))
            } else if points.len() < most && last + 100.0 <= 25_500.0 {
                format!("car.spec.engine.torque_curve = {v} {}:1", last + 100.0)
            } else {
                format!("car.spec.engine.torque_curve = {}", points[..points.len().saturating_sub(1).max(2)].join(" "))
            }
        })
        .collect();
    if longer {
        mine.insert("specs.txt".to_string(), (specs.join("\n") + "\n").into_bytes());
        touched.insert("specs.txt");
    }
    // (a new paint, and a list of it changed: it is read against the paint it copies)
    let count = base.car.visual.paints.len();
    let mut new_paint = false;
    if count > 0
        && let Ok((car, textures)) = modfile::paints::with_new(base.car, base.textures, &[0])
    {
        let stock = modfile::paints::line_names(base.car, base.textures);
        let with = modfile::paints::export(&car, &textures);
        let list = value_lines(&with).into_iter().find(|(_, n, v)| !stock.contains(n) && (n.starts_with("palette.") || n.ends_with(".diffuse")) && v.contains(' '));
        let mut add = format!("paint.{count}.from = 0\n");
        if let Some((_, name, value)) = list {
            let to = if name.starts_with("palette.") { flip(&value) } else { format!("0.5 {}", value.split_once(' ').map_or("", |x| x.1)) };
            add.push_str(&format!("{name} = {to}\n"));
        }
        let old = text(&mine, "paints.txt");
        mine.insert("paints.txt".to_string(), format!("{old}{add}").into_bytes());
        touched.insert("paints.txt");
        new_paint = true;
    }
    let mut painted = None;
    if let Some((name, bytes)) = files.iter().find(|f| f.0.ends_with(".png"))
        && let Ok(mut pic) = texture::read_png(bytes)
        && let Some(at) = first_shown(&pic)
    {
        let fresh = unused(&pic);
        let old: [u8; 4] = [pic.rgba[at * 4], pic.rgba[at * 4 + 1], pic.rgba[at * 4 + 2], pic.rgba[at * 4 + 3]];
        for c in pic.rgba.chunks_exact_mut(4).filter(|c| **c == old) {
            c.copy_from_slice(&fresh);
        }
        if let Ok(b) = texture::png(&pic) {
            mine.insert(name.clone(), b);
            painted = Some(name.clone());
        }
    }
    let same: BTreeSet<String> =
        files.keys().filter(|k| !touched.contains(k.as_str()) && painted.as_ref() != Some(k)).cloned().collect();
    if touched.is_empty() && painted.is_none() {
        return t.skip("mod file: edited");
    }
    let members = match pack::car_members(base, &(mine, same), &texture::plain) {
        Ok((m, _)) => m,
        Err(e) => return t.fail("mod file: edited", &id, e.chars().take(300).collect()),
    };
    if members.is_empty() {
        return t.fail("mod file: edited", &id, "no members".into());
    }
    let size: u64 = members.iter().map(|m| m.1.len() as u64).sum();
    t.packed = (t.packed.0 + size, t.packed.1.max(size));
    t.pass("mod file: edited");
    match pack::found_of_base(base, &members) {
        Ok(0) => t.pass("mod file: nothing of the car"),
        Ok(n) => t.fail("mod file: nothing of the car", &id, format!("{n} runs of the car's data")),
        Err(e) => t.fail("mod file: nothing of the car", &id, e),
    }
    for (stage, did) in [("mod file: with a list one item longer or shorter", longer), ("mod file: with a new paint", new_paint)] {
        if did { t.pass(stage) } else { t.skip(stage) }
    }
    // The text members hold none of the car's values as text: a kept item of a list is named by its place.
    let whole: Vec<(String, Vec<u8>)> = files.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    match (pack::text_found_of_base(base, &members), pack::text_found_of_base(base, &whole)) {
        (Ok(0), Ok(n)) if n > 0 => t.pass("mod file: none of the car's values as text"),
        (a, b) => t.fail("mod file: none of the car's values as text", &id, format!("in the mod file {a:?}, in the folder {b:?}")),
    }
    // (the search finds the car where it is: in its own folder)
    match pack::found_of_base(base, &whole) {
        Ok(0) => t.note("the search finds nothing in the car's own folder (no telling run)"),
        Ok(_) => t.pass("mod file: the search finds the folder"),
        Err(e) => t.fail("mod file: the search finds the folder", &id, e),
    }
}

fn one(base: &CarBase<'_>, t: &mut Tally) {
    let id = base.car.id.clone();
    let files: Files = match export_car(base) {
        Ok(f) => f.into_iter().collect(),
        Err(e) => return t.fail("export", &id, e),
    };
    t.pass("export");
    t.files += files.len();
    t.bytes += files.values().map(|b| b.len() as u64).sum::<u64>();
    // No edit, every file read in full.
    let (edit, faults) = read(base, &files, &BTreeSet::new());
    if !faults.0.is_empty() {
        t.fail("no edit", &id, said(&faults).chars().take(300).collect());
    } else if !edit.is_empty() {
        t.fail("no edit", &id, format!("{edit:?}").chars().take(300).collect());
    } else {
        t.pass("no edit");
    }
    // The empty edit gives the base records, byte for byte.
    match apply_car(base, &Edit { base: id.clone(), ..Edit::default() }, &texture::plain) {
        Err(e) => t.fail("base again", &id, e),
        Ok(done) => {
            let same = encode_blocks(&done.car).ok() == encode_blocks(base.car).ok()
                && encode_blocks(&done.textures).ok() == encode_blocks(base.textures).ok()
                && done.rows.as_ref() == base.rows.map(|r| r.0);
            if same {
                t.pass("base again");
            } else {
                t.fail("base again", &id, "other bytes".into());
            }
        }
    }
    if std::env::var("PROOF_NO_MOD_FILE").is_err() {
        mod_file(base, &files, t);
        tint_file(base, &files, t);
    }
    if std::env::var("PROOF_MOD_FILE_ONLY").is_ok() {
        return;
    }
    // A spec line and (GT2) a row line.
    let specs = value_lines(&text(&files, "specs.txt"));
    for (stage, is_row) in [("edit: spec line", false), ("edit: GT2 row line", true)] {
        if is_row && base.rows.is_none() {
            continue;
        }
        let mut last = None;
        let mut ok = false;
        let candidates = specs.iter().filter(|(_, name, _)| {
            let names = ["name.", "short_name.", "grade."].iter().any(|p| name.starts_with(p));
            !names && name.starts_with("car.") != is_row
        });
        for (line, name, value) in candidates.take(12) {
            let Some(to) = bump(value) else { continue };
            let got = line_edit(base, &files, "specs.txt", &format!("{line} "), &format!("{name} = {to} "), |e| {
                if is_row {
                    e.rows.len() == 1 && e.rows[0].value.to_string() == to && e.fields.is_empty()
                } else {
                    e.fields.len() == 1 && e.fields[0].path == *name && e.rows.is_empty()
                }
            })
            .or_else(|first| {
                line_edit(base, &files, "specs.txt", &format!("{line}\n"), &format!("{name} = {to}\n"), |e| {
                    e.fields.len() + e.rows.len() == 1
                })
                .map_err(|_| first)
            });
            match got {
                Ok(()) => {
                    ok = true;
                    break;
                }
                Err(e) => last = Some(e),
            }
        }
        match (ok, last) {
            (true, _) => t.pass(stage),
            (false, Some(e)) => t.fail(stage, &id, e),
            (false, None) => t.skip(stage),
        }
    }
    // The name line.
    match specs.iter().find(|(_, n, _)| n.starts_with("name.")) {
        None => t.skip("edit: car name"),
        Some((line, name, _)) => {
            match line_edit(base, &files, "specs.txt", &format!("{line}\n"), &format!("{name} = Proof Car #1\n"), |e| {
                e.fields.len() == 1 && e.rows.is_empty()
            }) {
                Ok(()) => t.pass("edit: car name"),
                Err(e) => t.fail("edit: car name", &id, e),
            }
        }
    }
    // Paint lines.
    let paints = value_lines(&text(&files, "paints.txt"));
    let find = |start: &str, end: &str| paints.iter().find(|(_, n, _)| n.starts_with(start) && n.ends_with(end));
    let paint_line = |stage: &'static str, at: Option<&(String, String, String)>, to: &dyn Fn(&str) -> String, t: &mut Tally| {
        let Some((line, name, value)) = at else { return t.skip(stage) };
        let got = line_edit(base, &files, "paints.txt", &format!("{line}\n"), &format!("{name} = {}\n", to(value)), |e| {
            e.paints.len() == 1 && !matches!(e.paints[0], PaintOp::Add { .. }) && e.textures.is_empty() && e.fields.is_empty()
        });
        match got {
            Ok(()) => t.pass(stage),
            Err(e) => t.fail(stage, &id, e),
        }
    };
    let flip = |v: &str| -> String {
        let head = if v.starts_with("5a") { "a5" } else { "5a" };
        format!("{head}{}", v.get(2..).unwrap_or(""))
    };
    paint_line("edit: paint name", find("paint.0.", ".name"), &|_| "Proof Blue".to_string(), t);
    paint_line("edit: paint chip", find("paint.0.", ".chip"), &flip, t);
    paint_line("edit: palette color", find("palette.", ""), &flip, t);
    paint_line(
        "edit: lit term",
        find("lit.", ".ambient"),
        &|v| {
            let mut n: Vec<&str> = v.split(' ').collect();
            n[0] = if n[0] == "0.5" { "0.25" } else { "0.5" };
            n.join(" ")
        },
        t,
    );
    // A new paint: a copy of paint 0, named.
    let count = base.car.visual.paints.len();
    if count == 0 || count >= 64 {
        t.skip("edit: new paint");
    } else {
        let mut mine = files.clone();
        let new = format!("{}paint.{count}.from = 0\npaint.{count}.name = Proof Orange\n", text(&files, "paints.txt"));
        mine.insert("paints.txt".into(), new.into_bytes());
        let (edit, faults) = read(base, &mine, &others(&files, "paints.txt"));
        let want = [PaintOp::Add { from: 0 }, PaintOp::Name { paint: count as u32, name: "Proof Orange".into() }];
        if faults.errors() > 0 {
            t.fail("edit: new paint", &id, said(&faults).chars().take(300).collect());
        } else if edit.paints != want {
            t.fail("edit: new paint", &id, format!("{:?}", edit.paints).chars().take(300).collect());
        } else {
            match apply_car(base, &edit, &texture::plain) {
                Ok(done) if done.car.visual.paints.len() == count + 1 => {
                    // The new records are no edit against their own export, and the old paints' pictures stay.
                    let after = CarBase { car: &done.car, textures: &done.textures, rows: base.rows };
                    match export_car(&after) {
                        Ok(again) => {
                            let again: Files = again.into_iter().collect();
                            let kept = files.iter().filter(|f| f.0.ends_with(".png")).all(|(k, v)| again.get(k) == Some(v));
                            let (e2, f2) = read(&after, &again, &BTreeSet::new());
                            if kept && e2.is_empty() && f2.0.is_empty() {
                                t.pass("edit: new paint");
                            } else {
                                t.fail("edit: new paint", &id, format!("kept {kept}, then {} {e2:?}", said(&f2)).chars().take(300).collect());
                            }
                        }
                        Err(e) => t.fail("edit: new paint", &id, e),
                    }
                }
                Ok(_) => t.fail("edit: new paint", &id, "the paint count is not one more".into()),
                Err(e) => t.fail("edit: new paint", &id, e),
            }
        }
    }
    // Pictures: a recolor (every texel of one color) and a repaint (one texel).
    let Some((name, bytes)) = files.iter().find(|f| f.0.ends_with(".png")) else {
        t.skip("edit: recolor");
        t.skip("edit: repaint");
        return;
    };
    let pic = match texture::read_png(bytes) {
        Ok(p) => p,
        Err(e) => return t.fail("edit: recolor", &id, e),
    };
    let Some(at) = first_shown(&pic) else {
        t.skip("edit: recolor");
        t.skip("edit: repaint");
        return;
    };
    let fresh = unused(&pic);
    let old: [u8; 4] = [pic.rgba[at * 4], pic.rgba[at * 4 + 1], pic.rgba[at * 4 + 2], pic.rgba[at * 4 + 3]];
    for (stage, all) in [("edit: recolor", true), ("edit: repaint", false)] {
        let mut new = pic.clone();
        for (k, c) in new.rgba.chunks_exact_mut(4).enumerate() {
            if (all && c == old) || (!all && k == at) {
                c.copy_from_slice(&fresh);
            }
        }
        let mut mine = files.clone();
        match texture::png(&new) {
            Ok(b) => mine.insert(name.clone(), b),
            Err(e) => {
                t.fail(stage, &id, e);
                continue;
            }
        };
        let (edit, faults) = read(base, &mine, &others(&files, name));
        if faults.errors() > 0 || edit.textures.len() != 1 || edit.paints.len() + edit.fields.len() + edit.rows.len() > 0 {
            t.fail(stage, &id, format!("{} ops, {}", edit.textures.len(), said(&faults)).chars().take(300).collect());
            continue;
        }
        let done = match apply_car(base, &edit, &texture::plain) {
            Ok(d) => d,
            Err(e) => {
                t.fail(stage, &id, format!("apply: {e}"));
                continue;
            }
        };
        if !done.notes.merged.is_empty() {
            t.note(&format!("{stage}: colors merged"));
        }
        if !done.notes.new_textures.is_empty() {
            t.note(&format!("{stage}: became a texture of its own"));
        }
        if !done.notes.stored_again.is_empty() {
            t.note(&format!("{stage}: true color stored again"));
        }
        // The new records show the player's picture: as the same file, or as the new texture's.
        let after = CarBase { car: &done.car, textures: &done.textures, rows: base.rows };
        let shown = match export_car(&after) {
            Ok(again) => {
                let exact = again
                    .iter()
                    .filter(|f| f.0.ends_with(".png"))
                    .any(|(_, b)| texture::read_png(b).is_ok_and(|p| same_picture(&p, &new)));
                if !exact && done.notes.merged.is_empty() {
                    Err("the new records do not show the picture".to_string())
                } else {
                    Ok(())
                }
            }
            Err(e) => Err(e),
        };
        match shown {
            Ok(()) => t.pass(stage),
            Err(e) => t.fail(stage, &id, e),
        }
    }
}

/// The same texels; a clear texel is the same whatever its color.
fn same_picture(a: &Picture, b: &Picture) -> bool {
    a.width == b.width
        && a.height == b.height
        && a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).all(|(x, y)| x == y || (x[3] == 0 && y[3] == 0))
}

fn title(root: &Path) -> Result<(), String> {
    let start = Instant::now();
    let ovol = Ovol::open(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let mut ids: Vec<String> = Vec::new();
    for (_, v) in &ovol.volumes {
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            if r.kind == Kind::Car.tag() && r.sub == 0 {
                ids.push(v.index.entry(&r).key.id);
            }
        }
    }
    ids.sort();
    ids.dedup();
    // PROOF_PART=<k>/<n>: the cars whose place in the sorted list is k modulo n (n runs at once cover them all).
    if let Some((k, n)) = std::env::var("PROOF_PART").ok().as_deref().and_then(|p| p.split_once('/')).and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok().filter(|n| *n > 0)?))) {
        let mut at = 0;
        ids.retain(|_| {
            at += 1;
            (at - 1) % n == k
        });
    }
    // PROOF_ONLY=<id>: that car alone (to look at one failure).
    if let Ok(only) = std::env::var("PROOF_ONLY") {
        ids.retain(|i| *i == only);
    }
    let key = |id: &str, kind: Kind| Key { id: id.to_string(), kind: kind.tag(), sub: 0 };
    let mut rows: BTreeMap<String, Option<CarRows>> = BTreeMap::new();
    let mut plain = Tally::default();
    let mut editions = Tally::default();
    for id in &ids {
        let tag = id.split_once('~').map(|x| x.1);
        let t = if tag.is_some() { &mut editions } else { &mut plain };
        t.cars += 1;
        let car: Car = match ovol.read_record(&key(id, Kind::Car)) {
            Some(Ok(c)) => c,
            other => {
                t.fail("read", id, format!("{:?}", other.map(|r| r.err())));
                continue;
            }
        };
        let textures: TexSet = match ovol.read_record(&key(id, Kind::TexSet)) {
            Some(Ok(c)) => c,
            None => {
                t.note("no textures record");
                TexSet { textures: Vec::new() }
            }
            Some(Err(e)) => {
                t.fail("read", id, format!("{e:?}"));
                continue;
            }
        };
        let mut row = None;
        if id.starts_with("gt2-") {
            let rows_id = match tag {
                Some(tag) => format!("{CARS_ID}~{tag}"),
                None => CARS_ID.to_string(),
            };
            let db = rows.entry(rows_id.clone()).or_insert_with(|| {
                ovol.read_record::<Gt2Classic>(&key(&rows_id, Kind::Gt2Classic))
                    .and_then(Result::ok)
                    .and_then(|c| c.cars)
            });
            let code = id.trim_start_matches("gt2-").split('~').next().and_then(car_code);
            row = db.as_ref().and_then(|db| Some((db, db.cars.iter().position(|c| Some(c.id) == code)?)));
            if row.is_none() {
                t.note("GT2 car with no car row (specs from the record)");
            }
        }
        one(&CarBase { car: &car, textures: &textures, rows: row }, t);
    }
    for (name, t) in [("", &plain), (" editions (~tag)", &editions)] {
        if t.cars == 0 {
            continue;
        }
        println!(
            "{}{name}: {} cars, {} files, {:.1} MB exported, {:.0} s",
            root.display(),
            t.cars,
            t.files,
            t.bytes as f64 / 1e6,
            start.elapsed().as_secs_f64()
        );
        for (stage, (pass, skip)) in &t.stages {
            let failed = t.failed.get(stage).map_or(0, Vec::len);
            println!("  {stage:<22} ok {pass:>5}  failed {failed:>5}  no such thing {skip:>5}");
        }
        println!("  mod files of the tinted pictures: {} palette colors, no texel", t.entries);
        println!("  mod file members of the edited cars: {:.1} MB together, the largest {:.1} KB", t.packed.0 as f64 / 1e6, t.packed.1 as f64 / 1e3);
        for (what, n) in &t.notes {
            println!("  note: {what}: {n}");
        }
        for (stage, list) in &t.failed {
            for (car, why) in list.iter().take(6) {
                println!("  FAILED {stage}: {car}: {why}");
            }
        }
    }
    Ok(())
}

fn main() {
    let roots: Vec<String> = std::env::args().skip(1).collect();
    if roots.is_empty() {
        eprintln!("proof <ovol root of one title> [more roots]");
        std::process::exit(2);
    }
    for r in &roots {
        if let Err(e) = title(Path::new(r)) {
            println!("{r}: {e}");
        }
    }
}
