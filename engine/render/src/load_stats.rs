//! Load counters (a caller logs them per load phase): time in `create_texture` (with its CPU
//! mip chains apart), in `create_mesh`, counts and bytes. Always counted (relaxed).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub static TEX_NS: AtomicU64 = AtomicU64::new(0);
pub static TEX_N: AtomicU64 = AtomicU64::new(0);
pub static TEX_BYTES: AtomicU64 = AtomicU64::new(0);
pub static MIP_NS: AtomicU64 = AtomicU64::new(0);
pub static MIP_N: AtomicU64 = AtomicU64::new(0);
pub static MESH_NS: AtomicU64 = AtomicU64::new(0);
pub static MESH_N: AtomicU64 = AtomicU64::new(0);
pub static MESH_BYTES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn add(c: &AtomicU64, v: u64) {
    c.fetch_add(v, Relaxed);
}

/// (texture ns, textures, texture bytes, mip ns, mip chains, mesh ns, meshes, mesh bytes) now.
pub fn now() -> [u64; 8] {
    [
        &TEX_NS,
        &TEX_N,
        &TEX_BYTES,
        &MIP_NS,
        &MIP_N,
        &MESH_NS,
        &MESH_N,
        &MESH_BYTES,
    ]
    .map(|c| c.load(Relaxed))
}
