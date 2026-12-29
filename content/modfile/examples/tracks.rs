//! The proof over an install's tracks: every track exported and read back is no edit, and an edit of each kind
//! comes back as exactly that edit: a name, every line at both ends of its range, every choice, a recolored
//! picture and one repainted texel; and the mod file of an edited track gives the edit back and holds nothing of
//! the track. Reads only; writes nothing.
//!
//! `tracks <ovol root of one title> [more roots]`; TRACKS_ONLY=<id> for one track; PROOF_PART=<k>/<n> for a part.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use modfile::Faults;
use modfile::manifest::{ItemKind, Manifest};
use modfile::pack;
use modfile::texture::{self, Picture};
use modfile::track::{TrackBase, TrackEdit, apply_track, diff_track, export_track};
use ovol::format::codec::encode_blocks;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Cell, Course};
use ovol::models::records::texture::TexSet;

type Files = BTreeMap<String, Vec<u8>>;

#[derive(Default)]
struct Tally {
    stages: BTreeMap<&'static str, (usize, usize)>,
    failed: Vec<(&'static str, String, String)>,
    lines: usize,
    files: usize,
    bytes: u64,
    members: u64,
    /// Palette entries the tinted pictures' mod files held.
    entries: usize,
    /// By kind of line (indices as `*`): the lowest and highest of the game's own numbers.
    seen: BTreeMap<String, (f64, f64)>,
    notes: BTreeMap<String, usize>,
}

impl Tally {
    fn pass(&mut self, s: &'static str) {
        self.stages.entry(s).or_default().0 += 1;
    }
    fn skip(&mut self, s: &'static str) {
        self.stages.entry(s).or_default().1 += 1;
    }
    fn fail(&mut self, s: &'static str, id: &str, why: String) {
        self.stages.entry(s).or_default();
        self.failed.push((s, id.to_string(), why.chars().take(300).collect()));
    }
}

fn read(base: &TrackBase<'_>, files: &Files, skip: &BTreeSet<String>) -> (TrackEdit, Faults) {
    let mut f = Faults::default();
    let e = diff_track(base, files, skip, "tracks/x/", &texture::plain, &mut f);
    (e, f)
}

fn said(f: &Faults) -> String {
    f.0.iter().map(|x| format!("{}: {}", x.file, x.text)).collect::<Vec<_>>().join(" | ")
}

/// A line of track.txt: its name, its value, and its range when it has one.
type ValueLine = (String, String, Option<(String, String)>);

/// (name, value, the comment's range if it has one)
fn value_lines(t: &str) -> Vec<ValueLine> {
    t.lines()
        .skip(1)
        .filter_map(|l| {
            let (name, rest) = l.split_once(" = ")?;
            let (value, comment) = match rest.split_once("  # ") {
                Some((v, c)) => (v.trim_end(), c),
                None => (rest.trim_end(), ""),
            };
            let range = comment.rsplit(", ").next().and_then(|r| r.split_once("..")).filter(|(a, b)| a.parse::<f64>().is_ok() && b.parse::<f64>().is_ok());
            Some((name.to_string(), value.to_string(), range.map(|(a, b)| (a.to_string(), b.to_string()))))
        })
        .collect()
}

fn first_shown(p: &Picture) -> Option<usize> {
    p.rgba.chunks_exact(4).position(|c| c[3] != 0)
}

fn unused(p: &Picture) -> [u8; 4] {
    let have: BTreeSet<[u8; 4]> = p.rgba.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    (0..=255u8).map(|k| [k, 255 - k, 77, 255]).find(|c| !have.contains(c)).unwrap_or([1, 2, 3, 255])
}

fn same_picture(a: &Picture, b: &Picture) -> bool {
    a.width == b.width && a.height == b.height && a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).all(|(x, y)| x == y || (x[3] == 0 && y[3] == 0))
}

fn one(base: &TrackBase<'_>, t: &mut Tally) {
    let id = base.course.id.clone();
    let files: Files = match export_track(base) {
        Ok(f) => f.into_iter().collect(),
        Err(e) => return t.fail("export", &id, e),
    };
    t.pass("export");
    t.files += files.len();
    t.bytes += files.values().map(|b| b.len() as u64).sum::<u64>();
    let (edit, faults) = read(base, &files, &BTreeSet::new());
    if !faults.0.is_empty() || !edit.is_empty() {
        t.fail("no edit", &id, format!("{} {edit:?}", said(&faults)));
    } else {
        t.pass("no edit");
    }
    match apply_track(base, &TrackEdit { base: id.clone(), ..TrackEdit::default() }, &texture::plain) {
        Ok(d) if encode_blocks(&d.course).ok() == encode_blocks(base.course).ok() && encode_blocks(&d.textures).ok() == encode_blocks(base.textures).ok() => t.pass("base again"),
        Ok(_) => t.fail("base again", &id, "other bytes".into()),
        Err(e) => t.fail("base again", &id, e),
    }
    let pngs: BTreeSet<String> = files.keys().filter(|k| k.ends_with(".png")).cloned().collect();
    let text = String::from_utf8_lossy(&files["track.txt"]).into_owned();
    let lines = value_lines(&text);
    t.lines += lines.len();
    // The game's own values: each inside its line's range, and (GT3, GT4) a light has its colors line.
    let mut outside = Vec::new();
    for (name, value, range) in &lines {
        let Some((lo, hi)) = range else { continue };
        let kind: String = name.split('.').map(|p| if p.parse::<usize>().is_ok() { "*" } else { p }).collect::<Vec<_>>().join(".");
        let (lo, hi): (f64, f64) = (lo.parse().unwrap_or(0.0), hi.parse().unwrap_or(0.0));
        for x in value.split([' ', ':']).filter_map(|x| x.parse::<f64>().ok()) {
            let seen = t.seen.entry(kind.clone()).or_insert((x, x));
            *seen = (seen.0.min(x), seen.1.max(x));
            if x < lo || x > hi {
                outside.push(format!("{name}: {x}"));
            }
        }
    }
    match outside.first() {
        None => t.pass("stock values in range"),
        Some(o) => t.fail("stock values in range", &id, format!("{} outside, first {o}", outside.len())),
    }
    let lights = base.course.lighting.as_ref().map_or(0, |l| l.car_lights.len() + l.scene_lights.len());
    match (lights, lines.iter().filter(|l| l.0.ends_with(".colors")).count()) {
        (0, _) => t.skip("lights have their colors line"),
        (n, m) if n == m => t.pass("lights have their colors line"),
        (n, m) => t.fail("lights have their colors line", &id, format!("{n} lights, {m} lines")),
    }
    // One changed line: the edit is that line, it applies, and the new records export the player's text.
    let line_edit = |stage: &'static str, name: &str, old: &str, to: &str, t: &mut Tally| {
        if old == to {
            return;
        }
        let new: String = text
            .lines()
            .map(|l| if l.starts_with(&format!("{name} = ")) { l.replacen(&format!("{name} = {old}"), &format!("{name} = {to}"), 1) } else { l.to_string() } + "\n")
            .collect();
        let mut mine = files.clone();
        mine.insert("track.txt".into(), new.into_bytes());
        let (edit, faults) = read(base, &mine, &pngs);
        if !faults.0.is_empty() || edit.fields.len() != 1 || edit.fields[0].path != name || !edit.textures.is_empty() {
            return t.fail(stage, &id, format!("{name} = {to}: {} {:?}", said(&faults), edit.fields));
        }
        match apply_track(base, &edit, &texture::plain) {
            Err(e) => t.fail(stage, &id, format!("{name} = {to}: apply: {e}")),
            Ok(done) => {
                let again = modfile::track::export_text(&done.course);
                let got = value_lines(&again).into_iter().find(|l| l.0 == name).map(|l| l.1);
                let same_rest = value_lines(&again).iter().zip(&lines).all(|(a, b)| a.0 == b.0 && (a.0 == name || a.1 == b.1));
                // (a number an f32 holds prints as the f32 nearest to what was typed)
                let near = |a: &str, b: &str| {
                    let n = |s: &str| s.split([' ', ':']).map(|x| x.parse::<f64>()).collect::<Result<Vec<_>, _>>();
                    a == b || matches!((n(a), n(b)), (Ok(x), Ok(y)) if x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| (p - q).abs() <= 1e-6 * q.abs().max(1.0)))
                };
                if got.as_deref().is_some_and(|g| near(g, to)) && same_rest {
                    t.pass(stage)
                } else {
                    t.fail(stage, &id, format!("{name} = {to}: exports {got:?}, the rest the same: {same_rest}"))
                }
            }
        }
    };
    for (name, value, range) in &lines {
        if name.starts_with("name.") {
            line_edit("edit: name", name, value, "Proof Track #1", t);
        } else if let Some((lo, hi)) = range {
            // every number of the line at the low end, then at the high end
            for (stage, end) in [("edit: line at its low end", lo), ("edit: line at its high end", hi)] {
                let to: String = value.split(' ').map(|item| item.split(':').map(|_| end.as_str()).collect::<Vec<_>>().join(":")).collect::<Vec<_>>().join(" ");
                line_edit(stage, name, value, &to, t);
            }
        } else {
            let other = match value.as_str() {
                "yes" => "no",
                "no" => "yes",
                "day" => "night",
                _ => "day",
            };
            line_edit("edit: choice", name, value, other, t);
        }
    }
    // What a stranger's line must not do: past each end, the wrong count, no number.
    let refused = |stage: &'static str, name: &str, old: &str, to: &str, t: &mut Tally| {
        let new = text.replacen(&format!("{name} = {old}"), &format!("{name} = {to}"), 1);
        let mut mine = files.clone();
        mine.insert("track.txt".into(), new.into_bytes());
        let (_, faults) = read(base, &mine, &pngs);
        if faults.stops() { t.pass(stage) } else { t.fail(stage, &id, format!("{name} = {to} was taken")) }
    };
    if let Some((name, value, Some((lo, hi)))) = lines.iter().find(|l| l.2.is_some()) {
        let all = |x: String| value.split(' ').map(|item| item.split(':').map(|_| x.as_str()).collect::<Vec<_>>().join(":")).collect::<Vec<_>>().join(" ");
        refused("refused: under the range", name, value, &all((lo.parse::<f64>().unwrap() - 1.0).to_string()), t);
        refused("refused: over the range", name, value, &all((hi.parse::<f64>().unwrap() + 1.0).to_string()), t);
        refused("refused: one number more", name, value, &format!("{value} {lo}"), t);
        refused("refused: not a number", name, value, &all("nan".into()), t);
    } else {
        t.skip("refused: under the range");
    }
    mod_file(base, &files, &lines, t);
    tint_file(base, &files, t);
    // Pictures: a recolor (every texel of one color) and a repaint (one texel).
    let Some((name, bytes)) = files.iter().find(|f| f.0.ends_with(".png") && texture::read_png(f.1).is_ok_and(|p| first_shown(&p).is_some())) else {
        t.skip("edit: recolor");
        t.skip("edit: repaint");
        return;
    };
    let pic = texture::read_png(bytes).unwrap();
    let at = first_shown(&pic).unwrap();
    let fresh = unused(&pic);
    let old: [u8; 4] = [pic.rgba[at * 4], pic.rgba[at * 4 + 1], pic.rgba[at * 4 + 2], pic.rgba[at * 4 + 3]];
    let others: BTreeSet<String> = files.keys().filter(|k| *k != name).cloned().collect();
    for (stage, all) in [("edit: recolor", true), ("edit: repaint", false)] {
        let mut new = pic.clone();
        for (k, c) in new.rgba.chunks_exact_mut(4).enumerate() {
            if (all && c == old) || (!all && k == at) {
                c.copy_from_slice(&fresh);
            }
        }
        let mut mine = files.clone();
        mine.insert(name.clone(), texture::png(&new).unwrap());
        let (edit, faults) = read(base, &mine, &others);
        if faults.errors() > 0 || edit.textures.len() != 1 || !edit.fields.is_empty() {
            t.fail(stage, &id, format!("{} ops, {}", edit.textures.len(), said(&faults)));
            continue;
        }
        let done = match apply_track(base, &edit, &texture::plain) {
            Ok(d) => d,
            Err(e) => {
                t.fail(stage, &id, format!("apply: {e}"));
                continue;
            }
        };
        for (what, n) in [("colors merged", done.notes.merged.len()), ("became a texture of its own", done.notes.new_textures.len()), ("true color stored again", done.notes.stored_again.len())] {
            if n > 0 {
                *t.notes.entry(format!("{stage}: {what}")).or_default() += 1;
            }
        }
        let after = TrackBase { course: &done.course, textures: &done.textures, cells: base.cells };
        match export_track(&after) {
            Ok(again) => {
                let shown = again.iter().filter(|f| f.0.ends_with(".png")).any(|(_, b)| texture::read_png(b).is_ok_and(|p| same_picture(&p, &new)));
                let again: Files = again.into_iter().collect();
                let (e2, f2) = read(&after, &again, &BTreeSet::new());
                if (shown || !done.notes.merged.is_empty()) && e2.is_empty() && f2.0.is_empty() {
                    t.pass(stage)
                } else {
                    t.fail(stage, &id, format!("shown {shown}, then {} {} ops", said(&f2), e2.textures.len()))
                }
            }
            Err(e) => t.fail(stage, &id, e),
        }
    }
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

/// The mod file of a track with a tint over a whole palette picture: the changed colors and no texel, so the
/// game's picture cannot be got back from it; and the other player's game reads the same edit from it.
fn tint_file(base: &TrackBase<'_>, files: &Files, t: &mut Tally) {
    const STAGE: &str = "mod file: a tint is colors only";
    let id = base.course.id.clone();
    let shown = |f: &(&String, &Vec<u8>)| texture::read_png(f.1).ok().filter(|p| first_shown(p).is_some());
    let Some((name, pic)) = files.iter().filter(|f| f.0.contains(".p") && f.0.ends_with(".png")).find_map(|f| Some((f.0.clone(), shown(&f)?))) else {
        return t.skip(STAGE);
    };
    let new = tinted(&pic);
    if new == pic {
        return t.skip(STAGE);
    }
    let mut mine = files.clone();
    mine.insert(name.clone(), texture::png(&new).unwrap_or_default());
    let skip: BTreeSet<String> = files.keys().filter(|k| k.ends_with(".png") && **k != name).cloned().collect();
    let (edit, faults) = read(base, &mine, &skip);
    if faults.errors() > 0 || edit.textures.len() != 1 {
        return t.fail(STAGE, &id, format!("{} ops, {}", edit.textures.len(), said(&faults)));
    }
    let done = pack::track_members(base, &(mine, skip), &texture::plain).and_then(|(m, whole)| {
        let n = colors_only(&m, &name)?;
        if !whole.is_empty() {
            return Err(format!("said to be whole: {whole:?}"));
        }
        let size: usize = m.iter().map(|x| x.1.len()).sum();
        if size > 64 + name.len() + 16 * n {
            return Err(format!("{size} bytes for {n} colors"));
        }
        match pack::found_of_track(base, &m)? {
            0 => Ok((m, n)),
            runs => Err(format!("{runs} runs of the track's bytes")),
        }
    });
    let (members, n) = match done {
        Ok(d) => d,
        Err(e) => return t.fail(STAGE, &id, e),
    };
    t.entries += n;
    match pack::write_items(&manifest_of(base), &[(ItemKind::Track, id.clone(), members)]) {
        Err(e) => t.fail(STAGE, &id, e),
        Ok(bytes) => {
            let (read, mut faults) = pack::parse(&bytes);
            let back = pack::read_track(&read, base, &texture::plain, &mut faults);
            if faults.errors() == 0 && back == edit { t.pass(STAGE) } else { t.fail(STAGE, &id, format!("read back: {}", said(&faults))) }
        }
    }
}

fn manifest_of(base: &TrackBase<'_>) -> Manifest {
    let id = base.course.id.clone();
    Manifest {
        name: "Proof".into(),
        tag: "proof".into(),
        game: id.split('-').next().unwrap_or_default().to_string(),
        folder_id: "0123456789abcdef".into(),
        items: vec![(ItemKind::Track, id.clone())],
        bases: modfile::folder::track_identity(base).unwrap_or_default().into_iter().map(|(p, h)| (id.clone(), p, h)).collect(),
        ..Manifest::default()
    }
}

/// The mod file of a track with a new name, its first ranged line at the low end and one repainted texel: it
/// gives the folder's edit back, and holds nothing of the track.
fn mod_file(base: &TrackBase<'_>, files: &Files, lines: &[ValueLine], t: &mut Tally) {
    const STAGES: [&str; 3] = ["mod file: the same edit", "mod file: nothing of the track", "mod file: none of its values as text"];
    let id = base.course.id.clone();
    let mut mine = files.clone();
    let mut text = String::from_utf8_lossy(&files["track.txt"]).into_owned();
    if let Some((name, value, _)) = lines.iter().find(|l| l.0.starts_with("name.")) {
        text = text.replacen(&format!("{name} = {value}"), &format!("{name} = Proof Track #1"), 1);
    }
    if let Some((name, value, Some((lo, _)))) = lines.iter().find(|l| l.2.is_some()) {
        let low: String = value.split(' ').map(|item| item.split(':').map(|_| lo.as_str()).collect::<Vec<_>>().join(":")).collect::<Vec<_>>().join(" ");
        text = text.replacen(&format!("{name} = {value}"), &format!("{name} = {low}"), 1);
    }
    mine.insert("track.txt".into(), text.into_bytes());
    let mut skip: BTreeSet<String> = files.keys().filter(|k| k.ends_with(".png")).cloned().collect();
    if let Some((name, bytes)) = files.iter().find(|f| f.0.ends_with(".png") && texture::read_png(f.1).is_ok_and(|p| first_shown(&p).is_some())) {
        let mut pic = texture::read_png(bytes).unwrap();
        let (at, fresh) = (first_shown(&pic).unwrap(), unused(&pic));
        pic.rgba[at * 4..at * 4 + 4].copy_from_slice(&fresh);
        mine.insert(name.clone(), texture::png(&pic).unwrap());
        skip.remove(name);
    }
    let (edit, faults) = read(base, &mine, &skip);
    if faults.errors() > 0 || edit.is_empty() {
        return STAGES.iter().for_each(|s| t.skip(s));
    }
    let members = match pack::track_members(base, &(mine, skip), &texture::plain) {
        Ok((m, _)) => m,
        Err(e) => return t.fail(STAGES[0], &id, e),
    };
    t.members += members.iter().map(|m| m.1.len() as u64).sum::<u64>();
    match pack::write_items(&manifest_of(base), &[(ItemKind::Track, id.clone(), members.clone())]) {
        Err(e) => t.fail(STAGES[0], &id, e),
        Ok(bytes) => {
            let (read, mut faults) = pack::parse(&bytes);
            let back = pack::read_track(&read, base, &texture::plain, &mut faults);
            if faults.errors() == 0 && back == edit { t.pass(STAGES[0]) } else { t.fail(STAGES[0], &id, format!("{} ({} and {} lines, {} and {} pictures)", said(&faults), back.fields.len(), edit.fields.len(), back.textures.len(), edit.textures.len())) }
        }
    }
    match pack::found_of_track(base, &members) {
        Ok(0) => t.pass(STAGES[1]),
        Ok(n) => t.fail(STAGES[1], &id, format!("{n} runs of the track's bytes")),
        Err(e) => t.fail(STAGES[1], &id, e),
    }
    match pack::text_found_of_track(base, &members) {
        0 => t.pass(STAGES[2]),
        n => t.fail(STAGES[2], &id, format!("{n} values")),
    }
}

fn title(root: &Path) -> Result<(), String> {
    let start = Instant::now();
    let ovol = Ovol::open(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let mut ids: Vec<String> = Vec::new();
    for (_, v) in &ovol.volumes {
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            if r.kind == Kind::Course.tag() && r.sub == 0 {
                ids.push(v.index.entry(&r).key.id);
            }
        }
    }
    ids.sort();
    ids.dedup();
    // PROOF_PART=<k>/<n>: the tracks whose place in the sorted list is k modulo n (n runs at once cover them all).
    if let Some((k, n)) = std::env::var("PROOF_PART").ok().as_deref().and_then(|p| p.split_once('/')).and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok().filter(|n| *n > 0)?))) {
        let mut at = 0;
        ids.retain(|_| {
            at += 1;
            (at - 1) % n == k
        });
    }
    if let Ok(only) = std::env::var("TRACKS_ONLY") {
        ids.retain(|i| *i == only);
    }
    let key = |id: &str, kind: Kind, sub: u32| Key { id: id.to_string(), kind: kind.tag(), sub };
    let mut t = Tally::default();
    for id in &ids {
        let course: Course = match ovol.read_record(&key(id, Kind::Course, 0)) {
            Some(Ok(c)) => c,
            other => {
                t.fail("read", id, format!("{:?}", other.map(|r| r.err())));
                continue;
            }
        };
        let textures: TexSet = match ovol.read_record(&key(id, Kind::TexSet, 0)) {
            Some(Ok(c)) => c,
            _ => {
                t.fail("read", id, "no textures".into());
                continue;
            }
        };
        let cells: Result<Vec<Cell>, String> = (0..course.cells.len() as u32)
            .map(|k| ovol.read_record::<Cell>(&key(id, Kind::Cell, k)).ok_or(format!("no cell {k}"))?.map_err(|e| format!("{e:?}")))
            .collect();
        let cells = match cells {
            Ok(c) => c,
            Err(e) => {
                t.fail("read", id, e);
                continue;
            }
        };
        one(&TrackBase { course: &course, textures: &textures, cells: &cells }, &mut t);
    }
    println!("{}: {} tracks, {} files, {:.1} MB exported, {} lines, {:.0} s", root.display(), ids.len(), t.files, t.bytes as f64 / 1e6, t.lines, start.elapsed().as_secs_f64());
    for (stage, (pass, skip)) in &t.stages {
        let failed = t.failed.iter().filter(|f| f.0 == *stage).count();
        println!("  {stage:<30} ok {pass:>6}  failed {failed:>5}  no such thing {skip:>5}");
    }
    println!("  mod files of the tinted pictures: {} palette colors, no texel", t.entries);
    println!("  mod file members of the edited tracks: {:.1} KB together", t.members as f64 / 1e3);
    for (kind, (lo, hi)) in &t.seen {
        println!("  stock {kind}: {lo} to {hi}");
    }
    for (what, n) in &t.notes {
        println!("  note: {what}: {n}");
    }
    let mut shown: BTreeMap<&str, usize> = BTreeMap::new();
    for (stage, id, why) in &t.failed {
        let n = shown.entry(stage).or_default();
        *n += 1;
        if *n <= 5 {
            println!("  FAILED {stage}: {id}: {why}");
        }
    }
    Ok(())
}

fn main() {
    let roots: Vec<String> = std::env::args().skip(1).collect();
    if roots.is_empty() {
        eprintln!("tracks <ovol root of one title> [more roots]");
        std::process::exit(2);
    }
    for r in &roots {
        if let Err(e) = title(Path::new(r)) {
            println!("{r}: {e}");
        }
    }
}
