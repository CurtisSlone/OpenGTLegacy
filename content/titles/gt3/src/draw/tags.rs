//! GT3 material names with tags: the GS state, `+lamp` and the braking variant written into the name
//! (`gt3:<name>#...`), read as typed fields and written back.

use ovol::models::records::material::{Gs, GsBlend, GsMode};

/// A GT3 material name's tags, typed: the name without them and what they say.
#[derive(Debug, PartialEq)]
pub struct Gt3Tags {
    /// The name without its tags.
    pub base: String,
    /// The GS state the tags name.
    pub gs: Option<Gs>,
    /// `+lamp`.
    pub self_lit: bool,
    /// ` brake` / ` unbraked`.
    pub when_braking: Option<bool>,
}

/// A GT3 material name's tags (written by the game's exporters) as typed fields; None when
/// the name is not GT3's or its tags do not rebuild it exactly (the name is then kept whole, nothing lost).
pub fn gt3_tags(name: &str) -> Option<Gt3Tags> {
    if !name.starts_with("gt3:") {
        return None;
    }
    let cut = name
        .find(['#', '+'])
        .into_iter()
        .chain(name.find(" brake"))
        .chain(name.find(" unbraked"))
        .min()?;
    let (base, mut r) = (&name[..cut], &name[cut..]);
    let mut gs = Gs {
        mode: None,
        depth_masked: false,
        color_only: false,
        glint: false,
        material: None,
        env_rows: None,
    };
    let num = |r: &mut &str| -> Option<String> {
        let n = r.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(r.len());
        let (d, rest) = r.split_at(n);
        *r = rest;
        (!d.is_empty()).then(|| d.to_string())
    };
    let course = if let Some(x) = r.strip_prefix("#Gb") {
        // Two hex digits (the ALPHA value); a `c` after them is the color-only flag.
        let n = 2.min(x.len());
        let v = u8::from_str_radix(&x[..n], 16).ok()?;
        let equation = [GsBlend::Alpha, GsBlend::Add, GsBlend::DestAlphaAdd]
            .into_iter()
            .find(|e| *e as u8 == v)?;
        gs.mode = Some(GsMode::Blend { equation });
        r = &x[n..];
        if let Some(x) = r.strip_prefix('z') {
            gs.depth_masked = true;
            r = x;
        }
        if let Some(x) = r.strip_prefix('c') {
            gs.color_only = true;
            r = x;
        }
        true
    } else {
        for (t, m) in [
            (
                "#sp",
                GsMode::Blend {
                    equation: GsBlend::DestAlphaAdd,
                },
            ),
            ("#ba", GsMode::Blend { equation: GsBlend::Add }),
            (
                "#b",
                GsMode::Blend {
                    equation: GsBlend::Alpha,
                },
            ),
        ] {
            if let Some(x) = r.strip_prefix(t) {
                gs.mode = Some(m);
                r = x;
                break;
            }
        }
        if gs.mode.is_none() {
            if let Some(mut x) = r.strip_prefix("#oc") {
                let cutoff = num(&mut x)?.parse().ok()?;
                gs.mode = Some(GsMode::AlphaTest { cutoff });
                r = x;
            } else if let Some(x) = r.strip_prefix("#o") {
                gs.mode = Some(GsMode::Opaque);
                r = x;
            }
        }
        if let Some(x) = r.strip_prefix('z') {
            gs.depth_masked = true;
            r = x;
        }
        if let Some(x) = r.strip_prefix("#gl") {
            gs.glint = true;
            r = x;
        }
        if let Some(mut x) = r.strip_prefix("#m") {
            let k: u16 = num(&mut x)?.parse().ok()?;
            gs.material = Some(u8::try_from(k.checked_sub(1)?).ok()?);
            r = x;
        }
        if let Some(mut x) = r.strip_prefix("#f") {
            let c0 = num(&mut x)?.parse().ok()?;
            x = x.strip_prefix(',')?;
            let c1 = num(&mut x)?.parse().ok()?;
            gs.env_rows = Some([c0, c1]);
            r = x;
        }
        false
    };
    let mut self_lit = false;
    if let Some(x) = r.strip_prefix("+lamp") {
        self_lit = true;
        r = x;
    }
    let when_braking = match r {
        " brake" => Some(true),
        " unbraked" => Some(false),
        "" => None,
        _ => return None,
    };
    let plain = gs.mode.is_none() && !gs.depth_masked && !gs.color_only && !gs.glint;
    let gs = (!(plain && gs.material.is_none() && gs.env_rows.is_none())).then_some(gs);
    let t = Gt3Tags {
        base: base.to_string(),
        gs,
        self_lit,
        when_braking,
    };
    (gt3_name(&t, course) == name).then_some(t)
}

/// Rebuilds a GT3 material name from the typed tags (car or course syntax).
pub fn gt3_name(t: &Gt3Tags, course: bool) -> String {
    let mut s = t.base.clone();
    if let Some(gs) = &t.gs {
        if course {
            if let Some(GsMode::Blend { equation }) = gs.mode {
                s += &format!("#Gb{:02x}", equation as u8);
            }
            if gs.depth_masked {
                s.push('z');
            }
            if gs.color_only {
                s.push('c');
            }
        } else {
            match gs.mode {
                Some(GsMode::Opaque) => s += "#o",
                Some(GsMode::AlphaTest { cutoff }) => s += &format!("#oc{cutoff}"),
                Some(GsMode::Blend {
                    equation: GsBlend::Alpha,
                }) => s += "#b",
                Some(GsMode::Blend { equation: GsBlend::Add }) => s += "#ba",
                Some(GsMode::Blend {
                    equation: GsBlend::DestAlphaAdd,
                }) => s += "#sp",
                None => {}
            }
            if gs.depth_masked {
                s.push('z');
            }
            if gs.glint {
                s += "#gl";
            }
            if let Some(k) = gs.material {
                s += &format!("#m{}", u16::from(k) + 1);
            }
            if let Some([c0, c1]) = gs.env_rows {
                s += &format!("#f{c0:.2},{c1:.2}");
            }
        }
    }
    if t.self_lit {
        s += "+lamp";
    }
    match t.when_braking {
        Some(true) => s += " brake",
        Some(false) => s += " unbraked",
        None => {}
    }
    s
}

#[cfg(test)]
mod tests;
