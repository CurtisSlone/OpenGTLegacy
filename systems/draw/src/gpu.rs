//! The renderer's options from the environment: the one place the `GTL_*` render switches are named. The renderer
//! itself takes typed options ([`GpuOptions`]) and reads no environment; the game, the tools and the checks all
//! fill them here.
//!
//! * `GTL_RENDER_ADAPTER`: `auto`, `hardware`, `software`, or a part of an adapter's name;
//! * `GTL_RENDER_BACKEND`: `auto`, `vulkan`, `dx12`, `metal`, `gl`;
//! * `GTL_FRAME_LATENCY`: `1` to `3`, the frames a window's CPU side may run ahead of its GPU (a measuring aid, not
//!   a setting);
//! * `GTL_PIPELINE_WARM`: `off` makes each pipeline at first sight (a measuring aid, not a setting).
//!
//! Unset means the renderer's default.

use engine_render::{GpuOptions, OptionWords, RenderError};

/// The switches as the environment has them.
pub fn words() -> OptionWords {
    let var = |k: &str| std::env::var(k).ok();
    OptionWords {
        adapter: var("GTL_RENDER_ADAPTER"),
        backend: var("GTL_RENDER_BACKEND"),
        frame_latency: var("GTL_FRAME_LATENCY"),
        pipeline_warm: var("GTL_PIPELINE_WARM"),
    }
}

/// The options the environment asks for.
pub fn from_env() -> Result<GpuOptions, RenderError> {
    GpuOptions::from_words(&words())
}

/// The options for checks and tests ([`GpuOptions::for_checks`]): the environment's when `GTL_RENDER_ADAPTER` is
/// set, else the software adapter on its own API.
pub fn for_checks() -> Result<GpuOptions, RenderError> {
    GpuOptions::for_checks(&words())
}
