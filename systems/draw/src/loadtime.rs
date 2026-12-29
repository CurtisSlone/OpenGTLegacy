//! Load-phase timing (LOOKLOD measurement only): with `GTL_LOAD_TIMES` set, each [`Phase::done`] writes one line to
//! stderr: the phase's wall time, the OVol reads it made (positional reads and bytes, whole-file index reads, files
//! opened, counted on the phase's own thread) and the renderer work in it (textures, mip chains, meshes; the
//! renderer's counters are the process's). Nothing changes without the variable.

use std::time::Instant;

/// Whether load times are logged (`GTL_LOAD_TIMES` set and not `0`).
pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("GTL_LOAD_TIMES").is_ok_and(|v| v != "0" && !v.is_empty()))
}

/// A phase started: the clock and the counters at its start.
pub struct Phase {
    t0: Instant,
    io: [u64; 5],
    gpu: [u64; 8],
}

impl Phase {
    pub fn start() -> Phase {
        Phase {
            t0: Instant::now(),
            io: ovol::io::stats::now(),
            gpu: engine_render::load_stats::now(),
        }
    }

    /// Logs `name` with what happened since [`Phase::start`]; returns the milliseconds.
    pub fn done(&self, name: &str) -> f64 {
        let ms = self.t0.elapsed().as_secs_f64() * 1e3;
        if enabled() {
            let io = ovol::io::stats::now();
            let g = engine_render::load_stats::now();
            let d = |a: u64, b: u64| a.saturating_sub(b);
            eprintln!(
                "load-time: {name}: {ms:.1} ms | ovol reads {} ({:.2} MB), index reads {} ({:.2} MB), opens {} | \
                 textures {} ({:.2} MB) {:.1} ms, of it mips {} {:.1} ms | meshes {} ({:.2} MB) {:.1} ms",
                d(io[0], self.io[0]),
                d(io[1], self.io[1]) as f64 / 1e6,
                d(io[2], self.io[2]),
                d(io[3], self.io[3]) as f64 / 1e6,
                d(io[4], self.io[4]),
                d(g[1], self.gpu[1]),
                d(g[2], self.gpu[2]) as f64 / 1e6,
                d(g[0], self.gpu[0]) as f64 / 1e6,
                d(g[4], self.gpu[4]),
                d(g[3], self.gpu[3]) as f64 / 1e6,
                d(g[6], self.gpu[6]),
                d(g[7], self.gpu[7]) as f64 / 1e6,
                d(g[5], self.gpu[5]) as f64 / 1e6,
            );
        }
        ms
    }
}
