//! Window screenshots: on a requested frame, the surface image the window presents is copied to a buffer just before
//! the present and read back as RGBA rows, the bytes as displayed (no other frame pays anything).
//!
//! The bytes are what the screen shows on both kinds of surface: a plain (not sRGB) surface sends its stored bytes
//! to the display as they are, and an sRGB surface stores the encoded bytes the display shows. So the read back only
//! reorders the channels (BGRA to RGBA), widens 10-bit channels to 8, and sets alpha to opaque.

use super::{WgpuRenderer, WindowSurface};
use crate::RenderError;

/// A window picture read back: width, height, RGBA rows.
pub type Shot = (u32, u32, Vec<u8>);

/// A window's screenshot request and its result.
#[derive(Default)]
pub(super) struct Capture {
    wanted: bool,
    taken: Option<Result<Shot, RenderError>>,
}

impl WindowSurface {
    /// Whether the surface's images can be copied out (made with `COPY_SRC`; DX12 and Vulkan offer it).
    pub fn can_capture(&self) -> bool {
        self.config.usage.contains(wgpu::TextureUsages::COPY_SRC)
    }

    /// Read back the next picture presented (see [`WindowSurface::take_capture`]).
    pub fn request_capture(&mut self) {
        self.capture.wanted = true;
    }

    /// The picture read back after [`WindowSurface::request_capture`], once a frame was presented (an error when
    /// the surface cannot be copied or its format is not one read here).
    pub fn take_capture(&mut self) -> Option<Result<Shot, RenderError>> {
        self.capture.taken.take()
    }
}

impl WgpuRenderer {
    /// Presents a window image, reading it back first when a screenshot was asked for.
    pub(super) fn present_surface(&mut self, ws: &mut WindowSurface, tex: wgpu::SurfaceTexture) {
        if std::mem::take(&mut ws.capture.wanted) {
            let shot = if ws.can_capture() {
                self.read_texture(&tex.texture)
            } else {
                Err(RenderError::Gpu(
                    "the window's surface cannot be copied (no COPY_SRC)".into(),
                ))
            };
            ws.capture.taken = Some(shot);
        }
        self.gpu.queue.present(tex);
    }

    /// A color texture (made with `COPY_SRC`) read back as RGBA rows, alpha opaque.
    pub(super) fn read_texture(&self, tex: &wgpu::Texture) -> Result<Shot, RenderError> {
        let (w, h, format) = (tex.width(), tex.height(), tex.format());
        if texel_bytes(format).is_none() {
            return Err(RenderError::Invalid(format!(
                "screenshot: surface format {format:?} is not read"
            )));
        }
        let rgba = self.read_back(tex, "screenshot", |data, stride| to_rgba(format, data, w, h, stride))?;
        rgba.map(|v| (w, h, v))
    }
}

/// Bytes per texel of the formats read back (4 for all of them), None for the rest.
fn texel_bytes(f: wgpu::TextureFormat) -> Option<u32> {
    use wgpu::TextureFormat as F;
    matches!(
        f,
        F::Rgba8Unorm | F::Rgba8UnormSrgb | F::Bgra8Unorm | F::Bgra8UnormSrgb | F::Rgb10a2Unorm
    )
    .then_some(4)
}

/// Rows of `format` texels, `stride` bytes apart, as RGBA bytes with alpha opaque.
fn to_rgba(format: wgpu::TextureFormat, data: &[u8], w: u32, h: u32, stride: usize) -> Result<Vec<u8>, RenderError> {
    use wgpu::TextureFormat as F;
    let row = w as usize * 4;
    let mut out = Vec::with_capacity(row * h as usize);
    for y in 0..h as usize {
        let src = data
            .get(y * stride..y * stride + row)
            .ok_or_else(|| RenderError::Gpu("screenshot: short read back".into()))?;
        for p in src.chunks_exact(4) {
            let px = match format {
                F::Rgba8Unorm | F::Rgba8UnormSrgb => [p[0], p[1], p[2]],
                F::Bgra8Unorm | F::Bgra8UnormSrgb => [p[2], p[1], p[0]],
                F::Rgb10a2Unorm => {
                    let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                    let c = |s: u32| (((v >> s) & 0x3FF) * 255 + 511) / 1023;
                    [c(0) as u8, c(10) as u8, c(20) as u8]
                }
                _ => {
                    return Err(RenderError::Invalid(format!(
                        "screenshot: surface format {format:?} is not read"
                    )));
                }
            };
            out.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "wgpu_shot/tests.rs"]
mod tests;
