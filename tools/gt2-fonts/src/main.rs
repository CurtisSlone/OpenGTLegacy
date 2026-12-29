//! gt2-fonts: GT2's fonts read from the player's disc and turned into OpenType (CFF) fonts: a
//! traced variant (smooth outlines of the ink) and a pixel variant (each ink texel a square) of each.
//!
//! ```text
//! gt2-fonts build  [--disc <GT2 .cue>] [--out <dir>]   # every font: .otf, specimen, comparison sheet, report
//! gt2-fonts sheets [--disc <GT2 .cue>] [--out <dir>]   # the source glyphs as GT2 has them, one PNG per font
//! ```
//!
//! The disc comes from `--disc` or `GT2_DISC`; output defaults to `~/.cache/gt-legacy/fonts`.

mod disc;
mod fonts;
mod make;
mod otf;
mod pipeline;
mod vram;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The tool's error: a message.
#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

struct Args {
    cmd: String,
    disc: PathBuf,
    out: PathBuf,
}

fn args() -> Result<Args, Error> {
    let mut it = std::env::args().skip(1);
    let cmd = it
        .next()
        .ok_or_else(|| Error("usage: gt2-fonts build|sheets [--disc <cue>] [--out <dir>]".into()))?;
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut a = Args {
        cmd,
        disc: std::env::var_os("GT2_DISC").map(PathBuf::from).unwrap_or_default(),
        out: home.join(".cache/gt-legacy/fonts"),
    };
    while let Some(k) = it.next() {
        let v = it.next().ok_or_else(|| Error(format!("{k}: no value")))?;
        match k.as_str() {
            "--disc" => a.disc = PathBuf::from(v),
            "--out" => a.out = PathBuf::from(v),
            _ => return Err(Error(format!("unknown option {k}"))),
        }
    }
    if a.disc.as_os_str().is_empty() {
        return Err(Error("no disc image: pass --disc <cue> or set GT2_DISC".into()));
    }
    Ok(a)
}

fn run() -> Result<(), Error> {
    let a = args()?;
    let src = disc::Sources::open(&a.disc)?;
    std::fs::create_dir_all(&a.out).map_err(|e| Error(format!("{}: {e}", a.out.display())))?;
    let made = make::all(&src)?;
    match a.cmd.as_str() {
        "build" => build(&made, &a.out),
        "sheets" => {
            for m in &made {
                sheet(m, &a.out)?;
            }
            Ok(())
        }
        c => Err(Error(format!("unknown command {c}"))),
    }
}

fn build(made: &[make::Made], out: &Path) -> Result<(), Error> {
    let mut report = String::new();
    let _ = writeln!(
        report,
        "family | file | glyphs | pairs (kern classes) | em (texels) | IoU mean | IoU worst | mean |ink - coverage| | \
         advance errors"
    );
    for m in made {
        for pixel in [false, true] {
            let r = pipeline::build(m, out, pixel)?;
            let line = format!(
                "{} | {}.otf | {} | {} ({} x {}) | {} | {:.3} | {:.3} ({}) | {:.3} | {}",
                r.family,
                r.stem,
                r.glyphs,
                r.pairs,
                r.kern_classes.0,
                r.kern_classes.1,
                r.em_texels,
                r.iou_mean,
                r.iou_min.0,
                r.iou_min.1,
                r.diff_mean,
                r.advance_errors
            );
            println!("{line}");
            let _ = writeln!(report, "{line}");
            if pixel {
                continue;
            }
            let mut map = format!(
                "# {} ({}.otf and -Pixel)\n# from {}\n# code point, GT2 code, what\n",
                r.family, r.stem, r.origin
            );
            for (u, code, label) in &r.map {
                let _ = writeln!(map, "U+{u:04X}\t0x{code:02X}\t{label}");
            }
            let p = out.join(format!("{}-map.txt", r.stem));
            std::fs::write(&p, map).map_err(|e| Error(format!("{}: {e}", p.display())))?;
        }
    }
    let p = out.join("report.txt");
    std::fs::write(&p, report).map_err(|e| Error(format!("{}: {e}", p.display())))
}

/// A font's glyphs as GT2 has them, in code order, three times enlarged.
fn sheet(m: &make::Made, out: &Path) -> Result<(), Error> {
    let pk = make::peaks(&m.vram, &m.font);
    let peak = |c: u16| pk.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or(1.0);
    let inks: Vec<make::Ink> = m.font.glyphs.iter().map(|g| make::ink(&m.vram, g, &peak)).collect();
    let cell_w = inks.iter().map(|i| i.w).max().unwrap_or(1) + 2;
    let cell_h = inks.iter().map(|i| i.h).max().unwrap_or(1) + 2;
    let cols = 16;
    let rows = inks.len().div_ceil(cols);
    let k = 3;
    let (w, h) = (cols * cell_w * k, rows * cell_h * k);
    let mut px = vec![40u8; w * h * 3];
    for (n, i) in inks.iter().enumerate() {
        let (cx, cy) = ((n % cols) * cell_w * k, (n / cols) * cell_h * k);
        for y in 0..i.h * k {
            for x in 0..i.w * k {
                let c = i.rgba[(y / k) * i.w + x / k];
                if c[3] != 0 {
                    let o = ((cy + k + y) * w + cx + k + x) * 3;
                    px[o..o + 3].copy_from_slice(&c[..3]);
                }
            }
        }
    }
    let p = out.join(format!("{}-source.png", m.font.stem));
    write_png(&p, w as u32, h as u32, png::ColorType::Rgb, &px)
}

pub fn write_png(path: &Path, w: u32, h: u32, ct: png::ColorType, data: &[u8]) -> Result<(), Error> {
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

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gt2-fonts: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
