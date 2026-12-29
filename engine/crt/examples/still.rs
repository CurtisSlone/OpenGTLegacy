//! A picture through the CRT on the CPU, as the window shows it (engine-render's screen CRT, which needs a graphics card):
//!
//! ```text
//! cargo run --release -p engine-crt --example still -- IN.png OUT.png [LINES] [KNOB=VALUE]...
//! ```
//!
//! LINES: the beam's lines, 480 (the menus; 240 in a race). The knobs are [`engine_crt::profile::Profile::set`]'s.

use engine_crt::profile::Profile;
use engine_crt::supersample::{Average, average_rows};
use engine_crt::tube::{Frame, Tube};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, rest @ ..] = args.as_slice() else { return Err("still IN.png OUT.png [LINES] [KNOB=VALUE]...".into()) };
    let mut p = Profile::pvm().screen();
    let mut lines = 480usize;
    for a in rest {
        match a.split_once('=') {
            Some((k, v)) => p.set(k, v)?,
            None => lines = a.parse().map_err(|_| format!("{a:?}: LINES or KNOB=VALUE"))?,
        }
    }
    let file = std::fs::File::open(from).map_err(|e| format!("{from}: {e}"))?;
    let mut d = png::Decoder::new(std::io::BufReader::new(file));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| format!("{from}: {e}"))?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("too large")?];
    let i = r.next_frame(&mut buf).map_err(|e| format!("{from}: {e}"))?;
    let (w, h, n) = (i.width as usize, i.height as usize, i.color_type.samples());
    if n < 3 {
        return Err(format!("{from}: not a color picture"));
    }
    let rgb: Vec<u8> = buf[..w * h * n].chunks_exact(n).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let lines = lines.min(h);
    let rgb = average_rows(&rgb, w, h, lines, Average::Linear, p.gamma);
    let f = Frame { w, h: lines, rgb, sx: h as f64 / 240.0, sy: lines as f64 / 240.0 };
    // (the tube is rounded up to whole cells; the screen takes its top left)
    let (tw, th) = (w.next_multiple_of(8), h.next_multiple_of(8));
    let mut t = Tube::new(p, tw, th, 2);
    let light = t.still(&f);
    let out = t.encode(&light);
    let rows: Vec<u8> = out.chunks_exact(tw * 3).take(h).flat_map(|r| r[..w * 3].to_vec()).collect();
    let file = std::fs::File::create(to).map_err(|e| format!("{to}: {e}"))?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let mut wr = e.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&rows).map_err(|e| e.to_string())
}
