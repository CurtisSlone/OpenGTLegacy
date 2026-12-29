//! The CRT stage: the tube model of engine-crt as compute passes (`crt.wgsl`), the last stage of a picture
//! drawn with [`crate::PictureLook`]: signal (the picture averaged down to the beam's lines in linear light, the
//! PS1's clocks, the cable, gamma), beam (spot sweep, vertical spot), phosphor (mask, fast light, the persistent
//! tail per mask cell, kept across pictures while the output size stays), glass (glow, halation) and the display
//! mapping.
//!
//! The tube's size is the picture's output size (the window's, rounded up to whole halation cells); one profile
//! (PVM), one light slice per picture (60 Hz). engine-crt is the reference: the tables come from an engine-crt
//! `Tube` of the same size.

use engine_crt::phosphor::{Depth, VMAX};
use engine_crt::profile::{Cable, Profile};
use engine_crt::signal;
use engine_crt::tube::{Frame, Tube, color_matrix};

use crate::RenderError;

/// `P` of crt.wgsl.
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Params {
    in_w: u32,
    in_h: u32,
    in_stride: u32,
    nl: u32,
    ns: u32,
    ow: u32,
    oh: u32,
    cable: u32,
    step: f32,
    gamma: f32,
    inv_gamma: f32,
    contrast: f32,
    start: f32,
    div: f32,
    black: f32,
    line_mod: u32,
    x0c: f32,
    ppc: f32,
    y0l: f32,
    ppl: f32,
    sample_px: f32,
    spot: f32,
    bloom: f32,
    bloom_exp: f32,
    spot_k: f32,
    spot_h: f32,
    spot_shape: f32,
    spot_area: f32,
    base_y: f32,
    lp: f32,
    reach: f32,
    min_s: f32,
    dx: [f32; 4],
    dy: [f32; 4],
    rmax: u32,
    span: u32,
    cp: u32,
    cw: u32,
    ch: u32,
    windows: u32,
    tx: u32,
    ty: u32,
    off_cell: u32,
    off_rows: u32,
    off_crow: u32,
    off_taps: u32,
    n_luma: u32,
    n_chroma: u32,
    n_band: u32,
    curvature: f32,
    aspect: f32,
    q_n: f32,
    q_v0: f32,
    q_l: f32,
    ff: [f32; 4],
    dw: [f32; 4],
    exposure: f32,
    knee: f32,
    corner: f32,
    out_stride: u32,
    m0: [f32; 4],
    m1: [f32; 4],
    m2: [f32; 4],
    vmax: f32,
    off_glow: u32,
    glow_r: u32,
    pad0: u32,
    off_hal: u32,
    hal_r3: u32,
    pad1: u32,
    pad2: u32,
}

/// `Q` of crt.wgsl (one 256-byte slot per dispatch variant).
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct PassQ {
    win: u32,
    r: u32,
    g: f32,
    gain: f32,
    axis: u32,
    src: u32,
    dst: u32,
    h: f32,
}

const SLOT: u64 = 256;
/// Slots: 0 glow rows, 1 halation grid, 2 encode, 3 + i the grid's box passes; 20 = the plain slot.
const SLOT_PLAIN: u32 = 20;
const SLOTS: u64 = 21;
/// The glow's largest box radius drawn (6r + 1 taps per direction).
const GLOW_R_MAX: u32 = 8;
/// The halation grid's cell (pixels each way; crt.wgsl `G`): the tube's size is a multiple of it.
pub(crate) const HAL_GRID: u32 = 8;
/// The largest mask cell the phosphor pass keeps (pixels each way).
const CELL_MAX: u32 = 4;

/// The row pitch (words) of an RGBA8 buffer `w` pixels wide that a texture copy accepts (256-byte rows).
pub(crate) fn stride_for(w: u32) -> u32 {
    w.div_ceil(64).max(1) * 64
}

/// The tube's size for an output of `w` x `h`: rounded up to whole halation cells.
pub(crate) fn tube_size(w: u32, h: u32) -> (u32, u32) {
    (
        w.max(HAL_GRID).div_ceil(HAL_GRID) * HAL_GRID,
        h.max(HAL_GRID).div_ceil(HAL_GRID) * HAL_GRID,
    )
}

struct Pipes {
    layout: wgpu::BindGroupLayout,
    sample: wgpu::ComputePipeline,
    cable_rgb: wgpu::ComputePipeline,
    cable_svideo: wgpu::ComputePipeline,
    comp0: wgpu::ComputePipeline,
    comp1: wgpu::ComputePipeline,
    comp2: wgpu::ComputePipeline,
    norm: wgpu::ComputePipeline,
    hgather: wgpu::ComputePipeline,
    vgather: wgpu::ComputePipeline,
    phos: wgpu::ComputePipeline,
    glow_h: wgpu::ComputePipeline,
    hdown: wgpu::ComputePipeline,
    hbox: wgpu::ComputePipeline,
    encode: wgpu::ComputePipeline,
}

impl Pipes {
    fn new(device: &wgpu::Device) -> Result<Pipes, RenderError> {
        let storage = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("crt"),
            entries: &[
                storage(0),
                storage(1),
                storage(2),
                storage(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(size_of::<PassQ>() as u64),
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("crt"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("crt.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("crt.wgsl").into()),
        });
        let mk = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &module,
                entry_point: Some(entry),
                // every kernel writes its workgroup memory before reading it: no zero fill per workgroup
                compilation_options: wgpu::PipelineCompilationOptions {
                    zero_initialize_workgroup_memory: false,
                    ..Default::default()
                },
                cache: None,
            })
        };
        let p = Pipes {
            sample: mk("sample"),
            cable_rgb: mk("cable_rgb"),
            cable_svideo: mk("cable_svideo"),
            comp0: mk("comp0"),
            comp1: mk("comp1"),
            comp2: mk("comp2"),
            norm: mk("norm"),
            hgather: mk("hgather"),
            vgather: mk("vgather"),
            phos: mk("phos"),
            glow_h: mk("glow_h"),
            hdown: mk("hdown"),
            hbox: mk("hbox"),
            encode: mk("encode"),
            layout,
        };
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(RenderError::Gpu(format!("CRT pipelines: {e}")));
        }
        Ok(p)
    }
}

/// What depends on the output size: the CPU tube (constants), the static tables, the state, the light and output
/// buffers.
struct OutCfg {
    ow: u32,
    oh: u32,
    tube: Tube,
    stat: wgpu::Buffer,
    state: wgpu::Buffer,
    outl: wgpu::Buffer,
    dep: wgpu::Buffer,
    rgba: wgpu::Buffer,
    stride: u32,
    tile: (u32, u32),
    cells: (u32, u32, u32),
    offs: [u32; 4],
    taps: [u32; 3],
    glow_r: u32,
    hal_r: u32,
    off_hal: u32,
    low_base: u32,
    off_glow: u32,
}

/// What depends on the signal grid: lines x 3 x samples planes and the line profiles.
struct InCfg {
    nl: u32,
    ow: u32,
    a: wgpu::Buffer,
    b: wgpu::Buffer,
    l: wgpu::Buffer,
    e: wgpu::Buffer,
    prof: wgpu::Buffer,
}

/// Three zero-padded passes of the box `k` (odd length, centered) as one filter: the composite weights (taps -3b..3b,
/// b = half the box), then per distance x to the edge (0..3b) the exact weights of the truncated passes (crt.wgsl
/// `gw`, `hw`).
fn box3_tables(k: &[f64]) -> Vec<f32> {
    let b = k.len() / 2;
    let rr = 3 * b;
    let n = 4 * rr + 2;
    let pass = |v: &[f64]| -> Vec<f64> {
        (0..n)
            .map(|x| {
                let mut acc = 0.0;
                for (i, w) in k.iter().enumerate() {
                    let j = x as i64 + i as i64 - b as i64;
                    if j >= 0 && (j as usize) < n {
                        acc += w * v[j as usize];
                    }
                }
                acc
            })
            .collect()
    };
    let mut m = vec![vec![0.0f64; n]; n];
    for j in 0..n {
        let mut v = vec![0.0f64; n];
        v[j] = 1.0;
        let v = pass(&pass(&pass(&v)));
        for (x, row) in m.iter_mut().enumerate() {
            row[j] = v[x];
        }
    }
    let tap = |x: usize, d: i64| -> f32 {
        let j = x as i64 + d;
        if j < 0 || j >= n as i64 {
            0.0
        } else {
            m[x][j as usize] as f32
        }
    };
    let mut out = Vec::new();
    for d in -(rr as i64)..=rr as i64 {
        out.push(tap(2 * rr, d));
    }
    for x in 0..rr {
        for d in -(rr as i64)..=rr as i64 {
            out.push(tap(x, d));
        }
    }
    out
}

/// The three box radius of a blur of `sigma` px (engine-crt's `blur`).
fn box_radius(sigma: f32) -> u32 {
    ((((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as u32).max(1)
}

fn storage_buffer(device: &wgpu::Device, label: &str, words: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (words.max(4) * 4).next_multiple_of(16),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The input of one picture: an RGBA8 buffer (`stride` words a row) of `w` x `h` pixels, scanned as `lines` beam
/// lines. `sx`: buffer pixels per source pixel across (the PS1's clocks per pixel), `sy`: beam lines per 240p line (1 =
/// 240 lines, 2 = 480; engine-crt `Frame`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CrtInput<'a> {
    pub buffer: &'a wgpu::Buffer,
    pub w: u32,
    pub h: u32,
    pub stride: u32,
    pub lines: u32,
    pub sx: f64,
    pub sy: f64,
}

impl<'a> CrtInput<'a> {
    /// A render at `scale` x its lines (a look's picture): that many beam lines (fewer where the picture was
    /// clamped to the device's largest texture).
    pub fn picture(buffer: &'a wgpu::Buffer, w: u32, h: u32, stride: u32, scale: u32) -> CrtInput<'a> {
        let scale = scale.max(1);
        let pic = h as f64 / scale as f64;
        let n = (pic.round() as u32).max(1);
        CrtInput {
            buffer,
            w,
            h,
            stride,
            lines: n,
            sx: scale as f64,
            sy: n as f64 / pic,
        }
    }

    /// A whole screen of `w` x `h` (the window's size) scanned as `lines` beam lines: its rows averaged to
    /// the lines in linear light, its width spanning the standard line.
    pub fn screen(buffer: &'a wgpu::Buffer, w: u32, h: u32, stride: u32, lines: u32) -> CrtInput<'a> {
        let lines = lines.max(1);
        CrtInput {
            buffer,
            w,
            h,
            stride,
            lines,
            sx: h.max(1) as f64 / f64::from(crate::STANDARD_LINES),
            sy: f64::from(lines) / f64::from(crate::STANDARD_LINES),
        }
    }

    /// The engine-crt frame shape of the beam lines.
    fn frame(&self) -> Frame {
        Frame {
            w: self.w as usize,
            h: self.lines as usize,
            rgb: Vec::new(),
            sx: self.sx,
            sy: self.sy,
        }
    }
}

#[derive(Clone, PartialEq)]
struct BindKey {
    inp: wgpu::Buffer,
    out: (u32, u32),
    nl: u32,
}

/// One tube (one per picture target: its phosphor carries across that target's pictures).
pub(crate) struct CrtPass {
    profile: Profile,
    pipes: Option<Pipes>,
    out: Option<OutCfg>,
    inb: Option<InCfg>,
    params: Option<wgpu::Buffer>,
    qbuf: Option<wgpu::Buffer>,
    dummy: Option<wgpu::Buffer>,
    dummy2: Option<wgpu::Buffer>,
    binds: Option<(BindKey, Vec<wgpu::BindGroup>)>,
    /// Fields scanned since the tube was (re)built.
    pub fields: u64,
    nl: u32,
}

impl CrtPass {
    /// A tube with the PVM profile.
    pub fn new() -> CrtPass {
        CrtPass::of(Profile::pvm())
    }

    /// The same for a whole screen ([`Profile::screen`]).
    pub fn screen() -> CrtPass {
        CrtPass::of(Profile::pvm().screen())
    }

    fn of(profile: Profile) -> CrtPass {
        CrtPass {
            profile,
            pipes: None,
            out: None,
            inb: None,
            params: None,
            qbuf: None,
            dummy: None,
            dummy2: None,
            binds: None,
            fields: 0,
            nl: 0,
        }
    }

    fn ensure_out(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, ow: u32, oh: u32) -> Result<(), RenderError> {
        if self.out.as_ref().is_some_and(|o| o.ow == ow && o.oh == oh) {
            return Ok(());
        }
        let p = self.profile.clone();
        let tube = Tube::with_depth(p.clone(), ow as usize, oh as usize, 1, Depth::Log8);
        if tube.cells.cell_px as u32 > CELL_MAX {
            return Err(RenderError::Invalid(format!(
                "CRT {ow}x{oh}: mask cell {} px (the pass keeps at most {CELL_MAX})",
                tube.cells.cell_px
            )));
        }
        let (w, h) = (ow as usize, oh as usize);
        let (tx, ty) = tube.mask.tile(w, h);
        let mut words: Vec<u32> = Vec::new();
        for c in 0..3 {
            for y in 0..ty {
                for x in 0..tx {
                    words.push(tube.mask.t[c][y * w + x].to_bits());
                }
            }
        }
        let off_cell = words.len() as u32;
        words.extend(tube.cell_mask().iter().map(|v| v.to_bits()));
        let tt = tube.timing_tables(1);
        let off_rows = words.len() as u32;
        for rows in &tt.rows {
            for &(j, k) in rows {
                words.push((j as f32).to_bits());
                words.push(k.to_bits());
            }
        }
        let off_crow = words.len() as u32;
        for rows in &tt.crow {
            for &(j, k) in rows {
                words.push((j as f32).to_bits());
                words.push(k.to_bits());
            }
        }
        let off_taps = words.len() as u32;
        let taps = tube.signal_stage().taps();
        for t in taps {
            words.extend(t.iter().map(|v| v.to_bits()));
        }
        let tap_lens = [taps[0].len() as u32, taps[1].len() as u32, taps[2].len() as u32];
        let g = tube.geometry();
        let glow_r = box_radius(p.glow_radius * g.ppl as f32).min(GLOW_R_MAX);
        let cells = (2 * box_radius(p.halation_radius * oh as f32) + 1) as f32 / HAL_GRID as f32;
        let hal_r = ((cells - 1.0) / 2.0).floor().max(0.0) as u32;
        let hal_frac = (cells - (2 * hal_r + 1) as f32) / 2.0;
        let off_glow = words.len() as u32;
        let gbox = vec![1.0 / (2 * glow_r + 1) as f64; (2 * glow_r + 1) as usize];
        words.extend(box3_tables(&gbox).into_iter().map(|v| v.to_bits()));
        let mut hbox = vec![1.0f64; (2 * hal_r + 3) as usize];
        hbox[0] = hal_frac as f64;
        if let Some(l) = hbox.last_mut() {
            *l = hal_frac as f64;
        }
        let hsum: f64 = hbox.iter().sum();
        hbox.iter_mut().for_each(|v| *v /= hsum);
        let off_hal = words.len() as u32;
        words.extend(box3_tables(&hbox).into_iter().map(|v| v.to_bits()));
        let stat = storage_buffer(device, "crt tables", words.len() as u64);
        queue.write_buffer(&stat, 0, bytemuck::cast_slice(&words));
        let (cp, cw, ch) = (tube.cells.cell_px as u32, tube.cells.cw as u32, tube.cells.ch as u32);
        let state = storage_buffer(device, "crt phosphor state", (cw * ch) as u64);
        queue.write_buffer(&state, 0, &vec![0u8; (cw * ch * 4) as usize]);
        let plane = (ow * oh) as u64;
        let outl = storage_buffer(device, "crt light", 3 * plane);
        let half = 3 * (ow / HAL_GRID) as u64 * (oh / HAL_GRID) as u64;
        let low_base = (3 * plane) as u32;
        let dep = storage_buffer(device, "crt deposit", low_base as u64 + 2 * half);
        let stride = stride_for(ow);
        let rgba = storage_buffer(device, "crt output", stride as u64 * oh as u64);
        self.out = Some(OutCfg {
            ow,
            oh,
            tube,
            stat,
            state,
            outl,
            dep,
            rgba,
            stride,
            tile: (tx as u32, ty as u32),
            cells: (cp, cw, ch),
            offs: [off_cell, off_rows, off_crow, off_taps],
            taps: tap_lens,
            glow_r,
            hal_r,
            low_base,
            off_glow,
            off_hal,
        });
        self.fields = 0;
        self.binds = None;
        Ok(())
    }

    fn ensure_in(&mut self, device: &wgpu::Device, nl: u32, ow: u32) {
        if self.inb.as_ref().is_some_and(|i| i.nl >= nl && i.ow == ow) {
            return;
        }
        let ns = signal::samples_per_line() as u64;
        let n = nl.max(self.inb.as_ref().map_or(0, |i| i.nl)).max(240);
        let planes = n as u64 * 3 * ns;
        self.inb = Some(InCfg {
            nl: n,
            ow,
            a: storage_buffer(device, "crt signal", planes),
            b: storage_buffer(device, "crt composite", planes),
            l: storage_buffer(device, "crt beam current", planes),
            e: storage_buffer(device, "crt splat", planes),
            prof: storage_buffer(device, "crt line profiles", 3 * n as u64 * ow as u64),
        });
        self.binds = None;
    }

    /// Encodes one field of the tube from `inp` into an output of `ow` x `oh` (a multiple of [`HAL_GRID`] each
    /// way, [`tube_size`]). Returns the output: an RGBA8 buffer, its row pitch in words.
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        inp: CrtInput<'_>,
        ow: u32,
        oh: u32,
    ) -> Result<(&wgpu::Buffer, u32), RenderError> {
        self.prepare(device, queue, inp, ow, oh)?;
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("crt"),
                timestamp_writes: None,
            });
            let binds = &self.binds.as_ref().expect("bound in prepare").1;
            for (pl, bind, slot, n) in self.dispatches() {
                pass.set_pipeline(pl);
                pass.set_bind_group(0, &binds[bind], &[slot * SLOT as u32]);
                pass.dispatch_workgroups(n[0], n[1], n[2]);
            }
        }
        self.fields += 1;
        let o = self.out.as_ref().expect("built in prepare");
        Ok((&o.rgba, o.stride))
    }

    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        c: CrtInput<'_>,
        ow: u32,
        oh: u32,
    ) -> Result<(), RenderError> {
        if self.pipes.is_none() {
            self.pipes = Some(Pipes::new(device)?);
            self.params = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("crt params"),
                size: size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.qbuf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("crt pass slots"),
                size: SLOT * SLOTS,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.dummy = Some(storage_buffer(device, "crt unused", 4));
            self.dummy2 = Some(storage_buffer(device, "crt unused 2", 4));
        }
        self.ensure_out(device, queue, ow, oh)?;
        let (nl, frame) = (c.lines.max(1), c.frame());
        self.ensure_in(device, nl, ow);
        self.nl = nl;
        let p = &self.profile;
        let o = self.out.as_ref().expect("built above");
        let g = o.tube.geometry();
        let div = frame.clocks();
        let lp = frame.pitch();
        let active = c.w as f64 * div;
        let start = (signal::SCAN_CLOCKS - active) / 2.0;
        let base_y = (signal::SCAN_LINES - nl as f64 * lp) / 2.0 + 0.5 * lp;
        let spot_k = if p.spot_pitch >= 0.5 { lp as f32 } else { 1.0 };
        let smax = (p.spot + p.bloom * 1.5) * spot_k;
        let min_s = (0.6 / g.ppl) as f32;
        let reach = 3.5 * smax.max(min_s) as f64 * (if p.spot_shape < 2.0 { 2.0 } else { 1.0 });
        let sample_px = (signal::CLOCKS_PER_SAMPLE * g.ppc) as f32;
        let sgmax = (smax * p.spot_h * g.ppl as f32).max(0.6 * sample_px).max(0.5);
        let rmax = (3.0 * sgmax).ceil().min(31.0) as u32;
        let span = ((rmax + 1) as f32 / sample_px).ceil() as u32 + 1;
        // the field's first line since power-on (progressive: 263 lines per field), mod the 15-line color cycle
        let line_mod = ((self.fields * 263 + signal::VBLANK_LINES as u64) % 15) as u32;
        let m = color_matrix(&p.primaries);
        let cv = |c: usize| p.convergence[c];
        let (cp, cw, ch) = o.cells;
        let (q_n, q_v0, q_l) = o.tube.cells.curve();
        let ns = signal::samples_per_line() as u32;
        let dw = o.tube.timing_tables(1).dw;
        let params = Params {
            in_w: c.w,
            in_h: c.h,
            in_stride: c.stride,
            nl,
            ns,
            ow,
            oh,
            cable: match p.cable {
                Cable::Rgb => 0,
                Cable::SVideo => 1,
                Cable::Composite => 2,
            },
            step: (c.h as f64 / nl as f64) as f32,
            gamma: p.gamma,
            inv_gamma: 1.0 / p.gamma,
            contrast: p.contrast,
            start: start as f32,
            div: div as f32,
            black: p.black,
            line_mod,
            x0c: g.x0c as f32,
            ppc: g.ppc as f32,
            y0l: g.y0l as f32,
            ppl: g.ppl as f32,
            sample_px,
            spot: p.spot,
            bloom: p.bloom,
            bloom_exp: p.bloom_exp,
            spot_k,
            spot_h: p.spot_h,
            spot_shape: p.spot_shape,
            spot_area: g.spot_area,
            base_y: base_y as f32,
            lp: lp as f32,
            reach: reach as f32,
            min_s,
            dx: [
                cv(0).0 * g.ppl as f32,
                cv(1).0 * g.ppl as f32,
                cv(2).0 * g.ppl as f32,
                0.0,
            ],
            dy: [cv(0).1, cv(1).1, cv(2).1, 0.0],
            rmax,
            span,
            cp,
            cw,
            ch,
            windows: 1,
            tx: o.tile.0,
            ty: o.tile.1,
            off_cell: o.offs[0],
            off_rows: o.offs[1],
            off_crow: o.offs[2],
            off_taps: o.offs[3],
            n_luma: o.taps[0],
            n_chroma: o.taps[1],
            n_band: o.taps[2],
            curvature: p.curvature,
            aspect: ow as f32 / oh as f32,
            q_n,
            q_v0,
            q_l,
            ff: [p.decay[0].fast_frac, p.decay[1].fast_frac, p.decay[2].fast_frac, 0.0],
            dw: [dw[0], dw[1], dw[2], 0.0],
            exposure: p.exposure,
            knee: p.knee,
            corner: p.corner,
            out_stride: o.stride,
            m0: [m[0][0], m[0][1], m[0][2], 0.0],
            m1: [m[1][0], m[1][1], m[1][2], 0.0],
            m2: [m[2][0], m[2][1], m[2][2], 0.0],
            vmax: VMAX,
            off_glow: o.off_glow,
            glow_r: o.glow_r,
            pad0: 0,
            off_hal: o.off_hal,
            hal_r3: 3 * (o.hal_r + 1),
            pad1: 0,
            pad2: 0,
        };
        queue.write_buffer(
            self.params.as_ref().expect("made above"),
            0,
            bytemuck::bytes_of(&params),
        );
        let mut slots = vec![0u8; (SLOT * SLOTS) as usize];
        let mut put = |i: u32, q: PassQ| {
            let at = (i as u64 * SLOT) as usize;
            slots[at..at + size_of::<PassQ>()].copy_from_slice(bytemuck::bytes_of(&q));
        };
        // the glow's row pass into the deposit's planes, the halation grid A and B after them: A -> B -> A -> B
        // along rows, then B -> A -> B -> A along columns (result in A)
        let half = 3 * (ow / HAL_GRID) * (oh / HAL_GRID);
        let a = o.low_base;
        put(
            0,
            PassQ {
                r: o.glow_r,
                ..Default::default()
            },
        );
        put(
            1,
            PassQ {
                dst: a,
                ..Default::default()
            },
        );
        put(
            2,
            PassQ {
                g: p.glow,
                h: p.halation,
                gain: 1.0,
                src: a,
                ..Default::default()
            },
        );
        put(
            3,
            PassQ {
                axis: 0,
                src: a,
                dst: a + half,
                ..Default::default()
            },
        );
        put(
            4,
            PassQ {
                axis: 1,
                src: a + half,
                dst: a,
                ..Default::default()
            },
        );
        put(
            SLOT_PLAIN,
            PassQ {
                gain: 1.0,
                ..Default::default()
            },
        );
        queue.write_buffer(self.qbuf.as_ref().expect("made above"), 0, &slots);
        let key = BindKey {
            inp: c.buffer.clone(),
            out: (ow, oh),
            nl: self.inb.as_ref().expect("made above").nl,
        };
        if self.binds.as_ref().is_none_or(|(k, _)| *k != key) {
            let binds = self.make_binds(device, c.buffer);
            self.binds = Some((key, binds));
        }
        Ok(())
    }

    fn make_binds(&self, device: &wgpu::Device, inp: &wgpu::Buffer) -> Vec<wgpu::BindGroup> {
        let (Some(pipes), Some(o), Some(i), Some(d), Some(d2), Some(params), Some(qbuf)) = (
            self.pipes.as_ref(),
            self.out.as_ref(),
            self.inb.as_ref(),
            self.dummy.as_ref(),
            self.dummy2.as_ref(),
            self.params.as_ref(),
            self.qbuf.as_ref(),
        ) else {
            return Vec::new();
        };
        let mk = |b0: &wgpu::Buffer, b1: &wgpu::Buffer, b2: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("crt"),
                layout: &pipes.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: b0.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: b1.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: b2.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: o.stat.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: qbuf,
                            offset: 0,
                            size: wgpu::BufferSize::new(size_of::<PassQ>() as u64),
                        }),
                    },
                ],
            })
        };
        vec![
            mk(inp, &i.a, d),              // 0 sample
            mk(&i.a, &i.l, d),             // 1 rgb / svideo / comp0
            mk(&i.l, &i.b, d),             // 2 comp1
            mk(&i.b, &i.l, d),             // 3 comp2
            mk(&i.l, &i.e, d),             // 4 norm
            mk(&i.l, &i.e, &i.prof),       // 5 hgather
            mk(&i.prof, &o.dep, d),        // 6 vgather
            mk(&o.dep, &o.state, &o.outl), // 7 phos
            mk(&o.outl, &o.dep, d),        // 8 glow_h, hdown
            mk(&o.dep, &o.outl, &o.rgba),  // 9 encode
            mk(&o.dep, d, d2),             // 10 hbox
        ]
    }

    /// The dispatches of one field: (pipeline, bind group, uniform slot, workgroups).
    fn dispatches(&self) -> Vec<(&wgpu::ComputePipeline, usize, u32, [u32; 3])> {
        let (Some(pipes), Some(o)) = (self.pipes.as_ref(), self.out.as_ref()) else {
            return Vec::new();
        };
        let (nl, ns) = (self.nl, signal::samples_per_line() as u32);
        let (ow, oh) = (o.ow, o.oh);
        let sx = ns.div_ceil(64);
        let mut v = vec![(&pipes.sample, 0, SLOT_PLAIN, [sx, nl, 1])];
        match self.profile.cable {
            Cable::Rgb => v.push((&pipes.cable_rgb, 1, SLOT_PLAIN, [sx, nl, 1])),
            Cable::SVideo => v.push((&pipes.cable_svideo, 1, SLOT_PLAIN, [sx, nl, 1])),
            Cable::Composite => {
                v.push((&pipes.comp0, 1, SLOT_PLAIN, [sx, nl, 1]));
                v.push((&pipes.comp1, 2, SLOT_PLAIN, [sx, nl, 1]));
                v.push((&pipes.comp2, 3, SLOT_PLAIN, [sx, nl, 1]));
            }
        }
        v.push((&pipes.norm, 4, SLOT_PLAIN, [sx, nl * 3, 1]));
        v.push((&pipes.hgather, 5, SLOT_PLAIN, [ow.div_ceil(64), nl * 3, 1]));
        v.push((&pipes.vgather, 6, SLOT_PLAIN, [ow.div_ceil(8), oh.div_ceil(8), 3]));
        let (_, cw, ch) = o.cells;
        v.push((&pipes.phos, 7, SLOT_PLAIN, [cw.div_ceil(8), ch.div_ceil(8), 1]));
        let (lw, lh) = (ow / HAL_GRID, oh / HAL_GRID);
        v.push((&pipes.glow_h, 8, 0, [ow.div_ceil(64), oh, 3]));
        if self.profile.halation > 0.0 {
            v.push((&pipes.hdown, 8, 1, [lw.div_ceil(8), lh.div_ceil(8), 3]));
            v.push((&pipes.hbox, 10, 3, [lw.div_ceil(8), lh.div_ceil(8), 3]));
            v.push((&pipes.hbox, 10, 4, [lw.div_ceil(8), lh.div_ceil(8), 3]));
        }
        v.push((&pipes.encode, 9, 2, [ow.div_ceil(16), oh.div_ceil(16), 1]));
        v
    }
}
