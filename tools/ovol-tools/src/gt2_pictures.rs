//! `ovol-tools gt2-pictures`: every picture on a GT2 disc, by its catalog id (`title_gt2::pictures`), written out
//! for browsing.
//!
//! ```text
//! ovol-tools gt2-pictures [--disc <GT2 .cue>] [--out <dir>] [--group <name>]
//! ```
//!
//! The disc comes from `--disc` or `GT2_DISC`; output defaults to `~/.cache/gt-legacy/gt2-pictures`.
//! `--group` exports one source folder only (`commonpic`, `page`, `arcade`, ...). Writes `<group>/<id>.png` (the id
//! with `/` as `_`), `sheets/gt2-<group>-sheet-NN.png` (contact sheets: each picture with its id under it on a dark
//! checker, at most 4,096 pixels a side, small pictures enlarged by whole numbers), `index.csv`, `problems.txt`.

mod font;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use title_disc::image::Image;
use title_gt2::pictures::{Entry, Picture, Pictures};
use title_gt2::vol::Gt2Disc;

/// The command's error: a message.
#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<ovol::format::Error> for Error {
    fn from(e: ovol::format::Error) -> Error {
        Error(e.0)
    }
}

struct Args {
    disc: PathBuf,
    out: PathBuf,
    group: Option<String>,
}

fn args(given: &[String]) -> Result<Args, Error> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut a = Args {
        disc: std::env::var_os("GT2_DISC").map(PathBuf::from).unwrap_or_default(),
        out: home.join(".cache/gt-legacy/gt2-pictures"),
        group: None,
    };
    let mut it = given.iter();
    while let Some(k) = it.next() {
        let v = it.next().ok_or_else(|| Error(format!("{k}: no value")))?;
        match k.as_str() {
            "--disc" => a.disc = PathBuf::from(v),
            "--out" => a.out = PathBuf::from(v),
            "--group" => a.group = Some(v.clone()),
            _ => {
                return Err(Error(format!(
                    "unknown option {k} (ovol-tools gt2-pictures [--disc <cue>] [--out <dir>] [--group <name>])"
                )));
            }
        }
    }
    if a.disc.as_os_str().is_empty() {
        return Err(Error("no disc image: pass --disc <cue> or set GT2_DISC".into()));
    }
    Ok(a)
}

/// The file name of picture `id`.
fn file_name(id: &str) -> String {
    let mut s = id.replace('/', "_");
    if s.starts_with('.') {
        s.replace_range(..1, "_");
    }
    s + ".png"
}

fn write_png(path: &Path, w: u32, h: u32, ct: png::ColorType, data: &[u8]) -> Result<(), Error> {
    let f = std::fs::File::create(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(ct);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc
        .write_header()
        .map_err(|e| Error(format!("{}: {e}", path.display())))?;
    wr.write_image_data(data)
        .map_err(|e| Error(format!("{}: {e}", path.display())))
}

/// A CSV field, quoted when it needs to be.
fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// The most a contact sheet is across and down.
const SHEET_MAX: usize = 4096;
const GAP: usize = 8;

/// Contact sheets of one group, filled cell by cell and written when full.
struct Sheets<'a> {
    dir: &'a Path,
    group: String,
    px: Vec<u8>,
    x: usize,
    y: usize,
    row_h: usize,
    used_w: usize,
    count: usize,
    written: Vec<String>,
}

impl<'a> Sheets<'a> {
    fn new(dir: &'a Path, group: &str) -> Sheets<'a> {
        Sheets {
            dir,
            group: group.to_string(),
            px: Vec::new(),
            x: GAP,
            y: GAP,
            row_h: 0,
            used_w: 0,
            count: 0,
            written: Vec::new(),
        }
    }

    fn blank() -> Vec<u8> {
        let mut px = vec![0u8; SHEET_MAX * SHEET_MAX * 3];
        for y in 0..SHEET_MAX {
            for x in 0..SHEET_MAX {
                let v = if (x / 8 + y / 8) % 2 == 0 { 28 } else { 44 };
                px[3 * (y * SHEET_MAX + x)..3 * (y * SHEET_MAX + x) + 3].fill(v);
            }
        }
        px
    }

    /// Adds picture `p` with label `id`.
    fn add(&mut self, id: &str, p: &Picture) -> Result<(), Error> {
        let (w, h) = (p.width as usize, p.height as usize);
        let s = (128 / w.max(h).max(1)).clamp(1, 4);
        let ls = if w * s >= 384 { 2 } else { 1 };
        let label_w = id.chars().count() * font::ADVANCE * ls;
        let (pw, ph) = ((w * s).min(SHEET_MAX - 2 * GAP), (h * s).min(SHEET_MAX - 2 * GAP));
        let cell_w = pw.max(label_w).min(SHEET_MAX - 2 * GAP);
        let cell_h = ph + 4 + font::HEIGHT * ls;
        if self.x + cell_w + GAP > SHEET_MAX {
            self.x = GAP;
            self.y += self.row_h + GAP;
            self.row_h = 0;
        }
        if self.y + cell_h + GAP > SHEET_MAX {
            self.flush()?;
        }
        if self.px.is_empty() {
            self.px = Self::blank();
        }
        let (x0, y0) = (self.x, self.y);
        for y in 0..ph {
            for x in 0..pw {
                let c = &p.rgba[4 * ((y / s) * w + x / s)..4 * ((y / s) * w + x / s) + 4];
                let o = 3 * ((y0 + y) * SHEET_MAX + x0 + x);
                let a = u32::from(c[3]);
                for (dst, &src) in self.px[o..o + 3].iter_mut().zip(&c[..3]) {
                    *dst = ((u32::from(src) * a + u32::from(*dst) * (255 - a)) / 255) as u8;
                }
            }
        }
        // the label band
        for y in y0 + ph..y0 + cell_h {
            let o = 3 * (y * SHEET_MAX + x0);
            self.px[o..o + 3 * cell_w].fill(12);
        }
        font::draw(&mut self.px, SHEET_MAX, x0, y0 + ph + 2, ls, id, [230, 230, 230]);
        self.x += cell_w + GAP;
        self.used_w = self.used_w.max(self.x);
        self.row_h = self.row_h.max(cell_h);
        Ok(())
    }

    /// Writes the sheet being filled (cropped to what is used) and starts a new one.
    fn flush(&mut self) -> Result<(), Error> {
        if self.px.is_empty() {
            return Ok(());
        }
        let (w, h) = (self.used_w.max(GAP), (self.y + self.row_h + GAP).min(SHEET_MAX));
        let mut out = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            out.extend_from_slice(&self.px[3 * y * SHEET_MAX..3 * (y * SHEET_MAX + w)]);
        }
        self.count += 1;
        let name = format!("gt2-{}-sheet-{:02}.png", self.group, self.count);
        write_png(&self.dir.join(&name), w as u32, h as u32, png::ColorType::Rgb, &out)?;
        self.written.push(name);
        self.px = Vec::new();
        (self.x, self.y, self.row_h, self.used_w) = (GAP, GAP, 0, 0);
        Ok(())
    }
}

/// Exports the pictures `given` asks for (the command's options).
pub fn run(given: &[String]) -> Result<(), Error> {
    let a = args(given)?;
    let img = Image::open(&a.disc).map_err(|e| Error(format!("{}: {e}", a.disc.display())))?;
    let gt2 = Gt2Disc::open(&img)?;
    let pictures = Pictures::new(&gt2);
    let cat = pictures.catalog();
    let mut entries: Vec<&Entry> = cat
        .entries
        .iter()
        .filter(|e| a.group.as_deref().is_none_or(|g| g == e.group))
        .collect();
    entries.sort_by(|x, y| x.group.cmp(&y.group));
    let sheets_dir = a.out.join("sheets");
    std::fs::create_dir_all(&sheets_dir).map_err(|e| Error(format!("{}: {e}", sheets_dir.display())))?;
    let mut problems = cat.problems.clone();
    let mut index = String::from("id,source,group,width,height,bits,cluts,clut,loaded,notes,png\n");
    // group: (exported, open CLUT, failed)
    let mut counts: std::collections::BTreeMap<String, (usize, usize, usize)> = Default::default();
    let mut sheets: Option<Sheets> = None;
    for e in entries {
        if sheets.as_ref().is_none_or(|s| s.group != e.group) {
            if let Some(mut s) = sheets.take() {
                s.flush()?;
                println!("{}: {} sheets", s.group, s.written.len());
            }
            let d = a.out.join(&e.group);
            std::fs::create_dir_all(&d).map_err(|er| Error(format!("{}: {er}", d.display())))?;
            sheets = Some(Sheets::new(&sheets_dir, &e.group));
        }
        let c = counts.entry(e.group.clone()).or_default();
        let p = match pictures.picture(&e.id) {
            Ok(p) => p,
            Err(er) => {
                c.2 += 1;
                problems.push(format!("{}: {}", e.id, er.0));
                continue;
            }
        };
        let rel = format!("{}/{}", e.group, file_name(&e.id));
        write_png(&a.out.join(&rel), p.width, p.height, png::ColorType::Rgba, &p.rgba)?;
        if let Some(s) = sheets.as_mut() {
            s.add(&e.id, &p)?;
        }
        c.0 += 1;
        if e.clut.as_str() == "open" {
            c.1 += 1;
        }
        let _ = writeln!(
            index,
            "{},{},{},{},{},{},{},{},{},{},{}",
            csv(&e.id),
            csv(&e.source),
            csv(&e.group),
            p.width,
            p.height,
            e.bits,
            e.cluts,
            e.clut.as_str(),
            e.loaded.as_str(),
            csv(&e.notes),
            csv(&rel)
        );
    }
    if let Some(mut s) = sheets.take() {
        s.flush()?;
        println!("{}: {} sheets", s.group, s.written.len());
    }
    let w = |name: &str, text: &str| {
        let p = a.out.join(name);
        std::fs::write(&p, text).map_err(|e| Error(format!("{}: {e}", p.display())))
    };
    w("index.csv", &index)?;
    w("problems.txt", &problems.join("\n"))?;
    let mut summary = String::from("group | exported | clut open | failed\n");
    let mut total = (0, 0, 0);
    for (g, (n, o, f)) in &counts {
        let _ = writeln!(summary, "{g} | {n} | {o} | {f}");
        total = (total.0 + n, total.1 + o, total.2 + f);
    }
    let _ = writeln!(summary, "all | {} | {} | {}", total.0, total.1, total.2);
    print!("{summary}");
    println!("{} problems (problems.txt)", problems.len());
    w("summary.txt", &summary)
}

#[cfg(test)]
mod tests;
