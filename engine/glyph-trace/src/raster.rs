//! A small outline rasterizer (non-zero winding, 16 sub-scanlines per pixel, exact horizontal span coverage): the
//! font tools' specimens and match check, and glyph atlases drawn at run time; and cubic flattening.

/// A closed polygon in pixel coordinates (y down).
pub type Poly = Vec<(f64, f64)>;

/// Flattens a cubic from `p0` into `out` (excluding `p0`).
pub fn cubic(out: &mut Poly, p0: (f64, f64), a: (f64, f64), b: (f64, f64), p: (f64, f64)) {
    let len = ((a.0 - p0.0).hypot(a.1 - p0.1) + (b.0 - a.0).hypot(b.1 - a.1) + (p.0 - b.0).hypot(p.1 - b.1)).max(1.0);
    let n = (len / 0.25).ceil().clamp(4.0, 256.0) as usize;
    for k in 1..=n {
        let t = k as f64 / n as f64;
        let mt = 1.0 - t;
        let x = p0.0 * mt * mt * mt + 3.0 * a.0 * mt * mt * t + 3.0 * b.0 * mt * t * t + p.0 * t * t * t;
        let y = p0.1 * mt * mt * mt + 3.0 * a.1 * mt * mt * t + 3.0 * b.1 * mt * t * t + p.1 * t * t * t;
        out.push((x, y));
    }
}

/// Coverage 0..1 of a `w` x `h` pixel grid by `polys` (non-zero winding).
pub fn coverage(polys: &[Poly], w: usize, h: usize) -> Vec<f32> {
    const SUB: usize = 16;
    let mut cov = vec![0f32; w * h];
    let mut row = vec![0f64; w + 2];
    let mut xs: Vec<(f64, i32)> = Vec::new();
    for py in 0..h {
        row.iter_mut().for_each(|v| *v = 0.0);
        for s in 0..SUB {
            let y = py as f64 + (s as f64 + 0.5) / SUB as f64;
            xs.clear();
            for poly in polys {
                let n = poly.len();
                for i in 0..n {
                    let (x0, y0) = poly[i];
                    let (x1, y1) = poly[(i + 1) % n];
                    if (y0 <= y && y1 > y) || (y1 <= y && y0 > y) {
                        let t = (y - y0) / (y1 - y0);
                        xs.push((x0 + (x1 - x0) * t, if y1 > y0 { 1 } else { -1 }));
                    }
                }
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            for k in 0..xs.len() {
                let before = wind;
                wind += xs[k].1;
                if before == 0 && wind != 0 {
                    // span starts here; find where winding returns to 0
                    let a = xs[k].0;
                    let mut wn = wind;
                    let mut j = k + 1;
                    while j < xs.len() {
                        wn += xs[j].1;
                        if wn == 0 {
                            break;
                        }
                        j += 1;
                    }
                    let b = if j < xs.len() { xs[j].0 } else { w as f64 };
                    span(&mut row, a.max(0.0), b.min(w as f64), 1.0 / SUB as f64);
                }
            }
        }
        for x in 0..w {
            cov[py * w + x] = row[x].clamp(0.0, 1.0) as f32;
        }
    }
    cov
}

fn span(row: &mut [f64], a: f64, b: f64, k: f64) {
    if b <= a {
        return;
    }
    let ia = a.floor() as usize;
    let ib = b.floor() as usize;
    if ia == ib {
        if ia < row.len() {
            row[ia] += (b - a) * k;
        }
        return;
    }
    if ia < row.len() {
        row[ia] += (ia as f64 + 1.0 - a) * k;
    }
    for x in ia + 1..ib.min(row.len()) {
        row[x] += k;
    }
    if ib < row.len() {
        row[ib] += (b - ib as f64) * k;
    }
}

#[cfg(test)]
mod tests;
