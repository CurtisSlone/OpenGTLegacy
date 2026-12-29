//! A piecewise-linear curve in f64, clamped to its end values (the real-unit form of GT2's table lookups).

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    /// (x, y), x ascending.
    pub points: Vec<(f64, f64)>,
}

impl Curve {
    pub fn new(mut points: Vec<(f64, f64)>) -> Curve {
        // GT2's tables are ascending; a repeated x keeps the first point (the lookup never interpolates across it)
        points.dedup_by(|b, a| b.0 <= a.0);
        Curve { points }
    }

    pub fn at(&self, x: f64) -> f64 {
        let p = &self.points;
        match p.len() {
            0 => 0.0,
            1 => p[0].1,
            n => {
                if x <= p[0].0 {
                    return p[0].1;
                }
                if x >= p[n - 1].0 {
                    return p[n - 1].1;
                }
                let i = p.partition_point(|q| q.0 <= x).max(1);
                let (a, b) = (p[i - 1], p[i]);
                a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
            }
        }
    }

    /// The x of the largest y (first maximum).
    pub fn argmax(&self) -> f64 {
        let mut best = (0.0, f64::MIN);
        for &(x, y) in &self.points {
            if y > best.1 {
                best = (x, y);
            }
        }
        best.0
    }
}

#[cfg(test)]
mod tests;
