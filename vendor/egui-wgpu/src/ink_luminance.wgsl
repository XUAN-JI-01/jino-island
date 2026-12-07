@group(0) @binding(0) var surface: texture_2d<f32>;
@group(0) @binding(1) var history: texture_2d<f32>;

@vertex fn quad(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vertex << 1u) & 2u);
    let y = f32(vertex & 2u);
    return vec4<f32>(2.0 * x - 1.0, 1.0 - 2.0 * y, 0.0, 1.0);
}

fn at(point: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(surface)) - 1;
    return textureLoad(surface, clamp(point, vec2<i32>(0), last), 0);
}

fn choose(cell: vec2<i32>, linear: bool) -> f32 {
    let center = cell * 4 + 2;
    // The substrate already contains the refracted plate, UI fills and panels.
    // A small spatial footprint suppresses subpixel aliasing below small type.
    let rgba = 0.5 * at(center) + 0.125 * (at(center + vec2<i32>(-2,-2)) + at(center + vec2<i32>(2,-2))
        + at(center + vec2<i32>(-2,2)) + at(center + vec2<i32>(2,2)));
    if rgba.a < 0.18 { return 0.5; }
    let rgb = clamp(rgba.rgb / max(rgba.a, 0.001), vec3<f32>(0.0), vec3<f32>(1.0));
    let gamma_to_linear = select(pow((rgb + 0.055) / 1.055, vec3<f32>(2.4)), rgb / 12.92, rgb <= vec3<f32>(0.04045));
    let luminance = dot(select(gamma_to_linear, rgb, linear), vec3<f32>(0.2126,0.7152,0.0722));
    if luminance > 0.193 { return 1.0; }
    if luminance < 0.167 { return 0.0; }
    let previous = textureLoad(history, cell, 0).r;
    if previous < 0.1 || previous > 0.9 { return previous; }
    return select(0.0, 1.0, luminance >= 0.18);
}

@fragment fn from_linear(@builtin(position) p: vec4<f32>) -> @location(0) f32 {
    return choose(vec2<i32>(p.xy), true);
}
@fragment fn from_gamma(@builtin(position) p: vec4<f32>) -> @location(0) f32 {
    return choose(vec2<i32>(p.xy), false);
}
