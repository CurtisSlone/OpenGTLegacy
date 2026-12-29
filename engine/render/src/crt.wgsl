// CRTGPU: the CRT model of engine-crt as compute passes,
// the renderer's final stage. One entry point per stage, in this order per field:
//   sample            the picture (RGBA8 words, a 3x render or GT2's own size) averaged down to the beam's lines in
//                     linear light and box-averaged over each signal sample's clock span (supersample.rs + signal.rs)
//   cable_rgb |       the cable's filters (Blackman sinc FIRs, zero phase, edges held) and the tube's gamma:
//   cable_svideo |      beam current per sample
//   comp0, comp1, comp2 (composite: encode on the subcarrier, band split, demodulate)
//   norm, hgather     the horizontal sweep: every sample splatted with its own spot width (area-normalized), as a
//                     gather per display column
//   vgather           the vertical spot: nearby lines gathered into display rows
//   phos              glass curvature, mask, fast light per pixel, the persistent tail per mask cell (log8 state)
//   glow_h            glass optics: the glow's row pass (three box passes as one filter, exact at the edges)
//   hdown, hbox       halation on a 12 x 12 grid of the light, three box passes each way (one filter per axis)
//   encode            the glow's column pass, glow and halation mixed in, phosphor primaries -> sRGB primaries,
//                     exposure, knee, corners, sRGB encoding
// Every buffer is an array of u32 words (floats bitcast): b3 is always the static tables (mask tile, cell mask,
// timing rows, FIR taps); b0..b2 change per stage (crt.rs). Loop orders follow the CPU reference so sums match.

struct P {
    in_w: u32, in_h: u32, in_stride: u32, nl: u32,
    ns: u32, ow: u32, oh: u32, cable: u32,
    step: f32, gamma: f32, inv_gamma: f32, contrast: f32,
    start: f32, div: f32, black: f32, line_mod: u32,
    x0c: f32, ppc: f32, y0l: f32, ppl: f32,
    sample_px: f32, spot: f32, bloom: f32, bloom_exp: f32,
    spot_k: f32, spot_h: f32, spot_shape: f32, spot_area: f32,
    base_y: f32, lp: f32, reach: f32, min_s: f32,
    dx: vec4<f32>,
    dy: vec4<f32>,
    rmax: u32, span: u32, cp: u32, cw: u32,
    ch: u32, windows: u32, tx: u32, ty: u32,
    off_cell: u32, off_rows: u32, off_crow: u32, off_taps: u32,
    n_luma: u32, n_chroma: u32, n_band: u32, curvature: f32,
    aspect: f32, q_n: f32, q_v0: f32, q_l: f32,
    ff: vec4<f32>,
    dw: vec4<f32>,
    exposure: f32, knee: f32, corner: f32, out_stride: u32,
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    vmax: f32, off_glow: u32, glow_r: u32, pad0: u32,
    off_hal: u32, hal_r3: u32, pad1: u32, pad2: u32,
}

// Per dispatch: the light slice (window), a box radius, the glow share, the slice gain; the axis and the source /
// destination word offsets (halation grid); the halation share.
struct Q {
    win: u32,
    r: u32,
    g: f32,
    gain: f32,
    axis: u32,
    src: u32,
    dst: u32,
    h: f32,
}

@group(0) @binding(0) var<storage, read_write> b0: array<u32>;
@group(0) @binding(1) var<storage, read_write> b1: array<u32>;
@group(0) @binding(2) var<storage, read_write> b2: array<u32>;
@group(0) @binding(3) var<storage, read_write> st: array<u32>;
@group(0) @binding(4) var<uniform> p: P;
@group(0) @binding(5) var<uniform> q: Q;

const CPS: f32 = 1.875;
const TAU: f32 = 6.283185307179586;

fn sf(i: u32) -> f32 {
    return bitcast<f32>(st[i]);
}

fn unpack(w: u32) -> vec3<f32> {
    return vec3<f32>(f32(w & 0xFFu), f32((w >> 8u) & 0xFFu), f32((w >> 16u) & 0xFFu));
}

fn pow3(v: vec3<f32>, e: f32) -> vec3<f32> {
    return select(vec3<f32>(0.0), pow(max(v, vec3<f32>(1e-30)), vec3<f32>(e)), v > vec3<f32>(0.0));
}

fn pow1(v: f32, e: f32) -> f32 {
    return select(0.0, pow(max(v, 1e-30), e), v > 0.0);
}

// Rust's f64::round (half away from zero).
fn round_away(x: f32) -> f32 {
    return select(ceil(x - 0.5), floor(x + 0.5), x >= 0.0);
}

// ---------------------------------------------------------------------------------------------------------------
// Signal

// The render's pixel x of beam line k, averaged over the rows the line covers in linear light and rounded to 8 bits
// as the CPU's average_rows (0..255).
fn line_pixel(k: u32, x: u32) -> vec3<f32> {
    if (p.nl == p.in_h) {
        return unpack(b0[k * p.in_stride + x]);
    }
    let a = f32(k) * p.step;
    let b = a + p.step;
    var acc = vec3<f32>(0.0);
    var y = u32(floor(a));
    loop {
        if (f32(y) >= b - 1e-4 || y >= p.in_h) {
            break;
        }
        let wt = (min(f32(y + 1u), b) - max(f32(y), a)) / p.step;
        acc += wt * pow3(unpack(b0[y * p.in_stride + x]) / 255.0, p.gamma);
        y += 1u;
    }
    let e = pow3(max(acc, vec3<f32>(0.0)), p.inv_gamma);
    return clamp(floor(e * 255.0 + 0.5), vec3<f32>(0.0), vec3<f32>(255.0));
}

// b0 = picture, b1 = signal (lines x [R|G|B] x samples)
@compute @workgroup_size(64)
fn sample(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let k = id.y;
    if (s >= p.ns || k >= p.nl) {
        return;
    }
    let a0 = f32(s) * CPS - p.start;
    let e0 = a0 + CPS;
    let span_c = f32(p.in_w) * p.div;
    var acc = vec3<f32>(0.0);
    if (e0 > 0.0 && a0 < span_c) {
        let a = max(a0, 0.0);
        let b = min(e0, span_c);
        var px = u32(floor(a / p.div));
        var t = a;
        loop {
            if (t >= b - 1e-4 || px >= p.in_w) {
                break;
            }
            let e = min(f32(px + 1u) * p.div, b);
            acc += (e - t) * line_pixel(k, px);
            t = e;
            px += 1u;
        }
    }
    let v = acc / CPS / 255.0 * p.contrast;
    let base = k * 3u * p.ns + s;
    b1[base] = bitcast<u32>(v.x);
    b1[base + p.ns] = bitcast<u32>(v.y);
    b1[base + 2u * p.ns] = bitcast<u32>(v.z);
}

fn tap(i: u32) -> f32 {
    return sf(p.off_taps + i);
}

fn clampi(i: i32, n: u32) -> u32 {
    return u32(clamp(i, 0, i32(n) - 1));
}

// FIR over plane `plane` of line k in b0 (taps at `t0`, `n` of them).
fn fir0(k: u32, plane: u32, s: u32, t0: u32, n: u32) -> f32 {
    let r = i32(n / 2u);
    let base = (k * 3u + plane) * p.ns;
    var acc = 0.0;
    for (var kk = 0u; kk < n; kk++) {
        acc += tap(t0 + kk) * bitcast<f32>(b0[base + clampi(i32(s) + i32(kk) - r, p.ns)]);
    }
    return acc;
}

fn beam(v: f32) -> f32 {
    return pow1(max((v + p.black) / (1.0 + p.black), 0.0), p.gamma);
}

fn store_light(k: u32, s: u32, rgb: vec3<f32>) {
    let base = k * 3u * p.ns + s;
    b1[base] = bitcast<u32>(beam(rgb.x));
    b1[base + p.ns] = bitcast<u32>(beam(rgb.y));
    b1[base + 2u * p.ns] = bitcast<u32>(beam(rgb.z));
}

// b0 = signal, b1 = light
@compute @workgroup_size(64)
fn cable_rgb(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let k = id.y;
    if (s >= p.ns || k >= p.nl) {
        return;
    }
    store_light(k, s, vec3<f32>(fir0(k, 0u, s, 0u, p.n_luma), fir0(k, 1u, s, 0u, p.n_luma), fir0(k, 2u, s, 0u, p.n_luma)));
}

fn yiq(k: u32, j: u32) -> vec3<f32> {
    let base = k * 3u * p.ns + j;
    let r = bitcast<f32>(b0[base]);
    let g = bitcast<f32>(b0[base + p.ns]);
    let b = bitcast<f32>(b0[base + 2u * p.ns]);
    return vec3<f32>(0.299 * r + 0.587 * g + 0.114 * b, 0.596 * r - 0.274 * g - 0.322 * b, 0.211 * r - 0.523 * g + 0.312 * b);
}

fn to_rgb(y: f32, i: f32, qq: f32) -> vec3<f32> {
    return vec3<f32>(y + 0.956 * i + 0.621 * qq, y - 0.272 * i - 0.647 * qq, y - 1.106 * i + 1.703 * qq);
}

// b0 = signal, b1 = light
@compute @workgroup_size(64)
fn cable_svideo(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let k = id.y;
    if (s >= p.ns || k >= p.nl) {
        return;
    }
    var y = 0.0;
    let rl = i32(p.n_luma / 2u);
    for (var kk = 0u; kk < p.n_luma; kk++) {
        y += tap(kk) * yiq(k, clampi(i32(s) + i32(kk) - rl, p.ns)).x;
    }
    var i = 0.0;
    var qq = 0.0;
    let rc = i32(p.n_chroma / 2u);
    for (var kk = 0u; kk < p.n_chroma; kk++) {
        let v = yiq(k, clampi(i32(s) + i32(kk) - rc, p.ns));
        let t = tap(p.n_luma + kk);
        i += t * v.y;
        qq += t * v.z;
    }
    store_light(k, s, to_rgb(y, i, qq));
}

// The subcarrier phase of sample s on line k (the PS1's line clock: 3413 clocks = 227.53 cycles).
fn phase(k: u32, s: u32) -> f32 {
    let gl15 = (p.line_mod + k) % 15u;
    let m = f32((gl15 * 8u) % 15u);
    return TAU * fract((m + f32(s) * CPS) / 15.0);
}

// b0 = signal, b1 = composite voltage (plane 0)
@compute @workgroup_size(64)
fn comp0(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let k = id.y;
    if (s >= p.ns || k >= p.nl) {
        return;
    }
    let v = yiq(k, s);
    let ph = phase(k, s);
    b1[k * 3u * p.ns + s] = bitcast<u32>(v.x + v.y * cos(ph) + v.z * sin(ph));
}

// b0 = composite voltage, b1 = (notched luma, demodulated I, demodulated Q)
@compute @workgroup_size(64)
fn comp1(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let k = id.y;
    if (s >= p.ns || k >= p.nl) {
        return;
    }
    let t_lo = p.n_luma + p.n_chroma;
    let lo = fir0(k, 0u, s, t_lo, p.n_band);
    let hi = fir0(k, 0u, s, t_lo + p.n_band, p.n_band);
    let chroma = hi - lo;
    let comp = bitcast<f32>(b0[k * 3u * p.ns + s]);
    let ph = phase(k, s);
    let base = k * 3u * p.ns + s;
    b1[base] = bitcast<u32>(comp - chroma);
    b1[base + p.ns] = bitcast<u32>(2.0 * chroma * cos(ph));
    b1[base + 2u * p.ns] = bitcast<u32>(2.0 * chroma * sin(ph));
}

// b0 = (notched, dI, dQ), b1 = light
@compute @workgroup_size(64)
fn comp2(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let k = id.y;
    if (s >= p.ns || k >= p.nl) {
        return;
    }
    let y = fir0(k, 0u, s, 0u, p.n_luma);
    let i = fir0(k, 1u, s, p.n_luma, p.n_chroma);
    let qq = fir0(k, 2u, s, p.n_luma, p.n_chroma);
    store_light(k, s, to_rgb(y, i, qq));
}

// ---------------------------------------------------------------------------------------------------------------
// Beam

fn sigma(l: f32) -> f32 {
    let b = select(pow1(max(l, 0.0), p.bloom_exp), l, p.bloom_exp == 1.0);
    return (p.spot + p.bloom * min(b, 1.5)) * p.spot_k;
}

fn sample_x(s: u32, c: u32) -> f32 {
    return ((f32(s) + 0.5) * CPS - p.x0c) * p.ppc - 0.5 + p.dx[c];
}

fn sample_sg(l: f32) -> f32 {
    return max(max(sigma(l) * p.spot_h * p.ppl, 0.6 * p.sample_px), 0.5);
}

// b0 = light, b1 = splat normalization per sample (0: no light)
@compute @workgroup_size(64)
fn norm(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = id.x;
    let kc = id.y;
    if (s >= p.ns || kc >= p.nl * 3u) {
        return;
    }
    let i = kc * p.ns + s;
    let l = bitcast<f32>(b0[i]);
    if (l <= 0.0) {
        b1[i] = bitcast<u32>(0.0);
        return;
    }
    let x = sample_x(s, kc % 3u);
    let sg = sample_sg(l);
    let r = i32(min(ceil(3.0 * sg), 31.0));
    let xc = round_away(x);
    var sum = 0.0;
    for (var d = -r; d <= r; d++) {
        let dd = (xc + f32(d)) - x;
        sum += exp(-0.5 * dd * dd / (sg * sg));
    }
    b1[i] = bitcast<u32>(l * p.sample_px / sum);
}

// b0 = light, b1 = normalization, b2 = line profiles ([c][k][x])
@compute @workgroup_size(64)
fn hgather(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let kc = id.y;
    if (x >= p.ow || kc >= p.nl * 3u) {
        return;
    }
    let k = kc / 3u;
    let c = kc % 3u;
    let sc = ((f32(x) + 0.5 - p.dx[c]) / p.ppc + p.x0c) / CPS - 0.5;
    let s0 = u32(max(i32(floor(sc)) - i32(p.span), 0));
    let s1 = u32(min(i32(ceil(sc)) + i32(p.span), i32(p.ns) - 1));
    var acc = 0.0;
    for (var s = s0; s <= s1; s++) {
        let e = bitcast<f32>(b1[kc * p.ns + s]);
        if (e <= 0.0) {
            continue;
        }
        let l = bitcast<f32>(b0[kc * p.ns + s]);
        let xs = sample_x(s, c);
        let sg = sample_sg(l);
        let r = min(ceil(3.0 * sg), 31.0);
        let xc = round_away(xs);
        if (abs(f32(x) - xc) <= r) {
            let dd = f32(x) - xs;
            acc += e * exp(-0.5 * dd * dd / (sg * sg));
        }
    }
    b2[(c * p.nl + k) * p.ow + x] = bitcast<u32>(acc);
}

// b0 = line profiles, b1 = deposited light ([c][y][x])
@compute @workgroup_size(8, 8, 1)
fn vgather(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let y = id.y;
    let c = id.z;
    if (x >= p.ow || y >= p.oh || c >= 3u) {
        return;
    }
    let lc = p.y0l + (f32(y) + 0.5) / p.ppl - p.dy[c];
    let k0 = i32(max(floor((lc - p.base_y - p.reach) / p.lp), 0.0));
    let k1 = min(i32(max(ceil((lc - p.base_y + p.reach) / p.lp), 0.0)), i32(p.nl) - 1);
    var acc = 0.0;
    for (var k = k0; k <= k1; k++) {
        let l = bitcast<f32>(b0[(c * p.nl + u32(k)) * p.ow + x]);
        if (l <= 0.0) {
            continue;
        }
        let d = lc - (p.base_y + f32(k) * p.lp);
        let s = max(sigma(l), p.min_s);
        let u = abs(d / s);
        var g: f32;
        if (p.spot_shape == 2.0) {
            g = exp(-0.5 * u * u);
        } else {
            g = exp(-0.5 * pow1(u, p.spot_shape));
        }
        acc += l * g * p.lp / (s * p.spot_area);
    }
    b1[(c * p.oh + y) * p.ow + x] = bitcast<u32>(acc);
}


// ---------------------------------------------------------------------------------------------------------------
// Phosphor

fn dep_at(c: u32, x: i32, y: i32) -> f32 {
    if (x < 0 || y < 0 || x >= i32(p.ow) || y >= i32(p.oh)) {
        return 0.0;
    }
    return bitcast<f32>(b0[(c * p.oh + u32(y)) * p.ow + u32(x)]);
}

// The deposited light where the beam lands on the (curved) glass, seen from the front.
fn dep_warped(c: u32, x: u32, y: u32) -> f32 {
    if (p.curvature <= 0.0) {
        return bitcast<f32>(b0[(c * p.oh + y) * p.ow + x]);
    }
    let w = f32(p.ow);
    let h = f32(p.oh);
    let v = (f32(y) + 0.5) / h * 2.0 - 1.0;
    let u = (f32(x) + 0.5) / w * 2.0 - 1.0;
    let a = p.aspect;
    let n = 1.0 + a * a;
    let s = 1.0 + p.curvature * ((u * a) * (u * a) + v * v) / n;
    let sx = ((u * s) + 1.0) / 2.0 * w - 0.5;
    let sy = ((v * s) + 1.0) / 2.0 * h - 0.5;
    let x0 = floor(sx);
    let y0 = floor(sy);
    let fx = sx - x0;
    let fy = sy - y0;
    let xi = i32(x0);
    let yi = i32(y0);
    return (dep_at(c, xi, yi) * (1.0 - fx) + dep_at(c, xi + 1, yi) * fx) * (1.0 - fy)
        + (dep_at(c, xi, yi + 1) * (1.0 - fx) + dep_at(c, xi + 1, yi + 1) * fx) * fy;
}

fn mask_at(c: u32, x: u32, y: u32) -> f32 {
    return sf((c * p.ty + y % p.ty) * p.tx + x % p.tx);
}

fn decode(code: u32) -> f32 {
    return p.q_v0 * (exp(f32(code) / p.q_n * p.q_l) - 1.0);
}

fn encode_q(v: f32) -> u32 {
    let vv = clamp(v, 0.0, p.vmax);
    return u32(log(1.0 + vv / p.q_v0) / p.q_l * p.q_n + 0.5);
}

// b0 = deposited light, b1 = phosphor state (one u32 per cell: log8 R, G, B), b2 = light per slice ([j][c][y][x]).
// One thread per mask cell (at most 4 x 4 pixels: the fast light of its pixels kept in registers, written once).
@compute @workgroup_size(8, 8, 1)
fn phos(@builtin(global_invocation_id) id: vec3<u32>) {
    let cx = id.x;
    let cy = id.y;
    if (cx >= p.cw || cy >= p.ch) {
        return;
    }
    let ci = cy * p.cw + cx;
    let nc = p.cw * p.ch;
    let plane = p.ow * p.oh;
    let x0 = cx * p.cp;
    let x1 = min(x0 + p.cp, p.ow);
    let y0 = cy * p.cp;
    let y1 = min(y0 + p.cp, p.oh);
    let old_word = b1[ci];
    var new_word = 0u;
    for (var c = 0u; c < 3u; c++) {
        let ff = p.ff[c];
        var exc = 0.0;
        var spill = 0.0;
        var cnt = 0.0;
        // fast light per pixel and slice: [pixel in cell][slice]
        var fv = array<f32, 32>();
        var mk = array<f32, 16>();
        var n = 0u;
        for (var y = y0; y < y1; y++) {
            let ro = p.off_rows + (c * p.oh + y) * 2u;
            let jt = u32(sf(ro));
            let k = sf(ro + 1u);
            for (var x = x0; x < x1; x++) {
                let m = mask_at(c, x, y);
                mk[n] = m;
                let e = dep_warped(c, x, y) * m;
                cnt += 1.0;
                exc += e * (1.0 - ff);
                let fe = e * ff;
                for (var j = 0u; j < p.windows; j++) {
                    var v = 0.0;
                    if (j == jt) {
                        v = fe * (1.0 - k);
                    } else if (j == jt + 1u) {
                        v = fe * k;
                    }
                    fv[n * 2u + j] = v;
                }
                if (jt + 1u >= p.windows) {
                    spill += fe * k;
                }
                n += 1u;
            }
        }
        // the tail: decay, excite, emit per slice; stored at 8 bits on the log curve with the no-stick rule
        let co = p.off_crow + (c * p.ch + cy) * 2u;
        let jt = u32(sf(co));
        let k = sf(co + 1u);
        let dw = p.dw[c];
        let code_old = (old_word >> (8u * c)) & 0xFFu;
        let old = decode(code_old);
        var r = old;
        let en = exc / max(cnt, 1.0);
        var em = array<f32, 2>(0.0, 0.0);
        for (var j = 0u; j < p.windows; j++) {
            var e = r * (1.0 - dw);
            r *= dw;
            if (j == jt) {
                e += en * (1.0 - k);
                r += en * k;
            }
            em[j] = e;
        }
        r += spill / max(cnt, 1.0);
        var code = min(encode_q(r), 255u);
        if (r < old && code >= code_old && code_old > 0u) {
            code = code_old - 1u;
        }
        new_word |= code << (8u * c);
        // the tail's light spread back over the cell through the mask
        let m = sf(p.off_cell + c * nc + ci);
        n = 0u;
        for (var y = y0; y < y1; y++) {
            for (var x = x0; x < x1; x++) {
                let i = y * p.ow + x;
                for (var j = 0u; j < p.windows; j++) {
                    var v = fv[n * 2u + j];
                    if (m > 0.0) {
                        v += em[j] * mk[n] / m;
                    }
                    b2[(j * 3u + c) * plane + i] = bitcast<u32>(v);
                }
                n += 1u;
            }
        }
    }
    b1[ci] = new_word;
}

// ---------------------------------------------------------------------------------------------------------------
// The halation grid: G x G pixels per cell (1080, 1440 and 1920 are multiples of it; 4 x 4 measured closer to the
// CPU, 0.004 to 0.008 codes, at four times the cost; 12 x 12 farther, 0.02 to 0.04).
const G: u32 = 8u;

// Glass. Glow: engine-crt's three box passes of radius r along rows then columns, zero outside the screen after
// every pass, as one 6r + 1 tap filter per direction: the composite weights inside, and per distance to the edge the
// exact weights of the truncated passes (tables from the CPU, crt.rs). Halation: the light averaged G x G (before the
// glow: the glow is far narrower than the halation, so the order does not matter), blurred with box passes at that
// size, mixed in by the display pass with a bilinear look-up (the CPU blurs at full size; a wide, faint blur, the
// difference is a small fraction of a code).

// The glow weight of tap d (-3r..3r) at position x of a line of n.
fn gw(x: u32, n: u32, d: i32) -> f32 {
    let rr = 3u * p.glow_r;
    let taps = 2u * rr + 1u;
    if (x < rr) {
        return sf(p.off_glow + taps + x * taps + u32(d + i32(rr)));
    }
    if (x >= n - rr) {
        return sf(p.off_glow + taps + (n - 1u - x) * taps + u32(-d + i32(rr)));
    }
    return sf(p.off_glow + u32(d + i32(rr)));
}

const TA: u32 = 24u;       // column apron each side (encode): 3 x the largest glow radius (8)
var<workgroup> tile: array<f32, 1024>; // encode: 16 + 2 TA rows of 16 columns

// rows: b0 = light (slice q.win), b1 = temporary ([c][y][x] from word q.dst); threads (x, y, channel)
@compute @workgroup_size(64, 1, 1)
fn glow_h(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let y = id.y;
    let c = id.z;
    if (x >= p.ow || y >= p.oh || c >= 3u) {
        return;
    }
    let rr = i32(3u * p.glow_r);
    let row = ((q.win * 3u + c) * p.oh + y) * p.ow;
    var acc = 0.0;
    if (x >= u32(rr) && x < p.ow - u32(rr)) {
        for (var d = -rr; d <= rr; d++) {
            acc += sf(p.off_glow + u32(d + rr)) * bitcast<f32>(b0[row + u32(i32(x) + d)]);
        }
    } else {
        for (var d = -rr; d <= rr; d++) {
            let xx = i32(x) + d;
            if (xx >= 0 && xx < i32(p.ow)) {
                acc += gw(x, p.ow, d) * bitcast<f32>(b0[row + u32(xx)]);
            }
        }
    }
    b1[q.dst + (c * p.oh + y) * p.ow + x] = bitcast<u32>(acc);
}

// the halation grid: b0 = light (slice q.win), b1 = the grid from word q.dst ([c][y/G][x/G]); threads (X, Y, channel)
@compute @workgroup_size(8, 8, 1)
fn hdown(@builtin(global_invocation_id) id: vec3<u32>) {
    let lw = p.ow / G;
    let lh = p.oh / G;
    let gx = id.x;
    let gy = id.y;
    let c = id.z;
    if (gx >= lw || gy >= lh || c >= 3u) {
        return;
    }
    let plane = ((q.win * 3u + c) * p.oh) * p.ow;
    var acc = 0.0;
    for (var yy = 0u; yy < G; yy++) {
        let row = plane + (gy * G + yy) * p.ow + gx * G;
        for (var xx = 0u; xx < G; xx++) {
            acc += bitcast<f32>(b0[row + xx]);
        }
    }
    b1[q.dst + (c * lh + gy) * lw + gx] = bitcast<u32>(acc / f32(G * G));
}

// The halation weight of tap d (-R..R, R = p.hal_r3) at position x of a grid line of n (as `gw`).
fn hw(x: u32, n: u32, d: i32) -> f32 {
    let rr = p.hal_r3;
    let taps = 2u * rr + 1u;
    if (x < rr) {
        return sf(p.off_hal + taps + x * taps + u32(d + i32(rr)));
    }
    if (x >= n - rr) {
        return sf(p.off_hal + taps + (n - 1u - x) * taps + u32(-d + i32(rr)));
    }
    return sf(p.off_hal + u32(d + i32(rr)));
}

// the halation grid's three box passes along one axis as one filter (exact at the edges, as the glow): b0 words
// [q.src, ...) -> [q.dst, ...); q.axis 0 rows, 1 columns; threads (x, y, channel)
@compute @workgroup_size(8, 8, 1)
fn hbox(@builtin(global_invocation_id) id: vec3<u32>) {
    let lw = p.ow / G;
    let lh = p.oh / G;
    let x = id.x;
    let y = id.y;
    let c = id.z;
    if (x >= lw || y >= lh || c >= 3u) {
        return;
    }
    let rr = i32(p.hal_r3);
    var acc = 0.0;
    let along = select(x, y, q.axis == 1u);
    let n = select(lw, lh, q.axis == 1u);
    for (var d = -rr; d <= rr; d++) {
        let j = i32(along) + d;
        if (j >= 0 && j < i32(n)) {
            var xx = x;
            var yy = y;
            if (q.axis == 0u) {
                xx = u32(j);
            } else {
                yy = u32(j);
            }
            acc += hw(along, n, d) * bitcast<f32>(b0[q.src + (c * lh + yy) * lw + xx]);
        }
    }
    b0[q.dst + (c * lh + y) * lw + x] = bitcast<u32>(acc);
}

// ---------------------------------------------------------------------------------------------------------------
// Display

fn tone(v: f32) -> f32 {
    let x = max(v, 0.0) * p.exposure;
    if (x <= p.knee) {
        return x;
    }
    return p.knee + (1.0 - p.knee) * (1.0 - exp(-(x - p.knee) / (1.0 - p.knee)));
}

fn srgb8(v: f32) -> u32 {
    let x = clamp(v, 0.0, 1.0);
    var e: f32;
    if (x <= 0.0031308) {
        e = 12.92 * x;
    } else {
        e = 1.055 * pow(x, 1.0 / 2.4) - 0.055;
    }
    return u32(e * 255.0 + 0.5);
}

// The blurred halation grid (b0 from word q.src) at grid position (gx, gy), bilinear, edges held.
fn halo(c: u32, gx: f32, gy: f32) -> f32 {
    let lw = p.ow / G;
    let lh = p.oh / G;
    let fx = clamp(gx, 0.0, f32(lw - 1u));
    let fy = clamp(gy, 0.0, f32(lh - 1u));
    let x0 = u32(floor(fx));
    let y0 = u32(floor(fy));
    let x1 = min(x0 + 1u, lw - 1u);
    let y1 = min(y0 + 1u, lh - 1u);
    let ax = fx - f32(x0);
    let ay = fy - f32(y0);
    let o = q.src + c * lh * lw;
    let v00 = bitcast<f32>(b0[o + y0 * lw + x0]);
    let v10 = bitcast<f32>(b0[o + y0 * lw + x1]);
    let v01 = bitcast<f32>(b0[o + y1 * lw + x0]);
    let v11 = bitcast<f32>(b0[o + y1 * lw + x1]);
    return (v00 * (1.0 - ax) + v10 * ax) * (1.0 - ay) + (v01 * (1.0 - ax) + v11 * ax) * ay;
}

// The glow's column pass, the glow and halation mixed in, the display mapping: b0 = temporary (rows blurred, from
// word q.dst) and the halation grid (from word q.src), b1 = light (slice q.win), b2 = RGBA8 words (slice q.win, rows
// of p.out_stride); workgroups of 16 x 16 pixels, the column tile and its apron in workgroup memory per channel
@compute @workgroup_size(16, 16, 1)
fn encode(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    let x = wg.x * 16u + lid.x;
    let y = wg.y * 16u + lid.y;
    let xr = min(x, p.ow - 1u);
    let plane = p.ow * p.oh;
    let rr = i32(3u * p.glow_r);
    let y0 = i32(wg.y * 16u) - i32(TA);
    let h = i32(p.oh);
    let inside = x < p.ow && y < p.oh;
    let inner = y >= u32(rr) && y < p.oh - u32(rr);
    let gx = (f32(x) + 0.5) / f32(G) - 0.5;
    let gy = (f32(y) + 0.5) / f32(G) - 0.5;
    var l = vec3<f32>(0.0);
    for (var c = 0u; c < 3u; c++) {
        let col = q.dst + c * plane + xr;
        for (var i = lid.y; i < 16u + 2u * TA; i += 16u) {
            let yy = y0 + i32(i);
            tile[i * 16u + lid.x] = select(0.0, bitcast<f32>(b0[col + u32(clamp(yy, 0, h - 1)) * p.ow]), yy >= 0 && yy < h);
        }
        workgroupBarrier();
        var acc = 0.0;
        let at = i32((lid.y + TA) * 16u + lid.x);
        if (inner) {
            for (var d = -rr; d <= rr; d++) {
                acc += sf(p.off_glow + u32(d + rr)) * tile[u32(at + d * 16)];
            }
        } else {
            for (var d = -rr; d <= rr; d++) {
                acc += gw(min(y, p.oh - 1u), p.oh, d) * tile[u32(at + d * 16)];
            }
        }
        workgroupBarrier();
        if (inside) {
            var v = (1.0 - q.g) * bitcast<f32>(b1[(q.win * 3u + c) * plane + y * p.ow + x]) + q.g * acc;
            if (q.h > 0.0) {
                v = (1.0 - q.h) * v + q.h * halo(c, gx, gy);
            }
            l[c] = v;
        }
    }
    if (!inside) {
        return;
    }
    l *= q.gain;
    var a = 1.0;
    let corner = p.corner * f32(p.oh);
    if (corner > 0.0) {
        let cx = min(f32(x) + 0.5, f32(p.ow) - f32(x) - 0.5);
        let cy = min(f32(y) + 0.5, f32(p.oh) - f32(y) - 0.5);
        if (cx < corner && cy < corner) {
            let d = sqrt((corner - cx) * (corner - cx) + (corner - cy) * (corner - cy));
            a = clamp(corner - d + 0.5, 0.0, 1.0);
        }
    }
    let r = srgb8(tone(dot(p.m0.xyz, l)) * a);
    let g = srgb8(tone(dot(p.m1.xyz, l)) * a);
    let b = srgb8(tone(dot(p.m2.xyz, l)) * a);
    b2[q.win * p.out_stride * p.oh + y * p.out_stride + x] = 0xFF000000u | (b << 16u) | (g << 8u) | r;
}
