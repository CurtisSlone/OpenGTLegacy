//! The options the renderer's own tests draw with: the environment's switches, read here because the renderer
//! itself reads none (also included by the unit tests, `src/wgpu_backend/test_support.rs`).

use engine_render::{AdapterChoice, GpuOptions, OptionWords};

/// `GTL_RENDER_ADAPTER` and `GTL_RENDER_BACKEND` as set.
fn words() -> OptionWords {
    OptionWords {
        adapter: std::env::var("GTL_RENDER_ADAPTER").ok(),
        backend: std::env::var("GTL_RENDER_BACKEND").ok(),
        ..OptionWords::default()
    }
}

/// The software adapter on its own API (`GpuOptions::for_checks`), unless `GTL_RENDER_ADAPTER` names another.
pub fn check_options() -> GpuOptions {
    GpuOptions::for_checks(&words()).unwrap_or(GpuOptions {
        adapter: AdapterChoice::Software,
        ..GpuOptions::default()
    })
}
