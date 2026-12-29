//! What the renderer did that can cost time, for a caller's long-frame lines. Counters only, always on (relaxed
//! atomics, a few per draw): the renderer adds to them, a caller reads them after each present and logs the
//! change since the last one. Nothing a picture reads. The renderer's own work only: what a caller's draw costs
//! (its scene's view, its items) is the caller's to count.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// One counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    /// Render pipelines made (each a shader compile unless the driver's or the pipeline cache's copy is found).
    PipelineNew,
    /// Their time, ns.
    PipelineNs,
    /// Pipelines made ahead by the warm-up (counted in `PipelineNew` too).
    PipelineWarm,
    /// Materials made.
    MaterialNew,
    /// Render targets made or resized (textures the size of their target).
    TargetNew,
    /// Texture writes into an existing texture (`update_texture`), count and bytes.
    TextureWrite,
    TextureWriteBytes,
    /// The per-item uniform buffer grown (a new, bigger buffer), and its bytes.
    ItemBufferGrow,
    ItemBufferBytes,
    /// Per-item uniform bytes written to the queue (every draw call writes its items).
    ItemBytes,
    /// Mesh draw calls (`draw`: one per offscreen render and per picture with a look), their submits' time, ns.
    MeshDraw,
    SubmitNs,
    /// Time popping wgpu error scopes, ns (native wgpu answers at once: no GPU wait; counted to show it).
    ScopeNs,
    /// The picture passes after the meshes (bloom, CRT or box average, resolve), ns.
    PostNs,
    /// The upload guard's submit-and-wait (more than 64 MB written since the last submit), count and ns.
    UploadWait,
    UploadWaitNs,
}

const N: usize = Stat::UploadWaitNs as usize + 1;
static V: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

/// Adds `v` to `s`.
pub fn add(s: Stat, v: u64) {
    V[s as usize].fetch_add(v, Relaxed);
}

/// Adds the time since `t0` to `s` (ns).
pub fn since(s: Stat, t0: Instant) {
    add(s, u64::try_from(t0.elapsed().as_nanos()).unwrap_or(u64::MAX));
}

/// Every counter now, with the load counters ([`crate::load_stats`]) after them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    v: [u64; N],
    load: [u64; 8],
}

impl Counts {
    pub fn now() -> Counts {
        Counts {
            v: std::array::from_fn(|k| V[k].load(Relaxed)),
            load: crate::load_stats::now(),
        }
    }

    /// What changed from `earlier` to `self`.
    pub fn since(&self, earlier: &Counts) -> Counts {
        Counts {
            v: std::array::from_fn(|k| self.v[k].saturating_sub(earlier.v[k])),
            load: std::array::from_fn(|k| self.load[k].saturating_sub(earlier.load[k])),
        }
    }

    pub fn get(&self, s: Stat) -> u64 {
        self.v[s as usize]
    }

    /// Textures made (count, bytes, ns), from the load counters.
    pub fn textures(&self) -> (u64, u64, u64) {
        (self.load[1], self.load[2], self.load[0])
    }

    /// Meshes made (count, bytes, ns), from the load counters.
    pub fn meshes(&self) -> (u64, u64, u64) {
        (self.load[6], self.load[7], self.load[5])
    }
}

#[cfg(test)]
mod tests;
