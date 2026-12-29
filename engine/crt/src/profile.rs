//! Tube profiles: every knob of the model in one plain struct.
//!
//! Units: beam sizes and convergence are in scanline pitches (one 240p line = 1.0), so a profile looks the same at
//! any display size; times are in seconds; bandwidths in Hz; mask pitch in triads (or cells) across the visible width.

/// The cable from the console to the set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cable {
    /// Separate R, G, B: only the amplifier bandwidth limits it.
    Rgb,
    /// Luma and chroma on separate wires: chroma is band-limited, luma is clean.
    SVideo,
    /// Luma and chroma summed on one wire around the 3.58 MHz subcarrier: the set separates them with a notch / band
    /// pass, so fine luma detail leaks into color (rainbows, dot crawl) and color bleeds sideways.
    Composite,
}

/// The phosphor layout the beam light lands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaskKind {
    /// Trinitron-style aperture grille: continuous vertical R, G, B stripes.
    Grille,
    /// Slot mask: R, G, B stripes broken into slots, neighbor triads staggered by half a slot.
    Slot,
    /// Square cells on a regular grid with thin dark gutters in both directions:
    /// each cell carries R, G, B sub-stripes (`cell_rgb` = 1) or is one full-color cell (`cell_rgb` = 0).
    Cell,
}

/// One phosphor's light decay after the beam passes: a fast part and a slow tail, both exponential.
#[derive(Clone, Copy, Debug)]
pub struct Decay {
    /// Fraction of the energy in the fast part (the rest is the tail).
    pub fast_frac: f32,
    /// Time constant of the fast part (s).
    pub tau_fast: f64,
    /// Time constant of the tail (s).
    pub tau_slow: f64,
}

/// Phosphor primaries (CIE xy) used for the color matrix to the sRGB display.
#[derive(Clone, Copy, Debug)]
pub struct Primaries {
    pub r: (f64, f64),
    pub g: (f64, f64),
    pub b: (f64, f64),
    pub white: (f64, f64),
}

pub(crate) const SMPTE_C: Primaries = Primaries {
    r: (0.630, 0.340),
    g: (0.310, 0.595),
    b: (0.155, 0.070),
    white: (0.3127, 0.3290),
};
#[cfg(test)]
pub(crate) const P22: Primaries = Primaries {
    r: (0.625, 0.340),
    g: (0.280, 0.595),
    b: (0.155, 0.070),
    white: (0.3127, 0.3290),
};
pub(crate) const REC709: Primaries = Primaries {
    r: (0.640, 0.330),
    g: (0.300, 0.600),
    b: (0.150, 0.060),
    white: (0.3127, 0.3290),
};

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    // signal
    pub cable: Cable,
    /// Video amplifier bandwidth (Hz), applied to every cable (RGB: per channel; S-Video/composite: luma).
    pub video_bw: f64,
    /// Chroma bandwidth (Hz) for S-Video / composite (I and Q after demodulation).
    pub chroma_bw: f64,
    /// Half width (Hz) of the composite notch / chroma band pass around the subcarrier.
    pub notch_half: f64,
    /// Electro-optical gamma of the tube (light = signal ^ gamma).
    pub gamma: f32,
    /// Black level lift (brightness knob): signal + black before the gamma.
    pub black: f32,
    /// Contrast (picture knob): gain on the signal before the gamma.
    pub contrast: f32,
    // beam
    /// Spot sigma at zero intensity (scanline pitches).
    pub spot: f32,
    /// Extra spot sigma at full intensity (blooming).
    pub bloom: f32,
    /// Exponent of the intensity -> spot growth.
    pub bloom_exp: f32,
    /// Vertical spot shape: 2 = Gaussian, larger = flatter top and sharper edges (super-Gaussian).
    pub spot_shape: f32,
    /// Horizontal spot size relative to the vertical one (1 = round spot).
    pub spot_h: f32,
    /// 0 = the spot is a physical size (240p line pitches) whatever the signal's line count, so a 360 / 720
    /// line signal fills the gaps between its lines; 1 = the spot shrinks with the line pitch (scanlines at any count).
    pub spot_pitch: f32,
    /// Static convergence error per gun: (dx, dy) in scanline pitches for R, G, B.
    pub convergence: [(f32, f32); 3],
    // mask
    pub mask: MaskKind,
    /// Triads (grille/slot) or cells (cell mask) across the visible width, as on the real tube.
    pub mask_triads: f32,
    /// Smallest mask period drawn (display pixels); a finer real mask is drawn at this period (display-limited).
    pub mask_min_px: f32,
    /// Fraction of each stripe / cell that is phosphor (the rest is the black matrix / gutter).
    pub mask_fill: f32,
    /// Vertical fill of a slot / cell (gutter between slots / cell rows).
    pub mask_fill_v: f32,
    /// 0..1: how much of the light is confined to the phosphor pattern (1 = physical, lower = display-limited).
    pub mask_strength: f32,
    /// Cell mask only: 1 = R, G, B sub-stripes inside each cell, 0 = full-color cells.
    pub cell_rgb: f32,
    // phosphor
    pub decay: [Decay; 3],
    pub primaries: Primaries,
    // glass and optics
    /// Halation: fraction of the light scattered inside the faceplate.
    pub halation: f32,
    /// Halation radius (fraction of the screen height).
    pub halation_radius: f32,
    /// Glow: fraction of light in a small-radius diffusion around bright spots.
    pub glow: f32,
    /// Glow radius (scanline pitches).
    pub glow_radius: f32,
    /// Barrel curvature (0 = flat glass).
    pub curvature: f32,
    /// Rounded screen corners (fraction of the screen height).
    pub corner: f32,
    /// Fraction of the scanned area hidden by the bezel on each side.
    pub overscan: f32,
    /// The same at the top and the bottom, when it is not `overscan`.
    pub overscan_v: Option<f32>,
    // display mapping (how the tube's light is shown on an sRGB screen)
    /// Exposure: gain from tube light to display light.
    pub exposure: f32,
    /// Where highlight compression starts (display light 0..1).
    pub knee: f32,
}

fn decay(fast_frac: f32, tau_fast_us: f64, tau_slow_ms: f64) -> Decay {
    Decay {
        fast_frac,
        tau_fast: tau_fast_us * 1e-6,
        tau_slow: tau_slow_ms * 1e-3,
    }
}

impl Profile {
    /// Sony BVM-class broadcast monitor over RGB: fine aperture grille, small sharp spot, little bloom,
    /// short-persistence SMPTE-C phosphors, flat glass, little halation.
    pub(crate) fn bvm() -> Profile {
        Profile {
            name: "bvm".into(),
            cable: Cable::Rgb,
            video_bw: 30e6,
            chroma_bw: 1.3e6,
            notch_half: 1.2e6,
            gamma: 2.4,
            black: 0.0,
            contrast: 1.0,
            spot: 0.34,
            bloom: 0.08,
            bloom_exp: 1.0,
            spot_shape: 3.0,
            spot_h: 0.6,
            spot_pitch: 0.0,
            convergence: [(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)],
            mask: MaskKind::Grille,
            mask_triads: 1300.0,
            mask_min_px: 3.0,
            mask_fill: 0.80,
            mask_fill_v: 1.0,
            mask_strength: 0.45,
            cell_rgb: 1.0,
            decay: [decay(0.90, 400.0, 4.0), decay(0.95, 30.0, 2.0), decay(0.97, 12.0, 1.5)],
            primaries: SMPTE_C,
            halation: 0.015,
            halation_radius: 0.04,
            glow: 0.03,
            glow_radius: 0.6,
            curvature: 0.0,
            corner: 0.0,
            overscan: 0.02,
            overscan_v: None,
            exposure: 1.18,
            knee: 0.80,
        }
    }

    /// Sony PVM-class production monitor over RGB: coarser grille, a bigger spot and a little more bloom.
    pub fn pvm() -> Profile {
        Profile {
            name: "pvm".into(),
            spot: 0.36,
            bloom: 0.14,
            spot_shape: 2.4,
            spot_h: 0.75,
            spot_pitch: 0.0,
            mask_triads: 900.0,
            mask_strength: 0.50,
            video_bw: 15e6,
            halation: 0.03,
            glow: 0.05,
            curvature: 0.01,
            corner: 0.01,
            overscan: 0.03,
            convergence: [(0.06, 0.0), (0.0, 0.0), (-0.05, 0.02)],
            exposure: 1.15,
            ..Profile::bvm()
        }
    }

    /// The profile for a whole composed screen (menus, race and HUD), which has things at its very edge: all 240
    /// lines show (no overscan at the top and the bottom). The sides need nothing: the picture is narrower than the
    /// scanned line.
    pub fn screen(mut self) -> Profile {
        self.overscan_v = Some(0.0);
        self
    }

    /// A 90s consumer TV over composite: slot mask, big soft spot with strong blooming, P22 phosphors with longer
    /// tails, curved glass, visible halation and convergence error.
    #[cfg(test)]
    pub(crate) fn consumer() -> Profile {
        Profile {
            name: "consumer".into(),
            cable: Cable::Composite,
            video_bw: 4.2e6,
            chroma_bw: 1.0e6,
            notch_half: 1.2e6,
            black: 0.02,
            spot: 0.36,
            bloom: 0.30,
            bloom_exp: 1.2,
            spot_shape: 2.0,
            spot_h: 0.9,
            spot_pitch: 0.0,
            convergence: [(0.12, 0.04), (0.0, 0.0), (-0.10, -0.03)],
            mask: MaskKind::Slot,
            mask_triads: 650.0,
            mask_fill: 0.75,
            mask_fill_v: 0.82,
            mask_strength: 0.50,
            decay: [decay(0.85, 600.0, 6.0), decay(0.90, 40.0, 4.0), decay(0.95, 15.0, 3.0)],
            primaries: P22,
            halation: 0.07,
            halation_radius: 0.06,
            glow: 0.08,
            glow_radius: 0.9,
            curvature: 0.045,
            corner: 0.03,
            overscan: 0.05,
            exposure: 1.12,
            ..Profile::bvm()
        }
    }

    /// A reference look built from the same engine: a regular square cell grid (gutters both ways,
    /// cells smaller than a game pixel), strong glow and halation, visible color fringing, and the persistent
    /// phosphor buffer (longer tails so the image builds up and trails).
    #[cfg(test)]
    pub(crate) fn square() -> Profile {
        Profile {
            name: "square".into(),
            cable: Cable::Rgb,
            video_bw: 12e6,
            spot: 0.46,
            bloom: 0.22,
            spot_shape: 2.0,
            spot_h: 1.0,
            spot_pitch: 0.0,
            convergence: [(0.15, 0.0), (0.0, 0.0), (-0.15, 0.0)],
            mask: MaskKind::Cell,
            mask_triads: 480.0,
            mask_min_px: 3.0,
            mask_fill: 0.72,
            mask_fill_v: 0.72,
            mask_strength: 0.70,
            cell_rgb: 0.0,
            decay: [
                decay(0.70, 600.0, 12.0),
                decay(0.75, 60.0, 10.0),
                decay(0.80, 30.0, 8.0),
            ],
            primaries: P22,
            halation: 0.10,
            halation_radius: 0.05,
            glow: 0.16,
            glow_radius: 1.4,
            curvature: 0.0,
            corner: 0.0,
            overscan: 0.02,
            exposure: 1.30,
            knee: 0.75,
            ..Profile::bvm()
        }
    }

    #[cfg(test)]
    pub(crate) fn by_name(name: &str) -> Option<Profile> {
        match name {
            "bvm" => Some(Profile::bvm()),
            "pvm" => Some(Profile::pvm()),
            "consumer" => Some(Profile::consumer()),
            "square" => Some(Profile::square()),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) const NAMES: [&'static str; 4] = ["bvm", "pvm", "consumer", "square"];

    /// Set one knob by name (`key=value`), for experiments from the command line.
    pub fn set(&mut self, key: &str, val: &str) -> Result<(), String> {
        let f = || val.parse::<f32>().map_err(|e| format!("{key}={val}: {e}"));
        let d = || val.parse::<f64>().map_err(|e| format!("{key}={val}: {e}"));
        match key {
            "cable" => {
                self.cable = match val {
                    "rgb" => Cable::Rgb,
                    "svideo" => Cable::SVideo,
                    "composite" => Cable::Composite,
                    _ => return Err(format!("cable={val}: rgb|svideo|composite")),
                }
            }
            "mask" => {
                self.mask = match val {
                    "grille" => MaskKind::Grille,
                    "slot" => MaskKind::Slot,
                    "cell" => MaskKind::Cell,
                    _ => return Err(format!("mask={val}: grille|slot|cell")),
                }
            }
            "video_bw" => self.video_bw = d()?,
            "chroma_bw" => self.chroma_bw = d()?,
            "notch_half" => self.notch_half = d()?,
            "gamma" => self.gamma = f()?,
            "black" => self.black = f()?,
            "contrast" => self.contrast = f()?,
            "spot" => self.spot = f()?,
            "bloom" => self.bloom = f()?,
            "bloom_exp" => self.bloom_exp = f()?,
            "spot_shape" => self.spot_shape = f()?,
            "spot_h" => self.spot_h = f()?,
            "spot_pitch" => self.spot_pitch = f()?,
            "mask_triads" => self.mask_triads = f()?,
            "mask_min_px" => self.mask_min_px = f()?,
            "mask_fill" => self.mask_fill = f()?,
            "mask_fill_v" => self.mask_fill_v = f()?,
            "mask_strength" => self.mask_strength = f()?,
            "cell_rgb" => self.cell_rgb = f()?,
            "halation" => self.halation = f()?,
            "halation_radius" => self.halation_radius = f()?,
            "glow" => self.glow = f()?,
            "glow_radius" => self.glow_radius = f()?,
            "curvature" => self.curvature = f()?,
            "corner" => self.corner = f()?,
            "overscan" => self.overscan = f()?,
            "overscan_v" => self.overscan_v = Some(f()?),
            "exposure" => self.exposure = f()?,
            "knee" => self.knee = f()?,
            "tail_scale" => {
                let s = d()?;
                for c in &mut self.decay {
                    c.tau_slow *= s;
                }
            }
            "conv_rb" => {
                let s = f()?;
                self.convergence[0].0 = s;
                self.convergence[2].0 = -s;
            }
            _ => return Err(format!("unknown knob {key}")),
        }
        Ok(())
    }
}
