//! A minimal OpenType writer for CFF-outline fonts (`.otf`): CFF 1 with Type 2 charstrings, and the tables every
//! app needs (`head`, `hhea`, `hmtx`, `maxp` 0.5, `OS/2` 4, `cmap` 4, `name`, `post` 3), plus `GPOS` pair
//! kerning (format 2, by classes) when the font has pair adjustments. Units per em 1000.

use crate::Error;

/// A point in font units (y up).
pub type Pt = (i32, i32);

/// An outline segment in font units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ISeg {
    Line(Pt),
    Cubic(Pt, Pt, Pt),
}

/// A closed contour in font units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IContour {
    pub start: Pt,
    pub segs: Vec<ISeg>,
}

/// One glyph of the font to write.
#[derive(Clone, Debug)]
pub struct OGlyph {
    pub name: String,
    pub unicode: Option<u32>,
    pub advance: i32,
    pub contours: Vec<IContour>,
}

/// The font to write (glyph 0 must be `.notdef`).
pub struct OFont {
    pub family: String,
    pub ps_name: String,
    pub copyright: String,
    pub description: String,
    pub ascent: i32,
    pub descent: i32,
    pub cap_height: i32,
    pub x_height: i32,
    pub glyphs: Vec<OGlyph>,
    /// (left glyph, right glyph, x advance delta of the left glyph).
    pub pairs: Vec<(u16, u16, i32)>,
}

pub const UPM: i32 = 1000;

// ---------------------------------------------------------------------------------------------------- bytes

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
}

fn i16c(v: i32) -> i16 {
    v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

fn u16c(v: i32) -> u16 {
    v.clamp(0, i32::from(u16::MAX)) as u16
}

// ---------------------------------------------------------------------------------------------------- CFF

/// A CFF INDEX of `items`.
fn cff_index(items: &[Vec<u8>]) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u16(items.len() as u16);
    if items.is_empty() {
        return w.0;
    }
    let total: usize = items.iter().map(|i| i.len()).sum::<usize>() + 1;
    let off_size: u8 = if total < 0x100 {
        1
    } else if total < 0x1_0000 {
        2
    } else if total < 0x100_0000 {
        3
    } else {
        4
    };
    w.u8(off_size);
    let mut off = 1usize;
    let put = |w: &mut W, v: usize| {
        let b = (v as u32).to_be_bytes();
        w.bytes(&b[4 - off_size as usize..]);
    };
    put(&mut w, off);
    for i in items {
        off += i.len();
        put(&mut w, off);
    }
    for i in items {
        w.bytes(i);
    }
    w.0
}

/// A DICT integer operand (always the 5-byte form for offsets: `fixed`).
fn dict_int(out: &mut Vec<u8>, v: i32, fixed: bool) {
    if fixed {
        out.push(29);
        out.extend_from_slice(&v.to_be_bytes());
    } else if (-107..=107).contains(&v) {
        out.push((v + 139) as u8);
    } else if (108..=1131).contains(&v) {
        let v = v - 108;
        out.push((v / 256 + 247) as u8);
        out.push((v % 256) as u8);
    } else if (-1131..=-108).contains(&v) {
        let v = -v - 108;
        out.push((v / 256 + 251) as u8);
        out.push((v % 256) as u8);
    } else if (-32768..=32767).contains(&v) {
        out.push(28);
        out.extend_from_slice(&(v as i16).to_be_bytes());
    } else {
        out.push(29);
        out.extend_from_slice(&v.to_be_bytes());
    }
}

/// A Type 2 charstring integer operand.
fn cs_int(out: &mut Vec<u8>, v: i32) {
    if (-107..=107).contains(&v) {
        out.push((v + 139) as u8);
    } else if (108..=1131).contains(&v) {
        let v = v - 108;
        out.push((v / 256 + 247) as u8);
        out.push((v % 256) as u8);
    } else if (-1131..=-108).contains(&v) {
        let v = -v - 108;
        out.push((v / 256 + 251) as u8);
        out.push((v % 256) as u8);
    } else {
        out.push(28);
        out.extend_from_slice(&(v.clamp(-32768, 32767) as i16).to_be_bytes());
    }
}

fn charstring(g: &OGlyph) -> Vec<u8> {
    let mut o = Vec::new();
    // the width goes first (nominalWidthX 0)
    cs_int(&mut o, g.advance);
    let mut cur = (0i32, 0i32);
    for c in &g.contours {
        let (dx, dy) = (c.start.0 - cur.0, c.start.1 - cur.1);
        cs_int(&mut o, dx);
        cs_int(&mut o, dy);
        o.push(21); // rmoveto
        cur = c.start;
        for s in &c.segs {
            match *s {
                ISeg::Line(p) => {
                    cs_int(&mut o, p.0 - cur.0);
                    cs_int(&mut o, p.1 - cur.1);
                    o.push(5); // rlineto
                    cur = p;
                }
                ISeg::Cubic(a, b, p) => {
                    cs_int(&mut o, a.0 - cur.0);
                    cs_int(&mut o, a.1 - cur.1);
                    cs_int(&mut o, b.0 - a.0);
                    cs_int(&mut o, b.1 - a.1);
                    cs_int(&mut o, p.0 - b.0);
                    cs_int(&mut o, p.1 - b.1);
                    o.push(8); // rrcurveto
                    cur = p;
                }
            }
        }
    }
    o.push(14); // endchar
    o
}

fn bbox(glyphs: &[OGlyph]) -> (i32, i32, i32, i32) {
    let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for g in glyphs {
        if let Some(gb) = glyph_bbox(g) {
            b = (b.0.min(gb.0), b.1.min(gb.1), b.2.max(gb.2), b.3.max(gb.3));
        }
    }
    if b.0 > b.2 { (0, 0, 0, 0) } else { b }
}

/// A glyph's bounding box over its on-curve and control points (control points of these fits stay inside the
/// curve's hull, so this is a safe box).
pub fn glyph_bbox(g: &OGlyph) -> Option<(i32, i32, i32, i32)> {
    let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    let mut add = |p: Pt| {
        b = (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1));
    };
    for c in &g.contours {
        add(c.start);
        for s in &c.segs {
            match *s {
                ISeg::Line(p) => add(p),
                ISeg::Cubic(a, q, p) => {
                    add(a);
                    add(q);
                    add(p);
                }
            }
        }
    }
    if b.0 > b.2 { None } else { Some(b) }
}

fn cff(f: &OFont) -> Vec<u8> {
    // strings: version, notice, full name, family, then glyph names (all custom: uniXXXX style, none standard)
    let mut strings: Vec<Vec<u8>> = vec![
        b"1.000".to_vec(),
        f.copyright.as_bytes().to_vec(),
        f.family.as_bytes().to_vec(),
        f.family.as_bytes().to_vec(),
    ];
    let name_sid0 = 391 + strings.len() as i32;
    for g in f.glyphs.iter().skip(1) {
        strings.push(g.name.as_bytes().to_vec());
    }
    let (x0, y0, x1, y1) = bbox(&f.glyphs);
    let charstrings = cff_index(&f.glyphs.iter().map(charstring).collect::<Vec<_>>());
    let mut charset = vec![0u8];
    for k in 0..f.glyphs.len().saturating_sub(1) {
        charset.extend_from_slice(&((name_sid0 + k as i32) as u16).to_be_bytes());
    }
    let mut private = Vec::new();
    dict_int(&mut private, 0, false);
    private.push(20); // defaultWidthX
    dict_int(&mut private, 0, false);
    private.push(21); // nominalWidthX
    let top = |cs_off: i32, charset_off: i32, priv_off: i32| -> Vec<u8> {
        let mut t = Vec::new();
        for (sid, op) in [(391, 0u8), (392, 1), (393, 2), (394, 3)] {
            dict_int(&mut t, sid, false);
            t.push(op); // version, Notice, FullName, FamilyName
        }
        for v in [x0, y0, x1, y1] {
            dict_int(&mut t, v, false);
        }
        t.push(5); // FontBBox
        dict_int(&mut t, charset_off, true);
        t.push(15); // charset
        dict_int(&mut t, cs_off, true);
        t.push(17); // CharStrings
        dict_int(&mut t, private.len() as i32, true);
        dict_int(&mut t, priv_off, true);
        t.push(18); // Private
        t
    };
    let header = [1u8, 0, 4, 4];
    let name_index = cff_index(&[f.ps_name.as_bytes().to_vec()]);
    let string_index = cff_index(&strings);
    let gsubr = cff_index(&[]);
    // sizes are fixed (5-byte offsets), so one dry run gives the layout
    let top_len = cff_index(&[top(0, 0, 0)]).len();
    let start = header.len() + name_index.len() + top_len + string_index.len() + gsubr.len();
    let charset_off = start;
    let cs_off = charset_off + charset.len();
    let priv_off = cs_off + charstrings.len();
    let top_index = cff_index(&[top(cs_off as i32, charset_off as i32, priv_off as i32)]);
    let mut out = Vec::new();
    out.extend_from_slice(&header);
    out.extend_from_slice(&name_index);
    out.extend_from_slice(&top_index);
    out.extend_from_slice(&string_index);
    out.extend_from_slice(&gsubr);
    out.extend_from_slice(&charset);
    out.extend_from_slice(&charstrings);
    out.extend_from_slice(&private);
    out
}

// ---------------------------------------------------------------------------------------------------- tables

fn head(f: &OFont) -> Vec<u8> {
    let (x0, y0, x1, y1) = bbox(&f.glyphs);
    let mut w = W(Vec::new());
    w.u32(0x0001_0000);
    w.u32(0x0001_0000); // fontRevision 1.0
    w.u32(0); // checkSumAdjustment, set later
    w.u32(0x5F0F_3CF5);
    w.u16(0x0003); // baseline at y = 0, left sidebearing point at x = 0
    w.u16(UPM as u16);
    w.bytes(&[0; 16]); // created, modified (0: reproducible)
    for v in [x0, y0, x1, y1] {
        w.i16(i16c(v));
    }
    w.u16(0); // macStyle
    w.u16(8); // lowestRecPPEM
    w.i16(2); // fontDirectionHint
    w.i16(0); // indexToLocFormat
    w.i16(0); // glyphDataFormat
    w.0
}

fn hhea(f: &OFont) -> Vec<u8> {
    let (_, _, x1, _) = bbox(&f.glyphs);
    let mut min_lsb = i32::MAX;
    let mut min_rsb = i32::MAX;
    for g in &f.glyphs {
        if let Some(b) = glyph_bbox(g) {
            min_lsb = min_lsb.min(b.0);
            min_rsb = min_rsb.min(g.advance - b.2);
        }
    }
    let mut w = W(Vec::new());
    w.u32(0x0001_0000);
    w.i16(i16c(f.ascent));
    w.i16(i16c(-f.descent));
    w.i16(0);
    w.u16(u16c(f.glyphs.iter().map(|g| g.advance).max().unwrap_or(0)));
    w.i16(i16c(if min_lsb == i32::MAX { 0 } else { min_lsb }));
    w.i16(i16c(if min_rsb == i32::MAX { 0 } else { min_rsb }));
    w.i16(i16c(x1));
    w.i16(1);
    w.i16(0);
    w.i16(0);
    w.bytes(&[0; 8]);
    w.i16(0);
    w.u16(f.glyphs.len() as u16);
    w.0
}

fn hmtx(f: &OFont) -> Vec<u8> {
    let mut w = W(Vec::new());
    for g in &f.glyphs {
        w.u16(u16c(g.advance));
        w.i16(i16c(glyph_bbox(g).map(|b| b.0).unwrap_or(0)));
    }
    w.0
}

fn maxp(f: &OFont) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u32(0x0000_5000);
    w.u16(f.glyphs.len() as u16);
    w.0
}

fn os2(f: &OFont) -> Vec<u8> {
    let advs: Vec<i32> = f.glyphs.iter().filter(|g| g.advance > 0).map(|g| g.advance).collect();
    let avg = if advs.is_empty() {
        0
    } else {
        advs.iter().sum::<i32>() / advs.len() as i32
    };
    let cps: Vec<u32> = f.glyphs.iter().filter_map(|g| g.unicode).collect();
    let first = cps.iter().copied().min().unwrap_or(0x20);
    let last = cps.iter().copied().max().unwrap_or(0x20);
    let (_, y0, _, y1) = bbox(&f.glyphs);
    let mut ur1 = 0u32;
    let mut ur2 = 0u32;
    for &c in &cps {
        match c {
            0..=0x7F => ur1 |= 1,
            0x80..=0xFF => ur1 |= 1 << 1,
            0x100..=0x17F => ur1 |= 1 << 2,
            0x180..=0x24F => ur1 |= 1 << 3,
            0x2B0..=0x2FF => ur1 |= 1 << 5,
            0x2000..=0x206F => ur1 |= 1 << 31,
            0x20A0..=0x20CF => ur2 |= 1 << (33 - 32),
            0x2100..=0x214F => ur2 |= 1 << (37 - 32),
            0x3040..=0x309F => ur2 |= 1 << (49 - 32),
            0x30A0..=0x30FF => ur2 |= 1 << (50 - 32),
            0x4E00..=0x9FFF => ur2 |= 1 << (59 - 32),
            0xE000..=0xF8FF => ur2 |= 1 << (60 - 32),
            _ => {}
        }
    }
    let mut w = W(Vec::new());
    w.u16(4);
    w.i16(i16c(avg));
    w.u16(400); // usWeightClass
    w.u16(5); // usWidthClass
    w.u16(0); // fsType: installable
    // sub / superscript sizes and offsets, strikeout
    for v in [650, 600, 0, 75, 650, 600, 0, 350] {
        w.i16(v);
    }
    w.i16(50);
    w.i16(i16c(f.x_height.max(1) / 2 + 30));
    w.i16(0); // sFamilyClass
    w.bytes(&[0; 10]); // panose
    w.u32(ur1);
    w.u32(ur2);
    w.u32(0);
    w.u32(0);
    w.bytes(b"GTLG");
    w.u16(0x0040 | 0x0080); // REGULAR, USE_TYPO_METRICS
    w.u16(first.min(0xFFFF) as u16);
    w.u16(last.min(0xFFFF) as u16);
    w.i16(i16c(f.ascent));
    w.i16(i16c(-f.descent));
    w.i16(0);
    w.u16(u16c(f.ascent.max(y1)));
    w.u16(u16c(f.descent.max(-y0)));
    w.u32(1); // Latin 1
    w.u32(0);
    w.i16(i16c(f.x_height));
    w.i16(i16c(f.cap_height));
    w.u16(0);
    w.u16(0x20);
    w.u16(if f.pairs.is_empty() { 1 } else { 2 });
    w.0
}

fn cmap(f: &OFont) -> Result<Vec<u8>, Error> {
    let mut map: Vec<(u32, u16)> = f
        .glyphs
        .iter()
        .enumerate()
        .filter_map(|(i, g)| g.unicode.map(|u| (u, i as u16)))
        .collect();
    map.sort_unstable();
    map.dedup_by_key(|x| x.0);
    if map.iter().any(|x| x.0 > 0xFFFE) {
        return Err(Error("cmap: code point outside the BMP".into()));
    }
    // segments: runs of consecutive codes with consecutive glyph ids
    let mut segs: Vec<(u16, u16, u16)> = Vec::new(); // (start, end, first gid)
    for &(u, g) in &map {
        let u = u as u16;
        match segs.last_mut() {
            Some(s) if s.1 + 1 == u && s.2 + (u - s.0) == g => s.1 = u,
            _ => segs.push((u, u, g)),
        }
    }
    segs.push((0xFFFF, 0xFFFF, 0));
    let n = segs.len() as u16;
    let mut sub = W(Vec::new());
    sub.u16(4);
    sub.u16(16 + 8 * n);
    sub.u16(0);
    sub.u16(2 * n);
    let mut p = 1u16;
    let mut e = 0u16;
    while p * 2 <= n {
        p *= 2;
        e += 1;
    }
    sub.u16(2 * p);
    sub.u16(e);
    sub.u16(2 * n - 2 * p);
    for s in &segs {
        sub.u16(s.1);
    }
    sub.u16(0);
    for s in &segs {
        sub.u16(s.0);
    }
    for s in &segs {
        let delta = if s.0 == 0xFFFF { 1 } else { s.2.wrapping_sub(s.0) };
        sub.u16(delta);
    }
    for _ in &segs {
        sub.u16(0);
    }
    let mut w = W(Vec::new());
    w.u16(0);
    w.u16(2);
    w.u16(0);
    w.u16(3);
    w.u32(20);
    w.u16(3);
    w.u16(1);
    w.u32(20);
    w.bytes(&sub.0);
    Ok(w.0)
}

fn name(f: &OFont) -> Vec<u8> {
    let recs: Vec<(u16, String)> = vec![
        (0, f.copyright.clone()),
        (1, f.family.clone()),
        (2, "Regular".into()),
        (3, format!("{};gt2-fonts", f.ps_name)),
        (4, f.family.clone()),
        (5, "Version 1.000".into()),
        (6, f.ps_name.clone()),
        (10, f.description.clone()),
    ];
    let mut strings = Vec::new();
    let mut w = W(Vec::new());
    w.u16(0);
    w.u16(recs.len() as u16);
    w.u16(6 + 12 * recs.len() as u16);
    for (id, s) in &recs {
        let b: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        w.u16(3);
        w.u16(1);
        w.u16(0x409);
        w.u16(*id);
        w.u16(b.len() as u16);
        w.u16(strings.len() as u16);
        strings.extend_from_slice(&b);
    }
    w.bytes(&strings);
    w.0
}

fn post() -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u32(0x0003_0000);
    w.u32(0); // italicAngle
    w.i16(-100);
    w.i16(50);
    w.u32(0);
    w.bytes(&[0; 16]);
    w.0
}

/// GPOS with one `kern` lookup: pair adjustment format 2, classes = the distinct rows and columns of the pair matrix.
fn gpos(f: &OFont) -> Result<Option<Vec<u8>>, Error> {
    if f.pairs.is_empty() {
        return Ok(None);
    }
    let n = f.glyphs.len();
    let mut m = vec![0i32; n * n];
    for &(a, b, d) in &f.pairs {
        m[usize::from(a) * n + usize::from(b)] = d;
    }
    let mut row_class = vec![0u16; n];
    let mut rows: Vec<Vec<i32>> = vec![vec![0; n]];
    for a in 0..n {
        let r = m[a * n..a * n + n].to_vec();
        let k = rows.iter().position(|x| *x == r).unwrap_or_else(|| {
            rows.push(r);
            rows.len() - 1
        });
        row_class[a] = k as u16;
    }
    let mut col_class = vec![0u16; n];
    let mut cols: Vec<Vec<i32>> = vec![vec![0; n]];
    for b in 0..n {
        let c: Vec<i32> = (0..n).map(|a| m[a * n + b]).collect();
        let k = cols.iter().position(|x| *x == c).unwrap_or_else(|| {
            cols.push(c);
            cols.len() - 1
        });
        col_class[b] = k as u16;
    }
    // representative glyph per class
    let rep_a: Vec<usize> = (0..rows.len())
        .map(|k| row_class.iter().position(|&c| c as usize == k).unwrap_or(0))
        .collect();
    let rep_b: Vec<usize> = (0..cols.len())
        .map(|k| col_class.iter().position(|&c| c as usize == k).unwrap_or(0))
        .collect();
    let (c1, c2) = (rows.len(), cols.len());
    let class_def = |cls: &[u16]| -> Vec<u8> {
        let mut w = W(Vec::new());
        w.u16(1);
        w.u16(0);
        w.u16(cls.len() as u16);
        for &c in cls {
            w.u16(c);
        }
        w.0
    };
    let cd1 = class_def(&row_class);
    let cd2 = class_def(&col_class);
    let mut cov = W(Vec::new());
    cov.u16(1);
    cov.u16(n as u16);
    for g in 0..n {
        cov.u16(g as u16);
    }
    let head_len = 16 + 2 * c1 * c2;
    let cov_off = head_len;
    let cd1_off = cov_off + cov.0.len();
    let cd2_off = cd1_off + cd1.len();
    if cd2_off + cd2.len() > 0xFFFF {
        return Err(Error(format!(
            "GPOS: {c1} x {c2} kerning classes do not fit one subtable"
        )));
    }
    let mut st = W(Vec::new());
    st.u16(2);
    st.u16(cov_off as u16);
    st.u16(0x0004); // XAdvance on the first glyph
    st.u16(0);
    st.u16(cd1_off as u16);
    st.u16(cd2_off as u16);
    st.u16(c1 as u16);
    st.u16(c2 as u16);
    for &a in &rep_a {
        for &b in &rep_b {
            st.i16(i16c(m[a * n + b]));
        }
    }
    st.bytes(&cov.0);
    st.bytes(&cd1);
    st.bytes(&cd2);
    // lookup list: one lookup (type 2) with the subtable
    let mut lookup = W(Vec::new());
    lookup.u16(2);
    lookup.u16(0);
    lookup.u16(1);
    lookup.u16(8);
    let mut lookup_list = W(Vec::new());
    lookup_list.u16(1);
    lookup_list.u16(4);
    let mut ll = lookup_list.0;
    ll.extend_from_slice(&lookup.0);
    ll.extend_from_slice(&st.0);
    // feature list: kern -> lookup 0
    let mut fl = W(Vec::new());
    fl.u16(1);
    fl.bytes(b"kern");
    fl.u16(8);
    fl.u16(0);
    fl.u16(1);
    fl.u16(0);
    // script list: DFLT and latn, each a default LangSys with feature 0
    let mut sl = W(Vec::new());
    sl.u16(2);
    sl.bytes(b"DFLT");
    sl.u16(14);
    sl.bytes(b"latn");
    sl.u16(14 + 12);
    for _ in 0..2 {
        // Script: defaultLangSys at +4, no LangSysRecords; LangSys follows
        sl.u16(4);
        sl.u16(0);
        sl.u16(0);
        sl.u16(0xFFFF);
        sl.u16(1);
        sl.u16(0);
    }
    let sl_off = 10;
    let fl_off = sl_off + sl.0.len();
    let ll_off = fl_off + fl.0.len();
    let mut w = W(Vec::new());
    w.u16(1);
    w.u16(0);
    w.u16(sl_off as u16);
    w.u16(fl_off as u16);
    w.u16(ll_off as u16);
    w.bytes(&sl.0);
    w.bytes(&fl.0);
    w.bytes(&ll);
    Ok(Some(w.0))
}

fn checksum(b: &[u8]) -> u32 {
    let mut s = 0u32;
    for c in b.chunks(4) {
        let mut x = [0u8; 4];
        x[..c.len()].copy_from_slice(c);
        s = s.wrapping_add(u32::from_be_bytes(x));
    }
    s
}

/// The `.otf` bytes of `f`.
pub fn write(f: &OFont) -> Result<Vec<u8>, Error> {
    if f.glyphs.first().map(|g| g.name.as_str()) != Some(".notdef") {
        return Err(Error("glyph 0 must be .notdef".into()));
    }
    if f.glyphs.len() > 0xFFFF {
        return Err(Error("too many glyphs".into()));
    }
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"CFF ", cff(f)),
        (*b"OS/2", os2(f)),
        (*b"cmap", cmap(f)?),
        (*b"head", head(f)),
        (*b"hhea", hhea(f)),
        (*b"hmtx", hmtx(f)),
        (*b"maxp", maxp(f)),
        (*b"name", name(f)),
        (*b"post", post()),
    ];
    if let Some(g) = gpos(f)? {
        tables.push((*b"GPOS", g));
    }
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    let n = tables.len() as u16;
    let mut p = 1u16;
    let mut e = 0u16;
    while p * 2 <= n {
        p *= 2;
        e += 1;
    }
    let mut w = W(Vec::new());
    w.bytes(b"OTTO");
    w.u16(n);
    w.u16(16 * p);
    w.u16(e);
    w.u16(16 * n - 16 * p);
    let mut off = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, data) in &tables {
        w.bytes(tag);
        w.u32(checksum(data));
        w.u32(off as u32);
        w.u32(data.len() as u32);
        if tag == b"head" {
            head_at = off;
        }
        off += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        w.bytes(data);
        while !w.0.len().is_multiple_of(4) {
            w.u8(0);
        }
    }
    let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&w.0));
    w.0[head_at + 8..head_at + 12].copy_from_slice(&adj.to_be_bytes());
    Ok(w.0)
}
