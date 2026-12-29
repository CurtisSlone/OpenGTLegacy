// engine-render: the one mesh shader. Textured (or a white texel) at the mesh's or a sphere map's coordinates, an
// item's light row on masked texels, base color, vertex color (ignored, modulated, or doubled as the PS1 / GS do),
// tint, an alpha keep range (alpha clip and the PS1 STP split), and the light on lit materials: the plain model
// (light 0 plus ambient, with the material's own terms when it has them; a course material may bring its own light,
// and a ceiling on the lit sum; no fog: SKYLIGHT) or the car model (every light, specular,
// clamp, floor, white vertices only; CARLIGHT2, legacy gt2r-scene scene.wgsl 960-1044); a reflection pass's
// Schlick weight and paint knee; on a car's items the shared coat (COAT: the
// course's sky probe and the live cube, engine_render::probe) and the one highlight limit (engine_render::LIMIT);
// the frame's exposure scales the result (the car model is drawn off it). engine_render::lightmodel and
// engine_render::probe do the same math on the CPU.

struct FrameU {
    view_proj: mat4x4<f32>,
    // world to camera (the sphere map's frame)
    view: mat4x4<f32>,
    eye: vec4<f32>,
    // rgb the ambient, w the car model's floor
    ambient: vec4<f32>,
    // per light three rows: toward it (w 1 when present), its color, its specular color
    lights: array<vec4<f32>, 12>,
    // x: the exposure, y: the night lamps in use, z: the lights present
    grade: vec4<f32>,
    // per lamp: (place, height), (color, fade)
    lamps: array<vec4<f32>, 64>,
    // the coat's maps (COAT): x the sky probe's face size (0: none), y the live cube's (0: none), z 1 / the parallax
    // sphere's radius (0: none)
    env: vec4<f32>,
    // the live cube's center (xyz), w the highlight limit's ceiling
    probe: vec4<f32>,
};

struct ItemU {
    model: mat4x4<f32>,
    tint: vec4<f32>,
    // the light row: rgb its color, a its factor (0: none)
    row: vec4<f32>,
    // x: the screen-door share (1: every pixel; c > 0 keeps thresholds under c, -c the others), y: how much the
    // night lamps light it, z: 1 for a lit car's item (the highlight limit, SKYLIGHT S2)
    door: vec4<f32>,
    // x: the shared coat's strength (0: none), y: how much of the live cube it reads
    coat: vec4<f32>,
};

struct MaterialU {
    base: vec4<f32>,
    // x: the lowest texel alpha kept, y: the highest, z: vertex color mode (0 ignore, 1 modulate, 2 double),
    // w: 1 when lit
    params: vec4<f32>,
    // x: 1 for sphere-map coordinates, y: 1 when light rows apply (a mask is bound), z: 1 with own lit terms,
    // w: the light model (0 plain, 1 car, 2 reflection)
    flags: vec4<f32>,
    // the lit terms (rgb): ambient (w 1: the car model's floor applies), diffuse, emission, specular (w the
    // exponent)
    ambient: vec4<f32>,
    diffuse: vec4<f32>,
    emission: vec4<f32>,
    specular: vec4<f32>,
    // the reflection model: x f0, y 1 with the paint knee, z the paint's vertex color mode
    weight: vec4<f32>,
    // the knee: the luma ramp (x, y), the shoulder, the ceiling; and its cut
    knee: vec4<f32>,
    knee_cut: vec4<f32>,
    // a material's own light (OwnLight::light): toward, color, ambient
    own_toward: vec4<f32>,
    own_light: vec4<f32>,
    own_ambient: vec4<f32>,
    // z: the lit sum's ceiling (0: none), w: 1 with its own light (x, y unused)
    course: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameU;
@group(0) @binding(1) var sky_probe: texture_2d<f32>;
@group(0) @binding(2) var live_cube: texture_2d<f32>;
@group(0) @binding(3) var env_samp: sampler;
@group(1) @binding(0) var<uniform> item: ItemU;
@group(2) @binding(0) var<uniform> mat: MaterialU;
@group(2) @binding(1) var tex: texture_2d<f32>;
@group(2) @binding(2) var samp: sampler;
@group(2) @binding(3) var mask: texture_2d<f32>;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    let w = item.model * vec4<f32>(v.position, 1.0);
    o.world = w.xyz;
    o.clip = frame.view_proj * w;
    o.normal = (item.model * vec4<f32>(v.normal, 0.0)).xyz;
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    // the normal (the vertex's, else the face's), turned toward the camera: the light's and the sphere map's
    let face = cross(dpdx(i.world), dpdy(i.world));
    var n = i.normal;
    if (dot(n, n) < 1e-8) {
        n = face;
    }
    if (dot(n, n) > 1e-12) {
        n = normalize(n);
    }
    // two-sided: the side that faces the camera
    if (dot(n, frame.eye.xyz - i.world) < 0.0) {
        n = -n;
    }
    // sphere-map coordinates from the normal in the camera's frame
    let vn = (frame.view * vec4<f32>(n, 0.0)).xyz;
    var suv = vec2<f32>(0.5 + 0.5 * vn.x, 0.5 - 0.5 * vn.y);
    // a reflection pass (model 2) looks the map up as legacy's world reflection does (gt2r-scene scene.wgsl
    // 788-811, FX_WORLDREFL): the mirror ball's normal that reflects the view, straight back and level in the frame
    // of world up and the camera's heading, into the reflected view ray
    if (u32(mat.flags.w + 0.5) == 2u) {
        let vp = (frame.view * vec4<f32>(i.world, 1.0)).xyz;
        if (dot(vp, vp) > 1e-12 && dot(vn, vn) > 1e-12) {
            let rv = reflect(normalize(vp), normalize(vn));
            let up = normalize((frame.view * vec4<f32>(0.0, 1.0, 0.0, 0.0)).xyz);
            var bk = vec3<f32>(0.0, 0.0, 1.0) - up * up.z;
            if (dot(bk, bk) < 1e-6) {
                bk = vec3<f32>(0.0, -sign(up.z), 0.0);
            }
            bk = normalize(bk);
            let rt = cross(up, bk);
            var hb = vec3<f32>(dot(rv, rt), dot(rv, up), dot(rv, bk)) + vec3<f32>(0.0, 0.0, 1.0);
            if (dot(hb, hb) < 1e-6) {
                hb = vec3<f32>(0.0, -1.0, 0.0);
            }
            hb = normalize(hb);
            suv = vec2<f32>(0.5 + 0.5 * hb.x, 0.5 - 0.5 * hb.y);
        }
    }
    let uv = select(i.uv, suv, mat.flags.x > 0.5);
    // sampled before any discard (uniform control flow)
    var t = textureSample(tex, samp, uv);
    let model = u32(mat.flags.w + 0.5);
    // (a reflection pass's mask slot holds the paint under it, at the mesh's own coordinates)
    let mt = textureSample(mask, samp, select(uv, i.uv, model == 2u));
    let m = mt.r;
    if (t.a < mat.params.x || t.a > mat.params.y) {
        discard;
    }
    // the screen-door fade (an 8 x 8 ordered pattern fixed to the picture's pixels)
    let door = item.door.x;
    if (door < 1.0) {
        let bx = u32(i.clip.x) & 7u;
        let by = u32(i.clip.y) & 7u;
        // the 8 x 8 Bayer index by bit interleaving
        let x1 = bx ^ by;
        let th = (f32(((x1 & 1u) << 5u) | ((by & 1u) << 4u) | ((x1 & 2u) << 2u) | ((by & 2u) << 1u)
            | ((x1 & 4u) >> 1u) | ((by & 4u) >> 2u)) + 0.5) / 64.0;
        if ((door >= 0.0 && th >= door) || (door < 0.0 && th < -door)) {
            discard;
        }
    }
    // the item's light row on the masked texels
    if (mat.flags.y > 0.5) {
        t = vec4<f32>(t.rgb + (item.row.rgb - t.rgb) * (item.row.a * m), t.a);
    }
    var c = t * mat.base;
    let mode = mat.params.z;
    if (mode > 1.5) {
        c = vec4<f32>(c.rgb * i.color.rgb * 2.0, c.a * i.color.a);
    } else if (mode > 0.5) {
        c = c * i.color;
    }
    c = c * item.tint;
    // the night lamps (G3c, legacy lamplight): added on the surface's own color (the texel times the vertex
    // color's hue, not its baked darkness), screen-like so nothing passes white
    let nl = u32(frame.grade.y);
    if (item.door.y > 0.0 && nl > 0u) {
        var sum = vec3<f32>(0.0);
        for (var k = 0u; k < nl; k = k + 1u) {
            let a = frame.lamps[2u * k];
            let lc = frame.lamps[2u * k + 1u];
            let d = i.world - a.xyz;
            let below = -d.y;
            let dist = length(d);
            let h = a.w;
            let reach = clamp(2.6 * h, 8.0, 30.0);
            if (below > 0.0 && dist < reach) {
                var k1 = 1.0;
                if (dist > h) {
                    k1 = (h / dist) * (h / dist);
                }
                k1 = k1 * clamp((reach - dist) / (0.3 * reach), 0.0, 1.0);
                k1 = k1 * smoothstep(0.174, 0.766, below / max(dist, 1e-4));
                let wrap = max((dot(n, -d / max(dist, 1e-4)) + 0.2) / 1.2, 0.0);
                sum = sum + lc.rgb * (k1 * wrap * lc.w);
            }
        }
        var hue = vec3<f32>(1.0);
        if (mode > 0.5) {
            hue = i.color.rgb / max(max(i.color.r, max(i.color.g, i.color.b)), 1e-3);
        }
        let add = min(t.rgb * mat.base.rgb * hue * sum * item.door.y, vec3<f32>(1.0));
        c = vec4<f32>(c.rgb + add * (vec3<f32>(1.0) - c.rgb), c.a);
    }
    let e = max(frame.grade.x, 1e-6);
    if (model == 2u) {
        // the reflection pass: the map times the tint (strength x fade) times the Schlick weight; with the knee,
        // only what the knee adds over the paint under it (drawn additively)
        let f0 = clamp(mat.weight.x, 0.0, 1.0);
        let ct = clamp(dot(n, normalize(frame.eye.xyz - i.world)), 0.0, 1.0);
        let f = f0 + (1.0 - f0) * pow(1.0 - ct, 5.0);
        let fm = f0 + (1.0 - f0) * 0.03125;
        let fres = clamp(f / max(fm, 1e-4), 1.0, 1.6);
        if (mat.weight.y > 0.5) {
            // (in shown units, the frame's exposure applied here: the pass's tint carries the 1 / exposure the
            // car's items take, and the paint under it is the texel times its vertex color as shown)
            let add = c.rgb * fres * e;
            var p = mt.rgb;
            if (mat.weight.z > 1.5) {
                p = p * i.color.rgb * 2.0;
            } else if (mat.weight.z > 0.5) {
                p = p * i.color.rgb;
            }
            p = min(p, vec3<f32>(1.0));
            return vec4<f32>(max(knee(p, add) - p, vec3<f32>(0.0)), c.a);
        }
        c = vec4<f32>(c.rgb * fres, c.a);
    }
    if (mat.params.w > 0.5) {
        let nlights = u32(frame.grade.z + 0.5);
        if (model == 1u) {
            // the car model: in the frame light's units (exposed), the emission
            // divided here, H halfway to the infinite viewer (the camera's back axis)
            let terms = mat.flags.z > 0.5;
            let back = normalize(vec3<f32>(frame.view[0].z, frame.view[1].z, frame.view[2].z));
            var lsum = frame.ambient.rgb;
            if (terms) {
                lsum = mat.emission.rgb / e + mat.ambient.rgb * frame.ambient.rgb;
            }
            var spec = vec3<f32>(0.0);
            for (var k = 0u; k < 4u; k = k + 1u) {
                if (k < nlights) {
                    let lt = normalize(frame.lights[3u * k].xyz);
                    let nl = max(dot(n, lt), 0.0);
                    if (terms) {
                        lsum = lsum + mat.diffuse.rgb * frame.lights[3u * k + 1u].rgb * nl;
                        if (mat.specular.w > 0.0) {
                            let h = normalize(lt + back);
                            let nh = max(dot(n, h), 1e-8);
                            spec = spec + mat.specular.rgb * frame.lights[3u * k + 2u].rgb * pow(nh, mat.specular.w);
                        }
                    } else {
                        lsum = lsum + frame.lights[3u * k + 1u].rgb * nl;
                    }
                }
            }
            // the highlight limit's specular cap: at most SPEC_SHARE of the rest of the sum
            // (a coated item's gloss is the coat: no specular of its own, COAT)
            if (item.door.z > 0.5) {
                spec = min(spec, select(SPEC_SHARE, 0.0, item.coat.x > 0.0) * max(lsum, vec3<f32>(0.0)));
            }
            lsum = lsum + spec;
            let top = select(2.0, 255.0 / 128.0, terms) / e;
            lsum = clamp(lsum, vec3<f32>(0.0), vec3<f32>(top));
            if (!terms || mat.ambient.w > 0.5) {
                lsum = max(lsum, vec3<f32>(frame.ambient.w));
            }
            // only white vertices take the light: a baked vertex color is the light
            var vc = vec3<f32>(1.0);
            if (mode > 1.5) {
                vc = i.color.rgb * 2.0;
            } else if (mode > 0.5) {
                vc = i.color.rgb;
            }
            let wv = clamp((min(min(vc.r, vc.g), vc.b) - 0.98) / 0.02, 0.0, 1.0);
            var kc = mix(vec3<f32>(1.0 / e), lsum, wv);
            // a light mask's keep texels (m 0: GT2's lamp lenses) stay as stored
            if (mat.flags.y > 0.5) {
                kc = mix(vec3<f32>(1.0 / e), kc, m);
            }
            c = vec4<f32>(c.rgb * kc, c.a);
        } else {
            var toward = frame.lights[0].xyz;
            var lc = frame.lights[1].rgb;
            var la = frame.ambient.rgb;
            var ln = n;
            if (mat.course.w > 0.5) {
                // the material's own light, on the vertex normal as stored (else the face's, toward the camera)
                toward = mat.own_toward.xyz;
                lc = mat.own_light.rgb;
                la = mat.own_ambient.rgb;
                if (dot(i.normal, i.normal) > 1e-8) {
                    ln = normalize(i.normal);
                }
            }
            let d = max(dot(ln, normalize(toward)), 0.0);
            var k = la + lc * d;
            if (mat.flags.z > 0.5) {
                k = mat.emission.rgb + mat.ambient.rgb * la + mat.diffuse.rgb * lc * d;
            }
            if (mat.course.z > 0.0) {
                k = clamp(k, vec3<f32>(0.0), vec3<f32>(mat.course.z));
            }
            // a light mask's keep texels (m 0: GT2's lamp lenses) stay as stored
            if (mat.flags.y > 0.5) {
                k = mix(vec3<f32>(1.0), k, m);
            }
            c = vec4<f32>(c.rgb * k, c.a);
        }
    }
    // the shared coat (COAT) and the highlight limit: on lit materials, and on an unlit coated item too (a PS1 car
    // drawn unlit: the menus, a GT1 / GT2 night course), so every car takes the one coat
    if (mat.params.w > 0.5 || item.coat.x > 0.0) {
        // the coat in shown units, the light mask's keep texels left out
        var add = vec3<f32>(0.0);
        if (item.coat.x > 0.0) {
            add = coat(n, i.world) * item.coat.x;
            if (mat.flags.y > 0.5) {
                add = add * m;
            }
        }
        // the highlight limit of a lit car (SKYLIGHT S2): the color as shown, with the coat added, through the paint
        // knee, the keep texels of a light mask as they are: one limit holds paint and coat
        if (item.door.z > 0.5) {
            let shown = c.rgb * e;
            var lim = limit(shown, add);
            if (mat.flags.y > 0.5) {
                lim = mix(shown, lim, m);
            }
            c = vec4<f32>(lim / e, c.a);
        } else {
            c = vec4<f32>(c.rgb + add / e, c.a);
        }
    }
    return vec4<f32>(c.rgb * frame.grade.x, c.a);
}

// the highlight limit's specular share (engine_render::SPEC_SHARE)
const SPEC_SHARE: f32 = 0.25;

// the highlight limit (COAT, engine_render::lightmodel::limit): the coat cut over bright paint (the knee's ramp and
// cut), then each channel eased from the limit's shoulder (frame.env.w) toward its ceiling (frame.probe.w)
fn limit(c: vec3<f32>, add: vec3<f32>) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let b = smoothstep(mat.knee.x, mat.knee.y, l);
    let s = c + add * (1.0 - mat.knee_cut.x * b);
    let t = frame.env.w;
    let r = max(frame.probe.w - t, 1e-3);
    let k = vec3<f32>(t) + r * (vec3<f32>(1.0) - exp(-(s - vec3<f32>(t)) / r));
    return select(s, k, s > vec3<f32>(t));
}

// legacy's paint knee (gt2r-scene scene.wgsl `paint_knee`): on bright paint the reflection is cut and the sum eased
// under the ceiling
fn knee(c: vec3<f32>, add: vec3<f32>) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let b = smoothstep(mat.knee.x, mat.knee.y, l);
    let s = c + add * (1.0 - mat.knee_cut.x * b);
    let t = mat.knee.z;
    let r = max(mat.knee.w - t, 1e-3);
    let k = vec3<f32>(t) + r * (vec3<f32>(1.0) - exp(-(s - vec3<f32>(t)) / r));
    return mix(c + add, select(s, k, s > vec3<f32>(t)), b);
}

// COAT (engine_render::probe): a strip of six square faces of `size` px, face f at x = f x size (forward, up per
// probe::FACES; u right, v down), read at direction d, kept half a texel inside its face
fn strip_uv(d: vec3<f32>, size: f32) -> vec2<f32> {
    let a = abs(d);
    var f = 0u;
    var fw = vec3<f32>(1.0, 0.0, 0.0);
    var up = vec3<f32>(0.0, 1.0, 0.0);
    if (a.x >= a.y && a.x >= a.z) {
        if (d.x < 0.0) {
            f = 1u;
            fw = vec3<f32>(-1.0, 0.0, 0.0);
        }
    } else if (a.y >= a.z) {
        if (d.y >= 0.0) {
            f = 2u;
            fw = vec3<f32>(0.0, 1.0, 0.0);
            up = vec3<f32>(0.0, 0.0, 1.0);
        } else {
            f = 3u;
            fw = vec3<f32>(0.0, -1.0, 0.0);
            up = vec3<f32>(0.0, 0.0, -1.0);
        }
    } else if (d.z >= 0.0) {
        f = 4u;
        fw = vec3<f32>(0.0, 0.0, 1.0);
    } else {
        f = 5u;
        fw = vec3<f32>(0.0, 0.0, -1.0);
    }
    let s = cross(fw, up);
    let mm = max(dot(d, fw), 1e-6);
    let h = 0.5 / max(size, 1.0);
    let u = clamp(0.5 * (dot(d, s) / mm + 1.0), h, 1.0 - h);
    let v = clamp(0.5 * (1.0 - dot(d, up) / mm), h, 1.0 - h);
    return vec2<f32>((f32(f) + u) / 6.0, v);
}

// the coat's constants (engine_render::probe)
const COAT_FACE: f32 = 0.15;
const COAT_EDGE: f32 = 1.2;
const CUBE_SHARE: f32 = 0.65;
const CUBE_FLOOR: f32 = 0.3;
const CUBE_SATURATION: f32 = 0.5;
const CUBE_GAIN: f32 = 1.4;
const CUBE_BLUR: f32 = 0.035;
const CUBE_BLUR_MIX: f32 = 0.5;

// the shared coat (engine_render::probe::coat_add, legacy scene.wgsl 863-910 with CUBEREFL2's "subtle" coat), at
// unit strength, in shown units: the sky probe with the Fresnel clamp(F / F(60), 1, 1.6), the cube (the live cube
// read with parallax and half the soft cone, else the sky probe) processed as legacy's cube with the coat's weight
// mix(0.3, 1.2, (1 - cos)^5), mixed at the cube's share
fn coat(n: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let tv = frame.eye.xyz - world;
    if (dot(tv, tv) < 1e-12 || dot(n, n) < 1e-12) {
        return vec3<f32>(0.0);
    }
    let v = normalize(tv);
    let ct = clamp(dot(n, v), 0.0, 1.0);
    let r = reflect(-v, n);
    var sky = vec3<f32>(0.0);
    if (frame.env.x > 0.5) {
        sky = textureSampleLevel(sky_probe, env_samp, strip_uv(r, frame.env.x), 0.0).rgb;
    }
    var cube = sky;
    let share = item.coat.y;
    if (frame.env.y > 0.5 && share > 0.0) {
        var rw = r;
        // the parallax: the ray leaves the shaded point and meets a sphere round
        // the cube's center; the cube is read toward that hit
        if (frame.env.z > 0.0) {
            let q = (world - frame.probe.xyz) * frame.env.z;
            let b = dot(q, rw);
            let cq = dot(q, q) - 1.0;
            if (cq < 0.0) {
                rw = normalize(q + (-b + sqrt(b * b - cq)) * rw);
            }
        }
        var ax = vec3<f32>(0.0, 1.0, 0.0);
        if (abs(rw.y) > 0.9) {
            ax = vec3<f32>(1.0, 0.0, 0.0);
        }
        let ta = normalize(cross(rw, ax)) * CUBE_BLUR;
        let tb = normalize(cross(rw, ta)) * CUBE_BLUR;
        let sz = frame.env.y;
        let c0 = textureSampleLevel(live_cube, env_samp, strip_uv(rw, sz), 0.0).rgb;
        let cb = (c0 + textureSampleLevel(live_cube, env_samp, strip_uv(rw + ta, sz), 0.0).rgb
            + textureSampleLevel(live_cube, env_samp, strip_uv(rw - ta, sz), 0.0).rgb
            + textureSampleLevel(live_cube, env_samp, strip_uv(rw + tb, sz), 0.0).rgb
            + textureSampleLevel(live_cube, env_samp, strip_uv(rw - tb, sz), 0.0).rgb) * 0.2;
        cube = mix(sky, mix(c0, cb, CUBE_BLUR_MIX), share);
    }
    let cc = cube_processed(cube);
    let w = mix(COAT_FACE, COAT_EDGE, pow(1.0 - ct, 5.0));
    // the sky share through the same processing as the cube (floor, half saturation, gain): dark paint is not lifted
    // by a dim sky's color. One weight for both: a share that stayed whole head-on laid the sky over every panel as a
    // pale film (wax) under a white sky
    return mix(cube_processed(sky), cc, CUBE_SHARE) * w;
}

// legacy's cube processing (CUBEREFL2): luma floor (hue kept), half saturation, gain
fn cube_processed(c: vec3<f32>) -> vec3<f32> {
    let cl = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let ck = max(cl - CUBE_FLOOR, 0.0) / max(cl, 1e-4);
    return min(mix(vec3<f32>(cl), c, CUBE_SATURATION) * ck * CUBE_GAIN, vec3<f32>(1.0));
}
