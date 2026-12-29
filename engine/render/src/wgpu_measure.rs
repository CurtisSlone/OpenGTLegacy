//! How fast this machine draws each quality level: a fixed built-in scene, about as much work as a
//! race's picture, drawn offscreen at the window's size with the passes the level has. It needs no content and no
//! timestamp queries: two pictures are given to the card at a time, and a picture's time is from the end of the one before
//! to its own, so the display's refresh plays no part and the card has no pause between them. The cheapest level is first
//! and the first one that is too slow is the last drawn, so a slow machine never draws the dear ones. A card that was idle
//! is slow until its clock is up: a level is too slow only when its times no longer fall ([`judge`]).

use std::time::{Duration, Instant};

use super::WgpuRenderer;
use crate::probe::{LiveCube, ReflectionEnv, SkyProbe};
use crate::scene::{
    AlphaMode, BlendMode, Camera, DrawItem, Frame, Image, Light, MaterialDesc, MaterialId, MeshData, Range, TargetId,
    Vertex,
};
use crate::{PictureLook, Quality, RenderError, Renderer, SkyGlow};

/// A level's time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub level: Quality,
    /// A picture's, ms, at the end.
    pub ms: f64,
    /// And at first: more, when the card's clock went up meanwhile.
    pub first_ms: f64,
}

/// What was measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// Each level drawn, the cheapest first.
    pub times: Vec<Timed>,
    /// Making the scene and the pipelines, ms (the game's first pictures need most of those anyway).
    pub prepared_ms: f64,
    /// Drawing the levels, ms.
    pub drawn_ms: f64,
}

/// A level is drawn for this long, ms, at least [`LEAST`] pictures.
const LEVEL: f64 = 350.0;
const LEAST: usize = 3;
const MOST: usize = 120;
/// All levels together; none is begun after it, and the one going on ends.
const ALL: Duration = Duration::from_millis(1600);
/// What a hardware adapter gets more than [`ALL`] and [`LEVEL`], all levels together, to get up to its clock, ms.
const WAKE: f64 = 1000.0;
/// The pictures of this long, ms, tell the time at one moment.
const MOMENT: f64 = 250.0;
/// One picture is waited for this long.
const ONE: Duration = Duration::from_millis(1000);

/// The scene's size: blocks of ground along the road, things beside it, cars.
const GROUND: i32 = 24;
const THINGS: usize = 420;
const CARS: usize = 6;
const PUFFS: usize = 40;

impl WgpuRenderer {
    /// Times the levels at `width` x `height`, until one takes more than `enough` ms. The renderer is as before
    /// afterwards, also after an error.
    pub fn measure(&mut self, width: u32, height: u32, enough: f64) -> Result<Measured, RenderError> {
        let (mark, targets) = (self.resource_mark(), self.targets.len());
        let (quality, lines) = (self.quality, self.screen.as_ref().map(|s| s.lines));
        if lines.is_some() {
            self.set_screen_crt(Some(crate::STANDARD_LINES));
        }
        let got = self.measured(width, height, enough);
        self.quality = quality;
        if lines.is_some() {
            self.set_screen_crt(lines);
        }
        for t in targets..self.targets.len() {
            self.looks.remove(&(t as u32));
        }
        self.targets.truncate(targets);
        self.cubes.clear();
        let cleared = self.clear_resources_to(mark);
        let got = got?;
        cleared?;
        Ok(got)
    }

    fn measured(&mut self, width: u32, height: u32, enough: f64) -> Result<Measured, RenderError> {
        let t0 = Instant::now();
        let scene = TestScene::new(self)?;
        // every pipeline once, on a small target: their making is no picture's time
        let small = self.create_target(64, 64)?;
        for q in Quality::ALL {
            self.quality = q;
            scene.draw(self, small, 0)?;
        }
        self.drawn_by(Instant::now() + 4 * ONE)?;
        let target = self.create_target(width, height)?;
        let prepared_ms = ms(t0.elapsed());
        let (start, mut times) = (Instant::now(), Vec::new());
        let mut wake = if self.gpu.info.software { 0.0 } else { WAKE };
        let end = start + ALL + Duration::from_secs_f64(wake / 1e3);
        for q in Quality::ALL {
            if ms(start.elapsed()) >= ms(end - start) - wake {
                break;
            }
            self.quality = q;
            // (the first picture makes the level's textures)
            scene.draw(self, target, 0)?;
            if !self.drawn_by(Instant::now() + ONE)? {
                times.push(Timed { level: q, ms: ms(ONE), first_ms: ms(ONE) });
                break;
            }
            // (the clock starts when the first of the two is done: until then the card had both to do)
            let first = self.given(&scene, target, 1)?;
            let mut before = self.given(&scene, target, 2)?;
            self.done_by(Some(first), Instant::now() + ONE)?;
            let (mut last, mut each) = (Instant::now(), Vec::new());
            loop {
                let next = self.given(&scene, target, each.len() + 3)?;
                let done = self.done_by(Some(before), last + ONE)?;
                before = next;
                let now = Instant::now();
                each.push(ms(now - last));
                last = now;
                if !done || now >= end || judge(&each, enough, wake) {
                    break;
                }
            }
            // (the one still going on is not the next level's)
            let all_done = self.drawn_by(Instant::now() + ONE)?;
            wake = (wake - (each.iter().sum::<f64>() - LEVEL).max(0.0)).max(0.0);
            let t = Timed { level: q, ms: at_end(&each), first_ms: middle(&each[..each.len().min(LEAST)]) };
            times.push(t);
            if t.ms > enough || !all_done {
                break;
            }
        }
        let drawn_ms = ms(start.elapsed());
        // (the tube's phosphor holds nothing of the scene when the game's first picture comes)
        self.quality = Quality::High;
        let dark = Frame { items: &[], env: None, clear: [0.0, 0.0, 0.0, 1.0], ..scene.frame(0) };
        self.render(target, &dark)?;
        for _ in 0..3 {
            self.crt_target(target)?;
        }
        Ok(Measured { times, prepared_ms, drawn_ms })
    }

    /// Gives the card the scene's `n`th picture. Its place in the card's queue.
    fn given(&mut self, scene: &TestScene, target: TargetId, n: usize) -> Result<wgpu::SubmissionIndex, RenderError> {
        scene.draw(self, target, n)?;
        Ok(self.gpu.queue.submit([]))
    }

    /// Waits until the card is done with all it was given. False: not by `end`.
    fn drawn_by(&self, end: Instant) -> Result<bool, RenderError> {
        self.done_by(None, end)
    }

    /// Waits until the card is done with what it was given up to `what` (None: all). False: not by `end`.
    fn done_by(&self, what: Option<wgpu::SubmissionIndex>, end: Instant) -> Result<bool, RenderError> {
        loop {
            if self.gpu.is_lost() {
                return Err(RenderError::Gpu("device lost".into()));
            }
            let left = end.saturating_duration_since(Instant::now());
            match self.gpu.device.poll(wgpu::PollType::Wait { submission_index: what.clone(), timeout: Some(left) }) {
                Ok(_) => return Ok(true),
                // (a driver may end a wait early)
                Err(wgpu::PollError::Timeout) if Instant::now() < end => {}
                Err(wgpu::PollError::Timeout) => return Ok(false),
                Err(e) => return Err(RenderError::Gpu(format!("device poll: {e}"))),
            }
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn middle(each: &[f64]) -> f64 {
    let mut each = each.to_vec();
    each.sort_by(f64::total_cmp);
    each.get(each.len() / 2).copied().unwrap_or(0.0)
}

/// How many of `each`'s last pictures make a [`MOMENT`], at least [`LEAST`].
fn moment(each: &[f64]) -> usize {
    let mut sum = 0.0;
    let mut n = 0;
    while n < each.len() && (sum < MOMENT || n < LEAST) {
        n += 1;
        sum += each[each.len() - n];
    }
    n
}

/// A picture's time at the end of `each`.
fn at_end(each: &[f64]) -> f64 {
    middle(&each[each.len() - moment(each)..])
}

/// Whether a level with the pictures `each` (ms) so far was drawn for long enough. Too slow for `enough`, it has up to
/// `wake` ms more: until it is fast enough, or until its times fell and no longer do. (Times that never fell may be a card
/// that still sleeps, so those take all of it.)
fn judge(each: &[f64], enough: f64, wake: f64) -> bool {
    let sum: f64 = each.iter().sum();
    if each.len() < LEAST || (sum < LEVEL && each.len() < MOST) {
        return false;
    }
    let now = at_end(each);
    if now <= enough || sum >= LEVEL + wake {
        return true;
    }
    let before = &each[..each.len() - moment(each)];
    let fell = now < 0.9 * middle(&each[..LEAST]);
    fell && before.len() > LEAST && now > 0.95 * at_end(before)
}

/// The fixed scene: a street between blocks, trees, cars in a coat and smoke.
struct TestScene {
    items: Vec<DrawItem>,
    sky: SkyProbe,
}

/// The same numbers on every machine.
struct Dice(u32);

impl Dice {
    /// 0 to 1.
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    fn of(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.roll()
    }
}

fn noise(d: &mut Dice, size: u32, color: [f32; 3], holes: bool) -> Image {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for _ in 0..size * size {
        let k = d.of(0.5, 1.0);
        rgba.extend(color.map(|c| (c * k * 255.0) as u8));
        rgba.push(if holes && d.roll() < 0.4 { 0 } else { 255 });
    }
    Image { width: size, height: size, rgba }
}

fn at(x: f32, y: f32, z: f32) -> crate::Mat4 {
    let mut m = crate::mat4_identity();
    m[3] = [x, y, z, 1.0];
    m
}

/// A sheet of `n` x `n` squares over `o` + s `a` + t `b`.
fn sheet(m: &mut MeshData, n: u32, o: [f32; 3], a: [f32; 3], b: [f32; 3], tiles: f32) {
    let first = m.vertices.len() as u32;
    let normal = crate::math::normalize([
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]);
    for j in 0..=n {
        for i in 0..=n {
            let (s, t) = (i as f32 / n as f32, j as f32 / n as f32);
            m.vertices.push(Vertex {
                position: std::array::from_fn(|k| o[k] + a[k] * s + b[k] * t),
                normal,
                uv: [s * tiles, t * tiles],
                color: [255; 4],
            });
        }
    }
    for j in 0..n {
        for i in 0..n {
            let k = first + j * (n + 1) + i;
            m.indices.extend([k, k + 1, k + n + 2, k, k + n + 2, k + n + 1]);
        }
    }
}

/// A box of sheets from `lo` to `hi`.
fn block(n: u32, lo: [f32; 3], hi: [f32; 3], tiles: f32) -> MeshData {
    let mut m = MeshData { vertices: vec![], indices: vec![], ranges: vec![] };
    let d: [f32; 3] = std::array::from_fn(|k| hi[k] - lo[k]);
    let (x, y, z) = ([d[0], 0.0, 0.0], [0.0, d[1], 0.0], [0.0, 0.0, d[2]]);
    let neg = |v: [f32; 3]| v.map(|c| -c);
    sheet(&mut m, n, lo, z, y, tiles);
    sheet(&mut m, n, lo, y, x, tiles);
    sheet(&mut m, n, hi, neg(y), neg(z), tiles);
    sheet(&mut m, n, hi, neg(x), neg(y), tiles);
    sheet(&mut m, n, [lo[0], hi[1], lo[2]], z, x, tiles);
    m
}

fn all_of(mut m: MeshData, material: MaterialId) -> MeshData {
    m.ranges = vec![Range { first: 0, count: m.indices.len() as u32, material }];
    m
}

impl TestScene {
    fn new(r: &mut WgpuRenderer) -> Result<TestScene, RenderError> {
        let mut d = Dice(7);
        let mut items = Vec::new();
        let mut material = |r: &mut WgpuRenderer, color, holes, desc: MaterialDesc| {
            let t = r.create_texture(&noise(&mut d, 256, color, holes), true)?;
            r.create_material(&MaterialDesc { texture: Some(t), ..desc })
        };
        let plain = MaterialDesc { lit: false, ..MaterialDesc::default() };
        let road = material(r, [0.5, 0.5, 0.5], false, plain.clone())?;
        let grass = material(r, [0.3, 0.6, 0.2], false, plain.clone())?;
        let mut walls = Vec::new();
        for k in 0..12 {
            let c = [0.4 + 0.05 * k as f32, 0.7, 1.0 - 0.05 * k as f32];
            walls.push(material(r, c, false, plain.clone())?);
        }
        let leaves =
            material(r, [0.2, 0.7, 0.2], true, MaterialDesc { alpha: AlphaMode::Clip(0.5), ..plain.clone() })?;
        let smoke = material(
            r,
            [0.9; 3],
            false,
            MaterialDesc {
                alpha: AlphaMode::Blend { mode: BlendMode::Alpha, stp: false },
                base_color: [1.0, 1.0, 1.0, 0.3],
                ..plain
            },
        )?;
        let paint = material(r, [0.9, 0.2, 0.1], false, MaterialDesc::default())?;
        // the sky the cars show: light above, dark below
        let size = 32;
        let mut rgba = Vec::with_capacity((6 * size * size * 4) as usize);
        for y in 0..size {
            for _ in 0..6 * size {
                rgba.extend([90, 120, 255 - 4 * y as u8, 255]);
            }
        }
        let sky = r.create_texture(&Image { width: 6 * size, height: size, rgba }, false)?;

        // the road goes along -z from under the eye
        for (x0, x1, m) in [(-40.0, -7.0, grass), (-7.0, 7.0, road), (7.0, 40.0, grass)] {
            let mut g = MeshData { vertices: vec![], indices: vec![], ranges: vec![] };
            sheet(&mut g, 24, [x0, 0.0, 0.0], [0.0, 0.0, 16.0], [x1 - x0, 0.0, 0.0], 6.0);
            let g = r.create_mesh(&all_of(g, m))?;
            items.extend((0..GROUND).map(|k| DrawItem { ground: true, ..DrawItem::new(g, at(0.0, 0.0, -16.0 * k as f32)) }));
        }
        let mut things = Vec::new();
        for (k, m) in walls.iter().enumerate() {
            let high = 4.0 + 1.5 * k as f32;
            things.push(r.create_mesh(&all_of(block(8, [-4.0, 0.0, -4.0], [4.0, high, 4.0], 3.0), *m))?);
        }
        let mut tree = MeshData { vertices: vec![], indices: vec![], ranges: vec![] };
        sheet(&mut tree, 1, [-2.5, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0, 6.0, 0.0], 1.0);
        sheet(&mut tree, 1, [0.0, 0.0, -2.5], [0.0, 0.0, 5.0], [0.0, 6.0, 0.0], 1.0);
        let tree = r.create_mesh(&all_of(tree, leaves))?;
        let mut d = Dice(11);
        for k in 0..THINGS {
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let z = -d.of(5.0, 380.0);
            // (two trees to a block, the blocks farther from the road)
            let (mesh, x) = match k % 3 {
                0 => (things[k / 3 % things.len()], d.of(16.0, 36.0)),
                _ => (tree, d.of(8.5, 20.0)),
            };
            items.push(DrawItem::new(mesh, at(side * x, 0.0, z)));
        }
        // a car: a body, a cabin and four wheels, about 5,000 triangles
        let body = r.create_mesh(&all_of(block(14, [-0.85, 0.3, -2.1], [0.85, 0.85, 2.1], 1.0), paint))?;
        let cabin = r.create_mesh(&all_of(block(12, [-0.7, 0.85, -1.0], [0.7, 1.3, 1.2], 1.0), paint))?;
        let wheel = r.create_mesh(&all_of(block(6, [-0.1, 0.0, -0.3], [0.1, 0.6, 0.3], 1.0), paint))?;
        for k in 0..CARS {
            let (x, z) = (if k % 2 == 0 { -2.0 } else { 1.8 }, -5.0 - 7.0 * k as f32);
            let part = |mesh, x1: f32, z1: f32| DrawItem {
                coat: 0.75,
                coat_cube: if k < 3 { 1.0 } else { 0.0 },
                highlight: true,
                ..DrawItem::new(mesh, at(x + x1, 0.0, z + z1))
            };
            items.extend([part(body, 0.0, 0.0), part(cabin, 0.0, 0.0)]);
            items.extend([(-0.8, -1.3), (0.8, -1.3), (-0.8, 1.3), (0.8, 1.3)].map(|(a, b)| part(wheel, a, b)));
        }
        let mut puff = MeshData { vertices: vec![], indices: vec![], ranges: vec![] };
        sheet(&mut puff, 1, [-0.6, 0.0, 0.0], [1.2, 0.0, 0.0], [0.0, 1.2, 0.0], 1.0);
        let puff = r.create_mesh(&all_of(puff, smoke))?;
        for _ in 0..PUFFS {
            items.push(DrawItem::new(puff, at(d.of(-3.0, 3.0), d.of(0.0, 0.5), -d.of(3.0, 12.0))));
        }
        Ok(TestScene { items, sky: SkyProbe { texture: sky, size } })
    }

    /// The `n`th picture: the eye a little farther along.
    fn frame(&self, n: usize) -> Frame<'_> {
        let z = -0.05 * n as f32;
        Frame {
            camera: Camera {
                eye: [0.0, 1.6, z],
                target: [0.0, 1.2, z - 10.0],
                up: [0.0, 1.0, 0.0],
                fov_y: 0.9,
                near: 0.1,
                center: [0.0, 0.0],
                x_scale: 1.0,
            },
            light: Light::default(),
            exposure: 1.0,
            clear: [0.5, 0.6, 0.8, 1.0],
            items: &self.items,
            env: None,
        }
    }

    /// Draws and submits a picture with what the renderer's level has, the screen's tube over it.
    fn draw(&self, r: &mut WgpuRenderer, target: TargetId, n: usize) -> Result<(), RenderError> {
        let q = r.quality;
        let mut frame = self.frame(n);
        let cube = (q.cube_faces() > 0).then(|| LiveCube {
            faces: q.cube_faces(),
            ..LiveCube::at([-2.0, 0.9, frame.camera.eye[2] - 5.0])
        });
        frame.env = Some(ReflectionEnv { sky: Some(self.sky), cube });
        let look = PictureLook {
            scale: q.scale(r.gpu.info.software, 1),
            sky: Some(SkyGlow { toward: [0.3, 0.4, -0.86], color: [1.0; 3], halo: 0.4, glow: 0.3, horizon: 0.2 }),
            ..PictureLook::default()
        };
        let look = PictureLook { bloom: look.bloom.filter(|_| q.bloom()), ..look };
        r.render_look(target, &frame, &look)?;
        r.crt_target(target)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "wgpu_measure/tests.rs"]
mod tests;
