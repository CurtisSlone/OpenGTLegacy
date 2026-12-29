// The 2D overlay (overlay.rs): screen-space quads with the PS1's 2D rules. Texture coordinates are in texels and
// read by exact fetch (the texel under the pixel's center); alpha 0 = texel 0 (not drawn), alpha 128 = the STP bit,
// 255 = opaque; color x texel / 128.

struct Screen {
    // x, y: the target's size in pixels
    size: vec4<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var tex: texture_2d<f32>;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // rgb: the corner color; a: 1 textured, 0 untextured
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    let ndc = vec2<f32>(v.pos.x / screen.size.x * 2.0 - 1.0, 1.0 - v.pos.y / screen.size.y * 2.0);
    o.pos = vec4<f32>(ndc, 0.0, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

// The texel under the pixel (clamped to the texture).
fn texel(uv: vec2<f32>) -> vec4<f32> {
    let dims = vec2<i32>(textureDimensions(tex, 0));
    let p = clamp(vec2<i32>(floor(uv)), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    return textureLoad(tex, p, 0);
}

// 0: transparent, 1: STP, 2: opaque
fn kind(a: f32) -> i32 {
    if (a < 0.25) {
        return 0;
    }
    if (a < 0.75) {
        return 1;
    }
    return 2;
}

fn shade(t: vec4<f32>, c: vec4<f32>) -> vec4<f32> {
    // color x texel / 128 (the corner color stored as u8 / 255)
    return vec4<f32>(min(t.rgb * c.rgb * (255.0 / 128.0), vec3<f32>(1.0)), 1.0);
}

// An opaque quad: every texel but texel 0.
@fragment
fn fs_all(i: VsOut) -> @location(0) vec4<f32> {
    if (i.color.a < 0.5) {
        return vec4<f32>(i.color.rgb, 1.0);
    }
    let t = texel(i.uv);
    if (kind(t.a) == 0) {
        discard;
    }
    return shade(t, i.color);
}

// A semi-transparent textured quad's first draw: its texels without the STP bit, opaque.
@fragment
fn fs_solid(i: VsOut) -> @location(0) vec4<f32> {
    if (i.color.a < 0.5) {
        discard;
    }
    let t = texel(i.uv);
    if (kind(t.a) != 2) {
        discard;
    }
    return shade(t, i.color);
}

// A semi-transparent quad's blended draw: its STP texels (all of it when untextured).
@fragment
fn fs_stp(i: VsOut) -> @location(0) vec4<f32> {
    if (i.color.a < 0.5) {
        return vec4<f32>(i.color.rgb, 1.0);
    }
    let t = texel(i.uv);
    if (kind(t.a) != 1) {
        discard;
    }
    return shade(t, i.color);
}

// A smooth quad (textured, `BlendMode::Alpha`): the texture read with bilinear filtering (texel centers at
// half-texel coordinates, edges clamped) and blended by the texel's alpha (straight alpha): antialiased text atlases
// and photographs. Drawn at one texel a pixel, it reads every texel as it is.
@fragment
fn fs_smooth(i: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(tex, 0));
    let hi = dims - vec2<i32>(1, 1);
    let p = i.uv - vec2<f32>(0.5, 0.5);
    let f = fract(p);
    let b = vec2<i32>(floor(p));
    let t00 = textureLoad(tex, clamp(b, vec2<i32>(0, 0), hi), 0);
    let t10 = textureLoad(tex, clamp(b + vec2<i32>(1, 0), vec2<i32>(0, 0), hi), 0);
    let t01 = textureLoad(tex, clamp(b + vec2<i32>(0, 1), vec2<i32>(0, 0), hi), 0);
    let t11 = textureLoad(tex, clamp(b + vec2<i32>(1, 1), vec2<i32>(0, 0), hi), 0);
    // premultiplied while filtering, so a transparent texel's color does not bleed in
    let pm = mix(
        mix(vec4<f32>(t00.rgb * t00.a, t00.a), vec4<f32>(t10.rgb * t10.a, t10.a), f.x),
        mix(vec4<f32>(t01.rgb * t01.a, t01.a), vec4<f32>(t11.rgb * t11.a, t11.a), f.x),
        f.y,
    );
    if (pm.a <= 0.0) {
        discard;
    }
    let rgb = pm.rgb / pm.a;
    return vec4<f32>(min(rgb * i.color.rgb * (255.0 / 128.0), vec3<f32>(1.0)), pm.a);
}

// A crisp quad (textured, `BlendMode::Premultiplied`): exact texel fetch like the PS1 passes, blended by the
// texel's alpha (straight alpha in the texture, premultiplied here): pixel art with see-through texels.
@fragment
fn fs_crisp(i: VsOut) -> @location(0) vec4<f32> {
    let t = texel(i.uv);
    if (t.a <= 0.0) {
        discard;
    }
    let rgb = min(t.rgb * i.color.rgb * (255.0 / 128.0), vec3<f32>(1.0));
    return vec4<f32>(rgb * t.a, t.a);
}
