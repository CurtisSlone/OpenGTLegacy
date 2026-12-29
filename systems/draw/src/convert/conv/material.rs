//! Builds the renderer materials for [`Conv`]. In: a material record, the paint variant, the palette band, the
//! state (braking or not), the program's alpha rule, the range's draw layer and whether the range is a ground
//! decal. Out: the renderer material and the look's reflection pass over it, or None when the look or the program
//! leaves the range out. Materials are cached by [`super::MatKey`], textures by (texture, palette).

use engine_render::{AlphaMode, BlendMode, Cull, Filter, MaterialDesc, TextureId, VertexColorMode, Wrap};
use ovol::models::records::material::{self as m, Material};
use ovol::models::records::texture::TexRef;

use super::{BRAKING_FLAG, BuiltMat, Conv};
use crate::DrawError;
use crate::convert::decode::decode;
use crate::look::ShadeCx;
use crate::wheels::Hub;

/// The texture an instance draws: variant k >= 1 takes `variants[k - 1]`, else (or past them) `base`. `noted`:
/// a variant past a non-empty list is noted.
fn pick<'a>(base: Option<&'a TexRef>, variants: &'a [TexRef], variant: u32, noted: &mut bool) -> Option<&'a TexRef> {
    if variant >= 1 {
        match variants.get(variant as usize - 1) {
            Some(t) => Some(t),
            None => {
                *noted |= !variants.is_empty();
                base
            }
        }
    } else {
        base
    }
}

impl<'r, 't> Conv<'r, 't> {
    /// The material `idx` for `variant` and `band` in the current state; None when the look leaves it out. The
    /// shared fields here (the braking state's alt texture and mask among them), then the look's rules.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn material(
        &mut self,
        idx: u32,
        mat: &Material,
        variant: u32,
        band: u16,
        program: Option<Option<m::Alpha>>,
        range_layer: i8,
        decal: bool,
    ) -> Result<Option<BuiltMat>, DrawError> {
        let mk = (idx, variant, band, self.braking, alpha_key(program), range_layer, decal);
        if let Some(m) = self.materials.get(&mk) {
            return Ok(m.clone());
        }
        let built = match program {
            Some(None) => {
                self.report.note("range left out by the program (a frame-alpha pass)");
                None
            }
            Some(Some(a)) => {
                if a != mat.alpha {
                    self.report.note(
                        "material alpha: the program's rule differs from the shared fields (the program's drawn)",
                    );
                }
                let mut m2 = mat.clone();
                m2.alpha = a;
                self.build_material(idx, &m2, variant, band, range_layer, decal)?
            }
            None => self.build_material(idx, mat, variant, band, range_layer, decal)?,
        };
        self.materials.insert(mk, built.clone());
        Ok(built)
    }

    /// Builds the material: the shared fields, then the look's rules, the caller's overrides and a course's light.
    fn build_material(
        &mut self,
        idx: u32,
        mat: &Material,
        variant: u32,
        band: u16,
        range_layer: i8,
        decal: bool,
    ) -> Result<Option<BuiltMat>, DrawError> {
        let probe = ShadeCx {
            paint_lighting: self.paint_lighting,
            variant,
            two_sided: self.two_sided,
            braking: self.braking,
            light_mask: None,
            reflection_map: None,
        };
        if let Some(why) = self.look.leaves_out(mat, &probe) {
            self.report.note(why);
            return Ok(None);
        }
        // while braking, the alt texture and its mask (None: keep the material's texture)
        let alt = if self.braking {
            mat.alt.as_ref().filter(|a| a.when_flag & BRAKING_FLAG != 0)
        } else {
            None
        };
        let mut past = false;
        let tref = match alt {
            Some(a) => pick(
                a.texture.as_ref().or(mat.texture.as_ref()),
                &a.variants,
                variant,
                &mut past,
            ),
            None => pick(mat.texture.as_ref(), &mat.variants, variant, &mut past),
        };
        if past {
            self.report.note("material: variant past its variants: base texture");
        }
        let mref = mat.light.as_ref().and_then(|l| {
            let mut ignored = false;
            match alt {
                Some(_) => pick(l.alt.as_ref(), &l.alt_variants, variant, &mut ignored),
                None => pick(l.texture.as_ref(), &l.variants, variant, &mut ignored),
            }
        });
        let wheel = self.hub.clone().filter(|_| self.on_hub);
        let texture = match (tref, &wheel) {
            (Some(t), Some(h)) => self.hub_texture(t, band, h)?,
            (Some(t), None) => self.texture(t, band)?,
            (None, _) => None,
        };
        let light_mask = match mref {
            // (the car's mask has its own wheel's unlit texels; a shop wheel is lit all over)
            Some(_) if wheel.is_some() => Some(self.full_mask()?),
            Some(t) => self.texture(t, band)?,
            None if self.lit_frame && self.look.car_rows_cover_all() => Some(self.full_mask()?),
            None => None,
        };
        let reflection_map = match &mat.reflection {
            Some((t, _)) => self.texture(t, 0)?,
            None => None,
        };
        let alpha = match mat.alpha {
            m::Alpha::Opaque => AlphaMode::Opaque,
            m::Alpha::Clip { cutoff } => AlphaMode::Clip(cutoff),
            m::Alpha::Blend { mode, stp } => AlphaMode::Blend {
                mode: match mode {
                    m::Blend::Alpha => BlendMode::Alpha,
                    m::Blend::Average => BlendMode::Average,
                    m::Blend::Add if self.weighted_add => BlendMode::AddAlpha,
                    m::Blend::Add => BlendMode::Add,
                    m::Blend::Subtract => BlendMode::Subtract,
                    m::Blend::AddQuarter => BlendMode::AddQuarter,
                    m::Blend::Darken => BlendMode::Darken,
                    m::Blend::Premultiplied => BlendMode::Premultiplied,
                },
                // the STP split needs a texture: an untextured PS1 face blends whole
                stp: stp && texture.is_some(),
            },
        };
        // two-sided as the record or the caller says, else back faces culled with the front counter-clockwise (a
        // look may set its title's own rule)
        let cull = if mat.double_sided || self.two_sided {
            Cull::None
        } else {
            Cull::BackCcw
        };
        if mat.emissive.is_some() {
            self.report.note("material emissive: not drawn");
        }
        if alt.is_some() {
            self.report
                .note("material alt texture (brake lamps): drawn in the braking variant");
        }
        // the draw layer (`crate::layer`): the record's, else a PS1 track face's ordering-table group; plus the
        // range's own (the course draw facts, `Cell.draw` / `Course.resident_draw`)
        let layer = crate::layer::with_range(crate::layer::draw_layer(Some(mat)), range_layer);
        if mat.ps1_sort.is_some() {
            self.report.note(if layer != 0 && mat.draw_layer == 0 {
                "material PS1 ordering-table sort: its track group as a draw layer, else the depth buffer"
            } else {
                "material PS1 ordering-table sort: depth buffer used instead"
            });
        }
        if layer != 0 {
            self.report
                .note("material draw layer: a pass and a depth bias step a layer");
        }
        if mat.gs.as_ref().is_some_and(|g| g.glint) {
            self.report.note("material GS glint: simple light");
        }
        let has_tex = texture.is_some();
        let mut desc = MaterialDesc {
            texture,
            base_color: mat.base_color,
            filter: match mat.sampler {
                m::Sampler::Nearest => Filter::Nearest,
                m::Sampler::Smooth => Filter::Linear,
            },
            wrap: mat.wrap.map(|w| match w {
                m::Wrap::Clamp => Wrap::Clamp,
                m::Wrap::Repeat => Wrap::Repeat,
                m::Wrap::Mirror => Wrap::Mirror,
            }),
            alpha,
            vertex_color: match mat.vertex_color {
                m::VertexColor::Ignore => VertexColorMode::Ignore,
                m::VertexColor::Modulate => VertexColorMode::Modulate,
                m::VertexColor::Ps1 => VertexColorMode::Double,
            },
            cull,
            depth_write: mat.depth_write,
            lit: self.lit_frame && !mat.self_lit,
            layer,
            ..MaterialDesc::default()
        };
        let cx = ShadeCx {
            light_mask,
            reflection_map,
            ..probe
        };
        self.look.shade(mat, &cx, &mut desc, &mut self.report);
        let o = self.overrides;
        if let Some(lit) = o.lit {
            desc.lit = lit;
        }
        if o.no_own_terms {
            desc.shading = None;
        }
        if let Some(Some(cm)) = self.course_mats.get(idx as usize) {
            if let Some(sh) = cm.lit {
                desc.lit = true;
                desc.shading = Some(sh);
            }
            desc.own_light = Some(cm.shade);
        }
        if let Some(c) = o.tread
            && self.look.is_tread(mat)
        {
            desc.texture = None;
            desc.light_mask = None;
            desc.base_color = [c[0], c[1], c[2], 1.0];
            desc.vertex_color = VertexColorMode::Ignore;
            desc.alpha = AlphaMode::Opaque;
            self.report.note("material tread: drawn in the caller's tread color");
        }
        if !has_tex && tref.is_some() {
            self.report.note("material texture could not be built: untextured");
        }
        // a course's flat blended range: a ground decal (its baked shadows, road paint), under the cars
        if decal && matches!(desc.alpha, AlphaMode::Blend { .. }) {
            desc.ground = true;
            self.report.note("course flat blended range: a ground decal, drawn before the cars");
        }
        let id = self.r.create_material(&desc)?;
        let pass = match self.look.reflection(mat, &cx, &desc) {
            Some(p) => {
                self.report.note("material reflection: a pass over its ranges");
                Some((self.r.create_material(&p.material)?, p))
            }
            None => {
                if mat.reflection.is_some() {
                    self.report
                        .note("material reflection: no map or no pass under this look, not drawn");
                }
                None
            }
        };
        Ok(Some(BuiltMat { id, pass }))
    }

    /// A light mask that marks every texel (one white texel; made once): a car whose look's rows darken all of it
    /// and whose record holds no mask ([`Look::car_rows_cover_all`]).
    fn full_mask(&mut self) -> Result<TextureId, DrawError> {
        if let Some(t) = self.full_mask {
            return Ok(t);
        }
        let t = self.r.create_texture(
            &engine_render::Image {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            },
            false,
        )?;
        self.full_mask = Some(t);
        Ok(t)
    }

    /// The car's picture with the shop wheel `hub` on it (the car's own when it cannot be laid).
    fn hub_texture(&mut self, t: &TexRef, band: u16, hub: &Hub) -> Result<Option<TextureId>, DrawError> {
        let key = (t.texture, t.palette.saturating_add(band));
        if let Some(&id) = self.hub_textures.get(&key) {
            return Ok(id);
        }
        let tex = self.texset.and_then(|s| s.textures.get(t.texture as usize));
        let img = tex.and_then(|x| decode(x, key.1, &mut self.report).ok());
        let id = match img.map(|mut i| (crate::wheels::lay(&mut i, hub), i)) {
            Some((true, i)) => Some(self.r.create_texture(&i, false)?),
            _ => {
                self.report.note("shop wheel: the car has no hub picture, its own wheel drawn");
                self.texture(t, band)?
            }
        };
        self.hub_textures.insert(key, id);
        Ok(id)
    }

    /// The texture `t` through its palette moved by `band` (None: no TexSet, past it, or not decoded; noted).
    fn texture(&mut self, t: &TexRef, band: u16) -> Result<Option<TextureId>, DrawError> {
        let palette = t.palette.saturating_add(band);
        if let Some(&id) = self.textures.get(&(t.texture, palette)) {
            return Ok(id);
        }
        let Some(set) = self.texset else { return Ok(None) };
        let id = match set.textures.get(t.texture as usize) {
            None => {
                self.report.note("texture reference past the TexSet");
                None
            }
            Some(tex) => match decode(tex, palette, &mut self.report) {
                Ok(img) => {
                    let mips = tex.mips && img.width > 1 && img.height > 1;
                    Some(self.r.create_texture(&img, mips)?)
                }
                Err(e) => {
                    self.report.note(format!("texture not decoded: {e}"));
                    None
                }
            },
        };
        self.textures.insert((t.texture, palette), id);
        Ok(id)
    }
}

/// A cache key for a program's alpha rule (0: none).
fn alpha_key(a: Option<Option<m::Alpha>>) -> u64 {
    match a {
        None => 0,
        Some(None) => 1,
        Some(Some(m::Alpha::Opaque)) => 2,
        Some(Some(m::Alpha::Clip { cutoff })) => 3 | u64::from(cutoff.to_bits()) << 8,
        Some(Some(m::Alpha::Blend { mode, stp })) => 4 | (mode as u64) << 8 | u64::from(stp) << 16,
    }
}
