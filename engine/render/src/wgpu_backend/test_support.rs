//! What the renderer's tests reach that the renderer itself does not offer.

use super::WgpuRenderer;

// (shared with the integration tests, where it names the crate from outside)
#[path = "../../tests/common/mod.rs"]
mod common;
pub(in crate::wgpu_backend) use common::check_options;

impl WgpuRenderer {
    /// The device and queue (the mip pass's and the screenshot's tests).
    pub(in crate::wgpu_backend) fn device_queue(&self) -> (&wgpu::Device, &wgpu::Queue) {
        (&self.gpu.device, &self.gpu.queue)
    }
}
