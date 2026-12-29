// Tool UI meshes (ui.rs): pixels in, texel x vertex color out, premultiplied alpha, colors as stored.

struct Screen {
    // x, y: the target's size in pixels
    size: vec4<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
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
    o.pos = vec4<f32>(v.pos.x / screen.size.x * 2.0 - 1.0, 1.0 - v.pos.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

// The texel times the vertex color (both premultiplied).
@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    return i.color * textureSample(tex, samp, i.uv);
}

// The same with the texel's alpha taken as 1 (a 3D picture read from a target).
@fragment
fn fs_opaque(i: VsOut) -> @location(0) vec4<f32> {
    let t = textureSample(tex, samp, i.uv);
    return i.color * vec4<f32>(t.rgb, 1.0);
}
