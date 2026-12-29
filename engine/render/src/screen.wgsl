// The screen CRT's last step (CRTALL): the tube's picture, already the window's size, copied into the window's
// image pixel for pixel. `fs_copy` for a plain surface (the bytes as stored), `fs_copy_srgb` for an sRGB one (the
// stored bytes decoded, so the surface's encode gives them back).

@group(0) @binding(0) var src: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) k: u32) -> VOut {
    let x = f32(i32(k & 1u) * 4 - 1);
    let y = f32(i32(k >> 1u) * 4 - 1);
    var o: VOut;
    o.pos = vec4<f32>(x, y, 0.0, 1.0);
    return o;
}

fn texel(p: vec4<f32>) -> vec3<f32> {
    let n = vec2<i32>(textureDimensions(src)) - vec2<i32>(1);
    return textureLoad(src, clamp(vec2<i32>(floor(p.xy)), vec2<i32>(0), n), 0).rgb;
}

@fragment
fn fs_copy(i: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(texel(i.pos), 1.0);
}

@fragment
fn fs_copy_srgb(i: VOut) -> @location(0) vec4<f32> {
    let c = texel(i.pos);
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return vec4<f32>(select(hi, lo, c <= vec3<f32>(0.04045)), 1.0);
}
