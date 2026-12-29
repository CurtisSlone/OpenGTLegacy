// engine-render: the picture's passes around the mesh draw (G3c, PictureLook), carried from legacy gt2r-scene's
// fs_clear (horizon fills), fs_sun (sky glow), post.wgsl (bloom), flare.wgsl (lens flare) and the 4 x 4 dither:
//   fs_horizon   the fills above and below the horizon (first, in the mesh pass)
//   fs_sky       the glow toward the sky's light, screen-blended over the backdrop (in the mesh pass, after it)
//   fs_bright    the picture -> 1/4 of the output's size: the bright part of each 4 x 4 block (bloom)
//   fs_down      1/4 -> 1/8
//   fs_blur_h/v  a 9-tap Gaussian
//   fs_state     the flare spot's visible share, eased into a 1 x 1 state
//   fs_compose   the picture + bloom + flare, dithered to 8 bits
//   fs_resolve   the 8-bit picture box-averaged to the output's size (when no CRT runs)

struct U {
    // NDC (x, y, 1, 0) -> the view ray in world
    ray: mat4x4<f32>,
    // the world's view-projection (the flare spot)
    view_proj: mat4x4<f32>,
    // rgb above, w 1 when the horizon split is drawn
    above: vec4<f32>,
    below: vec4<f32>,
    // sky glow: xyz toward the light, w the halo's peak
    sky_dir: vec4<f32>,
    // rgb the light's color, w the wide glow's peak
    sky_color: vec4<f32>,
    // x the horizon gradient, y 1 = dither the glow
    sky_more: vec4<f32>,
    // bloom: x threshold, y knee, z strength at 1/4, w at 1/8
    bloom: vec4<f32>,
    // x the sky's weight in the bright pass, y 1 = bloom on, z 1 = dither the picture, w the picture's aspect
    misc: vec4<f32>,
    // flare: xyz toward the spot, w strength (0: none)
    flare_dir: vec4<f32>,
    // rgb the flare's color
    flare_color: vec4<f32>,
    // xy the output's size (pixels; fs_resolve)
    out_size: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var ta: texture_2d<f32>;
@group(0) @binding(2) var tb: texture_2d<f32>;
@group(0) @binding(3) var tc: texture_2d<f32>;
@group(0) @binding(4) var depth: texture_2d<f32>;
@group(0) @binding(5) var samp: sampler;
// the depth read as an unfilterable float texture (GL has no texel load from a depth texture)
fn depth_at(p: vec2<i32>) -> f32 {
    return textureLoad(depth, p, 0).r;
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) ndc: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) k: u32) -> VOut {
    let x = f32(i32(k & 1u) * 4 - 1);
    let y = f32(i32(k >> 1u) * 4 - 1);
    var o: VOut;
    o.pos = vec4<f32>(x, y, 0.0, 1.0);
    o.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    o.ndc = vec2<f32>(x, y);
    return o;
}

fn view_ray(ndc: vec2<f32>) -> vec3<f32> {
    return normalize((u.ray * vec4<f32>(ndc, 1.0, 0.0)).xyz);
}

// 4 x 4 ordered dither, +-0.5 of an 8-bit step
fn dither8(p: vec2<f32>) -> f32 {
    let x = u32(p.x) & 3u;
    let y = u32(p.y) & 3u;
    var b = array<u32, 16>(0u, 8u, 2u, 10u, 12u, 4u, 14u, 6u, 3u, 11u, 1u, 9u, 15u, 7u, 13u, 5u);
    return ((f32(b[y * 4u + x]) + 0.5) / 16.0 - 0.5) / 255.0;
}

// The fills above and below the horizon (GT1 / GT2 draw two flat quads split at the horizon's line on screen).
@fragment
fn fs_horizon(i: VOut) -> @location(0) vec4<f32> {
    let w = view_ray(i.ndc);
    // alpha 0: the fills are no light (the picture's alpha is its light mark, POPFIX)
    return vec4<f32>(select(u.below.rgb, u.above.rgb, w.y >= 0.0), 0.0);
}

// The sky glow: a tight halo and a wide glow round the light, a gradient toward the
// horizon on its side; above the horizon only; "screen" blended (the pipeline's blend: B + F (1 - B)).
@fragment
fn fs_sky(i: VOut) -> @location(0) vec4<f32> {
    let w = view_ray(i.ndc);
    let s = u.sky_dir.xyz;
    let c = max(dot(w, s), 0.0);
    let above = smoothstep(-0.01, 0.08, w.y);
    let halo = u.sky_dir.w * pow(c, 160.0);
    let glow = u.sky_color.w * pow(c, 6.0);
    let hl = length(w.xz) * length(s.xz);
    let side = select(0.0, max(dot(w.xz, s.xz) / max(hl, 1e-4), 0.0), hl > 1e-4);
    let grad = u.sky_more.x * (1.0 - smoothstep(0.0, 0.55, w.y)) * (0.35 + 0.65 * side);
    let g = clamp((halo + glow + grad) * above, 0.0, 1.0);
    var o = u.sky_color.rgb * g;
    if (u.sky_more.y > 0.5 && g > 1.0 / 255.0) {
        o = max(o + vec3<f32>(dither8(i.pos.xy)), vec3<f32>(0.0));
    }
    return vec4<f32>(o, 1.0);
}

// The picture's pixel saturated at 0..1: the picture is float (GT4's course colors reach about 2.0) but legacy draws
// into 8 bits (gt2r-scene render.rs COLOUR_FORMAT Rgba8Unorm), so its bloom and compose see at most 1.0 (RENDERFIX).
fn picture(p: vec2<i32>) -> vec3<f32> {
    return clamp(textureLoad(ta, p, 0).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

// What of a pixel glows: nothing below the threshold, a smooth knee, then
// all of it; the sky (nothing drawn in the scene layer: depth 0) gives misc.x of it (its glow is the sky glow's).
// POPFIX (one rule, every title): only light glows. A scene pixel gives as much as its light mark `light` (the
// picture's alpha, which only the additive passes write: lamp glows, light sprites, sheen), so a lit or pre-lit
// surface never glows however white it is (a white sign keeps no halo).
fn bright(c: vec3<f32>, sky: bool, light: f32) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let k = smoothstep(u.bloom.x, u.bloom.x + u.bloom.y, l);
    return c * k * select(clamp(light, 0.0, 1.0), u.misc.x, sky);
}

// One of legacy's prefilter taps: the picture over output pixels [a, b),
// box-averaged from the internal picture (its pixels
// saturated, `picture`; at most 10 x 10 of them, the share each covers as its weight), and whether all of it is
// sky; the light mark averaged the same way ([`light_of`]).
fn quad(a: vec2<f32>, b: vec2<f32>, dims: vec2<i32>) -> vec4<f32> {
    let k = vec2<f32>(dims) / max(u.out_size.xy, vec2<f32>(1.0));
    let p0 = a * k;
    let p1 = b * k;
    let n = min(vec2<i32>(ceil(p1) - floor(p0)), vec2<i32>(10));
    var s = vec3<f32>(0.0);
    var wsum = 0.0;
    var sky = true;
    for (var y = 0; y < n.y; y++) {
        for (var x = 0; x < n.x; x++) {
            let p = vec2<i32>(floor(p0)) + vec2<i32>(x, y);
            let lo = max(vec2<f32>(p), p0);
            let hi = min(vec2<f32>(p) + vec2<f32>(1.0), p1);
            let wt = max(hi.x - lo.x, 0.0) * max(hi.y - lo.y, 0.0);
            if (wt > 0.0) {
                let q = clamp(p, vec2<i32>(0), dims - vec2<i32>(1));
                s += picture(q) * wt;
                wsum += wt;
                sky = sky && depth_at(q) <= 0.0;
            }
        }
    }
    return vec4<f32>(s / max(wsum, 1e-6), select(0.0, 1.0, sky));
}

// The picture -> 1/4 of the output's size: the 4 x 4 output pixels of the block as four
// 2 x 2 averages, the brightest kept less 3/4 of
// their mean (a lamp head keeps its brightness; a block bright all over gives a quarter: its glow stays a rim). The
// same on any internal scale (2x software, 4x hardware): the taps are in output pixels.
// The light mark (the picture's alpha, POPFIX) over output pixels [a, b): its largest value there (a lamp's glow
// keeps its mark at the edge of a tap).
fn light_of(a: vec2<f32>, b: vec2<f32>, dims: vec2<i32>) -> f32 {
    let k = vec2<f32>(dims) / max(u.out_size.xy, vec2<f32>(1.0));
    let p0 = a * k;
    let p1 = b * k;
    let n = min(vec2<i32>(ceil(p1) - floor(p0)), vec2<i32>(10));
    var m = 0.0;
    for (var y = 0; y < n.y; y++) {
        for (var x = 0; x < n.x; x++) {
            let q = clamp(vec2<i32>(floor(p0)) + vec2<i32>(x, y), vec2<i32>(0), dims - vec2<i32>(1));
            m = max(m, textureLoad(ta, q, 0).a);
        }
    }
    return m;
}

@fragment
fn fs_bright(i: VOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(ta));
    let base = floor(i.pos.xy) * 4.0;
    var m = vec3<f32>(0.0);
    var a = vec3<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let o = base + vec2<f32>(f32(k & 1), f32(k >> 1u)) * 2.0;
        let t = quad(o, o + vec2<f32>(2.0), dims);
        let c = bright(t.rgb, t.a > 0.5, light_of(o, o + vec2<f32>(2.0), dims));
        m = max(m, c);
        a += c * 0.25;
    }
    return vec4<f32>(max(m - 0.75 * a, vec3<f32>(0.0)), 1.0);
}

// Halve (four bilinear taps one source texel off the center: a tent over 4 x 4).
@fragment
fn fs_down(i: VOut) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(ta));
    var s = vec3<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let o = vec2<f32>(f32(k & 1) * 2.0 - 1.0, f32(k >> 1u) * 2.0 - 1.0) * t;
        s += textureSampleLevel(ta, samp, i.uv + o, 0.0).rgb;
    }
    return vec4<f32>(s * 0.25, 1.0);
}

// 9-tap Gaussian (sigma ~2 texels) in 5 bilinear fetches.
fn blur(uv: vec2<f32>, dir: vec2<f32>) -> vec4<f32> {
    let t = dir / vec2<f32>(textureDimensions(ta));
    var s = textureSampleLevel(ta, samp, uv, 0.0).rgb * 0.2270270270;
    s += textureSampleLevel(ta, samp, uv + t * 1.3846153846, 0.0).rgb * 0.3162162162;
    s += textureSampleLevel(ta, samp, uv - t * 1.3846153846, 0.0).rgb * 0.3162162162;
    s += textureSampleLevel(ta, samp, uv + t * 3.2307692308, 0.0).rgb * 0.0702702703;
    s += textureSampleLevel(ta, samp, uv - t * 3.2307692308, 0.0).rgb * 0.0702702703;
    return vec4<f32>(s, 1.0);
}

@fragment
fn fs_blur_h(i: VOut) -> @location(0) vec4<f32> {
    return blur(i.uv, vec2<f32>(1.0, 0.0));
}

@fragment
fn fs_blur_v(i: VOut) -> @location(0) vec4<f32> {
    return blur(i.uv, vec2<f32>(0.0, 1.0));
}

// The flare spot on screen: (ndc x, ndc y, 1 when in front of the camera).
fn spot() -> vec3<f32> {
    let c = u.view_proj * vec4<f32>(u.flare_dir.xyz, 0.0);
    if (c.w <= 1e-6) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    return vec3<f32>(c.xy / c.w, 1.0);
}

// The spot's visible share: 24 points of a disc round it (a Vogel spiral, radius 1.2%
// of the height) where nothing of the scene layer is drawn (depth 0: the sky), points outside the picture counting
// as covered. The pipeline blends it into the state with the constant 0.25 (the easing).
@fragment
fn fs_state(i: VOut) -> @location(0) vec4<f32> {
    let s = spot();
    if (s.z < 0.5 || u.flare_dir.w <= 0.0) {
        return vec4<f32>(0.0);
    }
    let dims = vec2<f32>(textureDimensions(depth));
    let c = vec2<f32>(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5);
    let rad = vec2<f32>(0.012 * dims.y / dims.x, 0.012);
    var n = 0.0;
    for (var k = 0; k < 24; k++) {
        let r = sqrt((f32(k) + 0.5) / 24.0);
        let a = f32(k) * 2.39996323;
        let q = c + vec2<f32>(cos(a), sin(a)) * r * rad;
        if (all(q >= vec2<f32>(0.0)) && all(q < vec2<f32>(1.0))) {
            let px = clamp(vec2<i32>(q * dims), vec2<i32>(0), vec2<i32>(dims) - vec2<i32>(1));
            if (depth_at(px) <= 0.0) {
                n += 1.0;
            }
        }
    }
    return vec4<f32>(n / 24.0);
}

fn ghost(q: vec2<f32>, c: vec2<f32>, r: f32) -> f32 {
    let d = length(q - c) / r;
    return (1.0 - smoothstep(0.65, 1.0, d)) * (0.55 + 0.45 * smoothstep(0.2, 0.95, d));
}

// The lens flare: a halo, a ring, a streak and six ghosts on the line through the
// center; faded at the edges; capped at a fifth of white.
fn flare(uv: vec2<f32>) -> vec3<f32> {
    if (u.flare_dir.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    let s3 = spot();
    let state = textureLoad(tc, vec2<i32>(0, 0), 0).r;
    let vis = clamp((state - 0.02) / 0.98, 0.0, 1.0);
    let edge = smoothstep(0.0, 0.25, 1.0 - max(abs(s3.x), abs(s3.y)));
    let k = vis * edge * s3.z;
    if (k <= 0.002) {
        return vec3<f32>(0.0);
    }
    let asp = u.misc.w;
    let q = vec2<f32>((uv.x * 2.0 - 1.0) * asp, 1.0 - uv.y * 2.0);
    let s = vec2<f32>(s3.x * asp, s3.y);
    var acc = vec3<f32>(0.0);
    let dq = q - s;
    let ds = length(dq);
    acc += vec3<f32>(1.0) * 0.06 * exp(-ds * ds / (0.11 * 0.11));
    acc += vec3<f32>(0.85, 0.92, 1.0) * 0.028 * exp(-pow((ds - 0.30) / 0.022, 2.0));
    acc += vec3<f32>(0.9, 0.95, 1.0) * 0.05 * exp(-dq.y * dq.y / (0.007 * 0.007)) * exp(-abs(dq.x) / 0.28);
    acc += vec3<f32>(1.0, 0.8, 0.5) * 0.060 * ghost(q, s * 0.45, 0.035);
    acc += vec3<f32>(0.6, 1.0, 0.7) * 0.040 * ghost(q, s * -0.20, 0.060);
    acc += vec3<f32>(1.0, 0.75, 0.5) * 0.065 * ghost(q, s * -0.45, 0.025);
    acc += vec3<f32>(0.5, 0.75, 1.0) * 0.032 * ghost(q, s * -0.75, 0.110);
    acc += vec3<f32>(0.85, 0.6, 1.0) * 0.045 * ghost(q, s * -1.10, 0.050);
    acc += vec3<f32>(0.6, 0.85, 1.0) * 0.024 * ghost(q, s * -1.50, 0.160);
    return min(acc * u.flare_color.rgb * u.flare_dir.w * k, vec3<f32>(0.2));
}

// The picture (ta, saturated) + the bloom (tb at 1/4: 0.55, the 1/8 level was added into it)
// + the flare, dithered to 8 bits.
@fragment
fn fs_compose(i: VOut) -> @location(0) vec4<f32> {
    var c = picture(vec2<i32>(i.pos.xy));
    if (u.misc.y > 0.5) {
        c += textureSampleLevel(tb, samp, i.uv, 0.0).rgb;
    }
    c += flare(i.uv);
    if (u.misc.z > 0.5) {
        c += vec3<f32>(dither8(i.pos.xy));
    }
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// The 1/8 level added into the 1/4 one (blend One + One), with the two strengths.
@fragment
fn fs_bloom_mix(i: VOut) -> @location(0) vec4<f32> {
    let a = textureSampleLevel(ta, samp, i.uv, 0.0).rgb * u.bloom.z;
    let b = textureSampleLevel(tb, samp, i.uv, 0.0).rgb * u.bloom.w;
    return vec4<f32>(a + b, 1.0);
}

// The 8-bit picture box-averaged to the output's size (when no CRT runs): the source pixels under the output pixel.
@fragment
fn fs_resolve(i: VOut) -> @location(0) vec4<f32> {
    let sd = vec2<f32>(textureDimensions(ta));
    let k = sd / max(u.out_size.xy, vec2<f32>(1.0));
    let a = floor(i.pos.xy) * k;
    let b = a + k;
    let n = vec2<i32>(ceil(b) - floor(a));
    var s = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var y = 0; y < min(n.y, 8); y++) {
        for (var x = 0; x < min(n.x, 8); x++) {
            let p = vec2<i32>(floor(a)) + vec2<i32>(x, y);
            let lo = max(vec2<f32>(p), a);
            let hi = min(vec2<f32>(p) + vec2<f32>(1.0), b);
            let wt = max(hi.x - lo.x, 0.0) * max(hi.y - lo.y, 0.0);
            s += textureLoad(ta, clamp(p, vec2<i32>(0), vec2<i32>(sd) - vec2<i32>(1)), 0).rgb * wt;
            wsum += wt;
        }
    }
    return vec4<f32>(s / max(wsum, 1e-6), 1.0);
}
