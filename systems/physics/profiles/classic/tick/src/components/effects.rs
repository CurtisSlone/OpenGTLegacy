//! Smoke and dust puffs: one pool for all cars. Classic keeps GT2's pool exactly: 256 entries,
//! a live list (newest first: the draw order) and a free list as indices, the 16-step fade cycle, aging once per
//! frame before the tick (R3). Modern may size the pool freely. No random draws (puff angle from
//! position bits, fade from a fixed table).
//!
//! (The pool typed as GT2's (`800167A8` reset, `80016830` allocate, `80016904` age),
//! exact against the side capture of the 05357 race; `SmokePuff` holds GT2's entry fields.)

use classic_core::units::{Classic, UnitSystem, Vec3};

/// One puff. GT2: a 0x18-byte entry of SMOKE.POOL (ctx+0x450C + 0x18 + 0x18 i).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SmokePuff<U: UnitSystem> {
    /// +0x00: 0 = smoke (the only kind the Sim disc spawns), 1 = dust (allocator and draw only).
    pub kind: i16,
    /// +0x02: the next entry in its list (-1 = end).
    pub next: i16,
    /// +0x04: the size; 0 on the spawn tick (not drawn), + growth each tick.
    pub scale: u16,
    /// +0x06: life left (spawn: intensity x 16; the draw's gray level is life >> 5); dead below 0.
    pub life: u16,
    /// +0x08: the quad's rotation (x ^ y ^ z of the spawn point's low halves).
    pub angle: i16,
    /// +0x0A: life lost per tick (the fade base x the cycle's factor / 4096).
    pub fade: i16,
    /// +0x0C: the world position, course units (+0x10 y rises by the drift each tick).
    pub position: Vec3<U::CourseLength>,
}

/// The puff pool. Writer: `Effects` (reset at race start, aging per frame before the tick, spawn in T14 from the
/// emitter's intensities). GT2: SMOKE.POOL ctx+0x450C..+0x5D23.
#[derive(Clone, Debug, PartialEq)]
pub struct SmokePool<U: UnitSystem> {
    /// +0x00: added to each live puff's y per tick (0x444).
    pub drift: i32,
    /// +0x04 / +0x08: the fade base of kinds 0 / 1 (0x90 / 0x48).
    pub fade_base: [i32; 2],
    /// +0x0C: scale growth per tick (8).
    pub growth: i32,
    /// +0x10: the fade cycle's position (0..15; advances once per allocation; not cleared by the reset).
    pub fade_counter: i16,
    /// +0x12: the live list's head (-1 empty).
    pub live: i16,
    /// +0x14: the free list's head (-1 full).
    pub free: i16,
    /// +0x16: the header's last half (not written by the pool's functions).
    pub pad: i16,
    pub puffs: Vec<SmokePuff<U>>,
}

/// GT2's pool size.
pub const CLASSIC_PUFFS: usize = 256;

impl<U: UnitSystem> Default for SmokePool<U> {
    fn default() -> Self {
        SmokePool {
            drift: 0,
            fade_base: [0; 2],
            growth: 0,
            fade_counter: 0,
            live: -1,
            free: -1,
            pad: 0,
            puffs: Vec::new(),
        }
    }
}

impl SmokePool<Classic> {
    /// `800167A8` (race start): every entry zeroed and chained free, the header's constants; the fade counter kept.
    pub fn reset(&mut self) {
        self.puffs = (0..CLASSIC_PUFFS)
            .map(|i| SmokePuff {
                next: if i + 1 < CLASSIC_PUFFS { i as i16 + 1 } else { -1 },
                ..Default::default()
            })
            .collect();
        self.live = -1;
        self.drift = 0x444;
        self.fade_base = [0x90, 0x48];
        self.free = 0;
        self.growth = 8;
    }

    /// `80016830`: pop the free list, push on the live list, set the kind and the fade from the cycle (`fade_cycle`
    /// = GT2's 16 x s16 `8002F4A4`). `None` when the pool is full or the race runs fewer than 2 fields a frame
    /// (set-up +0x08 < 2: no puffs at 60 ticks/s).
    pub fn allocate(&mut self, kind: i16, fields_per_frame: u16, fade_cycle: &[i16; 16]) -> Option<usize> {
        let idx = self.free;
        if idx < 0 || fields_per_frame < 2 {
            return None;
        }
        let i = idx as usize;
        let old = self.live;
        self.live = idx;
        self.free = self.puffs[i].next;
        let base = if kind != 0 {
            self.fade_base[1]
        } else {
            self.fade_base[0]
        };
        let m = fade_cycle[(self.fade_counter as usize) & 15] as i32;
        let e = &mut self.puffs[i];
        e.next = old;
        e.kind = kind;
        e.fade = (base.wrapping_mul(m) >> 12) as i16;
        self.fade_counter = self.fade_counter.wrapping_add(1);
        if self.fade_counter == 16 {
            self.fade_counter = 0;
        }
        Some(i)
    }

    /// `80016904` (once per race frame, before the tick): each live puff loses its fade; a puff whose life goes
    /// below 0 is unlinked and pushed on the free list (its life keeps the negative value), the others rise by the
    /// drift and grow.
    pub fn age(&mut self) {
        let mut prev: i16 = -1;
        let mut cur = self.live;
        while cur >= 0 {
            let i = cur as usize;
            let next = self.puffs[i].next;
            let e = &mut self.puffs[i];
            let life = e.life.wrapping_sub(e.fade as u16);
            e.life = life;
            if (life as i16) < 0 {
                if prev >= 0 {
                    self.puffs[prev as usize].next = next;
                } else {
                    self.live = next;
                }
                self.puffs[i].next = self.free;
                self.free = cur;
            } else {
                e.position.y.0 = e.position.y.0.wrapping_add(self.drift);
                e.scale = e.scale.wrapping_add(self.growth as u16);
                prev = cur;
            }
            cur = next;
        }
    }
}
