//! The passes around the mesh draw: a picture with its look (bloom, flare, dither, the CRT or a box average) and
//! the screen CRT, with the switches that turn the tube on and off.

use super::device::{Scopes, say_error};
use super::draw::Hooks;
use super::{WgpuRenderer, post, screen};
use crate::frame_stats::{self, Stat};
use crate::scene::{Frame, TargetId};
use crate::{Quality, RenderError, Renderer};

impl WgpuRenderer {
    /// Turns the screen CRT on (`Some(lines)`: every window frame, and [`WgpuRenderer::crt_target`], goes through
    /// one tube scanned as `lines` beam lines) or off (None, the default). While it is on, a picture drawn with a
    /// look leaves out its own CRT stage (the screen's tube applies it once, over the whole screen). The lines may
    /// change from frame to frame (240 for one screen, 480 for another): the tube and its phosphor stay.
    pub fn set_screen_crt(&mut self, lines: Option<u32>) {
        match (lines, self.screen.as_mut()) {
            (None, _) => self.screen = None,
            (Some(n), Some(s)) => s.lines = n.max(1),
            (Some(n), None) => self.screen = Some(screen::ScreenCrt::new(n.max(1))),
        }
    }

    /// Every CRT on or off (a player's setting): off, the screen's and each look's, so a picture is averaged down
    /// plain.
    pub fn set_crt(&mut self, on: bool) {
        self.crt_off = !on;
    }

    /// How much of a race's picture is drawn from now on; a level without the tube leaves it out whatever
    /// [`WgpuRenderer::set_crt`] says.
    pub fn set_quality(&mut self, q: Quality) {
        self.quality = q;
    }

    /// No tube: the player's setting, or the level's.
    pub(super) fn no_crt(&self) -> bool {
        self.crt_off || !self.quality.tube()
    }

    /// Whether the screen CRT runs: turned on, the device runs the tube's compute passes, and it never failed here.
    pub fn screen_crt_active(&self) -> bool {
        self.screen.is_some() && !self.no_crt() && !self.crt_failed && self.has_compute()
    }

    /// Runs the screen CRT's tube over `target` in place (a headless run's frame, drawn whole into the target).
    /// Ok(false): not run (the screen CRT is off, the device has no tube, or the tube failed: said once).
    pub fn crt_target(&mut self, target: TargetId) -> Result<bool, RenderError> {
        if !self.screen_crt_active() {
            return Ok(false);
        }
        let t = self.target(target)?;
        let (color, w, h) = (t.color.clone(), t.width, t.height);
        self.screen_tube(&color, w, h, None)
    }

    /// The screen's tube over `color` (`w` x `h`) in place, then its copy into `out` when given. Ok(false): the
    /// tube failed on this device (said once; the screen is drawn without it from then on).
    pub(super) fn screen_tube(
        &mut self,
        color: &wgpu::Texture,
        w: u32,
        h: u32,
        out: Option<(&wgpu::TextureView, wgpu::TextureFormat)>,
    ) -> Result<bool, RenderError> {
        let Some(sc) = self.screen.as_mut() else {
            return Ok(false);
        };
        let (d, q) = (&self.gpu.device, &self.gpu.queue);
        let scopes = Scopes::push(d);
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("screen crt"),
        });
        let mut r = sc.encode(d, q, &mut enc, color, w, h);
        if let (Ok(()), Some((view, format))) = (&r, out) {
            r = sc.copy_out(d, &mut enc, view, format);
        }
        if r.is_ok() {
            q.submit([enc.finish()]);
        }
        match scopes.pop_with(r) {
            None => Ok(true),
            Some(e) => {
                self.crt_refused(&e);
                Ok(false)
            }
        }
    }

    /// The tube refused on this device: said once, then drawn without it for the rest of the session.
    fn crt_refused(&mut self, e: &str) {
        say_error(&format!(
            "the CRT pass failed on this device, drawn without it from now on: {e}"
        ));
        self.crt_failed = true;
    }

    /// Whether the device runs the CRT's compute passes (storage buffers and workgroups of 256 in compute). Not on a
    /// software adapter: lavapipe (Mesa 26 / LLVM 22 on WSL) aborts compiling a compute shader with a per-invocation
    /// load (`Cannot select MGATHER`), so headless runs there take the box average.
    pub(super) fn has_compute(&self) -> bool {
        if self.info().software {
            return false;
        }
        let l = self.gpu.device.limits();
        l.max_compute_invocations_per_workgroup >= 256
            && l.max_storage_buffers_per_shader_stage >= 4
            && l.max_compute_workgroup_storage_size >= 4096
    }

    pub(super) fn look_draw(
        &mut self,
        target: TargetId,
        frame: &Frame<'_>,
        look: &crate::PictureLook,
    ) -> Result<(), RenderError> {
        let t = self.target(target)?;
        let (w, h) = (t.width, t.height);
        let (color, color_view) = (t.color.clone(), t.color_view.clone());
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        let (iw, ih) = post::internal_size(w, h, look.lines, look.scale, max);
        let key = (iw, ih, w, h);
        if self.post.is_none() {
            let p = self.scoped("picture passes", |s| post::Post::new(&s.gpu.device))?;
            self.post = Some(p);
        }
        if self.looks.get(&target.0).is_none_or(|r| r.key != key) {
            let r = self.scoped("picture targets", |s| {
                post::LookRes::new(&s.gpu.device, &s.gpu.queue, key)
            })?;
            self.looks.insert(target.0, r);
        }
        let (Some(pp), Some(res)) = (self.post.as_ref(), self.looks.get(&target.0)) else {
            return Err(RenderError::Gpu("picture passes missing".into()));
        };
        let u = post::PostU::new(&frame.camera, iw, ih, look, (w, h));
        self.gpu.queue.write_buffer(&pp.ubuf, 0, bytemuck::bytes_of(&u));
        let inner = pp.group(&self.gpu.device, None, None, None, None);
        let hooks = Hooks {
            background: look.horizon.map(|_| (pp.horizon.clone(), inner.clone())),
            after_backdrop: look.sky.map(|_| (pp.sky.clone(), inner)),
            lamps: look.lamps,
        };
        let (hdr, depth) = (res.hdr.clone(), res.depth.clone());
        self.update_cube(frame)?;
        self.draw(&hdr, &depth, post::HDR, iw, ih, frame, Some(&hooks))?;
        // with the screen CRT on, the screen's tube scans the whole screen (this picture in it) once
        let mut crt = look.crt && self.screen.is_none() && !self.no_crt() && !self.crt_failed && self.has_compute();
        loop {
            let (Some(pp), Some(res)) = (self.post.as_ref(), self.looks.get_mut(&target.0)) else {
                return Err(RenderError::Gpu("picture passes missing".into()));
            };
            let (d, q) = (&self.gpu.device, &self.gpu.queue);
            let scopes = Scopes::push(d);
            let t_post = std::time::Instant::now();
            let r = post::finish(d, q, pp, res, look, &color, &color_view, crt);
            frame_stats::since(Stat::PostNs, t_post);
            let t_pop = std::time::Instant::now();
            let err = scopes.pop_with(r);
            frame_stats::since(Stat::ScopeNs, t_pop);
            match err {
                None => break,
                // the tube refused on this device: said once, then the box average for the rest of the session
                Some(e) if crt => {
                    self.crt_refused(&e);
                    crt = false;
                }
                Some(e) => return Err(RenderError::Gpu(format!("picture passes: {e}"))),
            }
        }
        self.take_stray()
    }
}
