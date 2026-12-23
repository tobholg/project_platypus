// The surface's ranges, lit by the hour (crates/backdrop terrain.rs: what a
// texel holds; `terrain::shade` does the same on the CPU for stills). A
// texel: its face's normal (x, y; z toward the viewer follows), its
// material, a crest or edge, a rock's stroke, how high up the range. The
// light: toward the sun or moon, its colour, the ambient, how bright a
// crest facing it lights up; the sky's colour to fade into. In the looks'
// colours (sRGB), out linear; the light overlay grades it after.
#import bevy_sprite::mesh2d_vertex_output::VertexOutput

struct Range {
    // xyz toward the light; w how bright a crest catches it.
    to: vec4<f32>,
    // rgb the light; w the tile's alpha.
    color: vec4<f32>,
    // rgb the ambient; w the layer's share of the haze.
    ambient: vec4<f32>,
    // rgb what distance fades into (the sky); w the mist at its feet.
    haze: vec4<f32>,
    // rgb rock; w the feet's row (a share of the strip from its top).
    rock: vec4<f32>,
    // rgb snow; w how wide the dither where one tone meets the next.
    snow: vec4<f32>,
    // rgb scrub; w the tile's first column, mod 4 (the dither's phase).
    scrub: vec4<f32>,
    // rgb the sun's (or moon's) glow; w its strength.
    glow: vec4<f32>,
    // xy the disc's world position; z how far its glow reaches.
    // w is zero on land, 1..256 for the open sea's reflection phase.
    sun: vec4<f32>,
    projection: vec4<f32>,
    shadow: array<vec4<f32>, 8>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> r: Range;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var data: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var data_sampler: sampler;

fn bayer(x: u32, y: u32) -> f32 {
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[(y & 3u) * 4u + (x & 3u)] + 0.5) / 16.0;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// The shadow climbs a slope toward its sunlit side. Vary its reach
// across folds and leave the sky haze and indirect skylight intact.
fn sunlight(x: f32, height: f32, up: f32) -> f32 {
    if (r.projection.y <= 0.0) { return 1.0; }
    let relief = clamp(height * 0.38 + 13.0 * up, -42.0, 42.0);
    let u = clamp(r.projection.x + (x + r.projection.z * relief) * r.projection.w, 0.0, 30.999);
    let i = u32(u);
    let a = r.shadow[i / 4u][i % 4u];
    let b = r.shadow[(i + 1u) / 4u][(i + 1u) % 4u];
    return 1.0 - 0.42 * r.projection.y * mix(a, b, fract(u));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(data));
    let tc = vec2<i32>(clamp(floor(in.uv * size), vec2<f32>(0.0), size - 1.0));
    let p = textureLoad(data, tc, 0);
    if (p.a < 0.5) {
        discard;
    }
    let raw = vec4<u32>(round(p * 255.0));
    let nx = f32(raw.x) / 255.0 * 2.0 - 1.0;
    let ny = f32(raw.y) / 255.0 * 2.0 - 1.0;
    let n = vec3<f32>(nx, ny, -sqrt(max(0.0, 1.0 - nx * nx - ny * ny)));
    let bits = raw.z;
    let mat = bits & 3u;
    let crest = (bits & 4u) != 0u;
    let stroke = (bits & 8u) != 0u;
    let up = f32(bits >> 4u) / 15.0;
    // The light on the face, stepped into a few flat tones, dithered only
    // where one meets the next.
    let d = bayer(u32(tc.x) + u32(r.scrub.w), u32(tc.y));
    let h = size.y;
    let foot = r.rock.w * h;
    let mist = smoothstep(foot - h * 0.15, foot + h * 0.1, f32(tc.y));
    let direct = sunlight(f32(tc.x) + 0.5, foot - f32(tc.y), up);
    // A decoration (crest and stroke both: a flower, a mushroom's cap or
    // stem): its own colour, lit a little.
    if (crest && stroke) {
        var deco = array<vec3<f32>, 5>(vec3<f32>(0.95, 0.96, 0.92), vec3<f32>(0.98, 0.86, 0.36), vec3<f32>(0.78, 0.22, 0.16), vec3<f32>(0.95, 0.45, 0.32), vec3<f32>(0.9, 0.84, 0.72));
        let k = min(u32(round(up * 15.0)), 4u);
        var dc = deco[k] * (r.ambient.rgb * 0.7 + r.color.rgb * direct * 0.55);
        dc = mix(dc, r.haze.rgb, r.ambient.w);
        return vec4<f32>(to_linear(clamp(dc, vec3<f32>(0.0), vec3<f32>(1.0))), r.color.w);
    }
    // The river holds a dark reflection at the bank and a broken glint in open water.
    if (mat == 3u) {
        var w = mix(vec3<f32>(0.19, 0.33, 0.35), r.haze.rgb, 0.22 + 0.76 * up);
        if (crest) {
            w = mix(w, r.color.rgb, 0.54 * direct);
        }
        w = mix(w, r.haze.rgb, r.ambient.w + (1.0 - r.ambient.w) * r.haze.w * mist * 0.7);
        let far = length(in.world_position.xy - r.sun.xy) / max(r.sun.z, 1.0);
        w = mix(w, r.glow.rgb, exp(-far * far * 2.0) * r.glow.w * direct * 0.5);
        return vec4<f32>(to_linear(clamp(w, vec3<f32>(0.0), vec3<f32>(1.0))), r.color.w);
    }
    let facing = max(dot(n, r.to.xyz), 0.0);
    let lam = min(floor(facing * 5.0 + 0.5 + 0.5 * r.snow.w * (d - 0.5)) / 5.0, 1.0);
    var albedo = r.rock.rgb;
    if (mat == 1u) {
        albedo = r.snow.rgb;
    } else if (mat == 2u) {
        albedo = r.scrub.rgb;
    }
    // (The lower slopes darker: the light grazes up high.)
    let low = 0.62 + 0.38 * up;
    var c = albedo * (r.ambient.rgb + r.color.rgb * direct * lam * 0.95) * low;
    if (r.sun.w > 0.0 && mat == 1u) {
        // Ocean foam. Stagger the broken glints by row so adjacent
        // strips meet, and concentrate the reflection beneath the disc.
        let across = (in.world_position.x - r.sun.x) / max(r.sun.z, 1.0);
        let phase = (r.sun.w - 1.0) * 0.39269908 + f32(tc.y) * 5.34;
        let gleam = smoothstep(-0.3, 0.92, sin(phase + across * 13.0));
        let path = exp(-across * across * 8.0);
        c = mix(c * (0.76 + 0.18 * gleam), r.color.rgb, direct * path * gleam * 0.8);
    }
    if (crest) {
        // A smooth pasture can have a whole field of upward-facing
        // samples. Keep the bright dawn rim on its skyline alone.
        var rim = r.to.w * smoothstep(0.2, 0.52, facing);
        if (mat == 0u && r.snow.w < 0.5 && tc.y > 0) {
            let above = textureLoad(data, tc - vec2<i32>(0, 1), 0);
            rim *= 1.0 - 0.86 * above.a;
        }
        c = c * (1.0 - 0.35 * rim) + r.color.rgb * direct * 0.79 * rim;
    }
    if (stroke) {
        c = c * 0.55;
    }
    c = mix(c, r.haze.rgb, r.ambient.w + (1.0 - r.ambient.w) * r.haze.w * mist * 0.7);
    // Near the sun, its glow over the ranges (in steps, as the sky's).
    let far = length(in.world_position.xy - r.sun.xy) / max(r.sun.z, 1.0);
    let g = exp(-far * far * 2.0) * r.glow.w * 0.35;
    c = mix(c, r.glow.rgb, floor(g * 6.0 + 0.25 + 0.5 * d) / 6.0);
    return vec4<f32>(to_linear(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0))), r.color.w);
}
