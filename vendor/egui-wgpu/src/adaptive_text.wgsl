@group(2) @binding(0) var ink_map: texture_2d<f32>;
@group(2) @binding(1) var ink_surface: texture_2d<f32>;

fn original_paint(input: VertexOutput) -> vec4<f32> {
    let u = input.tex_coord.x;
    let uv = vec2<f32>(select(abs(u), u + 3.0, u < -1.5), input.tex_coord.y);
    return gamma_from_linear_rgba(textureSample(r_tex_color, r_tex_sampler, uv));
}

fn substrate(input: VertexOutput) -> vec4<f32> {
    let paint = input.color * original_paint(input);
    return select(paint, vec4<f32>(0.0), input.tex_coord.x < 0.0);
}

fn toolbar_color(input: VertexOutput, source: vec3<f32>, decision: f32, linear_surface: bool) -> vec3<f32> {
    let dark = decision > 0.5;
    let spread = max(max(source.r,source.g),source.b) - min(min(source.r,source.g),source.b);
    if spread < 0.075 {
        return select(vec3<f32>(0.965,0.975,0.99), vec3<f32>(0.075,0.085,0.10), dark);
    }
    // Preserve the selected tool's own hue. Adjust only as far as necessary
    // for the button's real composited background (WCAG non-text contrast).
    let rgba = textureLoad(ink_surface, vec2<i32>(input.position.xy), 0);
    let rgb = clamp(rgba.rgb / max(rgba.a,0.001), vec3<f32>(0.0), vec3<f32>(1.0));
    let weights = vec3<f32>(0.2126,0.7152,0.0722);
    let base = dot(select(linear_from_gamma_rgb(rgb),rgb,linear_surface),weights);
    let accent = linear_from_gamma_rgb(source);
    let lum = dot(accent,weights);
    let required = 3.5;
    if max(lum+0.05,base+0.05) >= required * min(lum+0.05,base+0.05) { return source; }
    if dark {
        let ink_luminance = max(0.0,(base+0.05)/required-0.05);
        return gamma_from_linear_rgb(accent * clamp(ink_luminance/max(lum,0.001),0.0,1.0));
    }
    let ink_luminance = min(1.0,required*(base+0.05)-0.05);
    return gamma_from_linear_rgb(mix(accent,vec3<f32>(1.0),clamp((ink_luminance-lum)/max(0.001,1.0-lum),0.0,1.0)));
}

fn lettering(input: VertexOutput, linear_surface: bool) -> vec4<f32> {
    let paint = original_paint(input);
    if input.tex_coord.x >= 0.0 { return input.color * paint; }
    let cell = vec2<i32>(input.position.xy) / 4;
    let decision = textureLoad(ink_map, cell, 0).r;
    if decision > 0.44 && decision < 0.56 { return input.color * paint; }
    let original = input.color.rgb / max(input.color.a, 0.001);
    if input.tex_coord.x < -1.5 {
        let alpha = input.color.a * paint.a;
        return vec4<f32>(toolbar_color(input, original, decision, linear_surface) * alpha, alpha);
    }
    let high = max(max(original.r, original.g), original.b);
    let low = min(min(original.r, original.g), original.b);
    let secondary = 1.0 - clamp(abs(2.0 * dot(original, vec3<f32>(0.213,0.715,0.072)) - 1.0), 0.0, 1.0);
    let hue = (original - vec3<f32>(low)) / max(0.001, high - low);
    let accent = smoothstep(0.10, 0.26, high - low);
    let paper_ink = mix(vec3<f32>(0.025,0.036,0.051) + 0.12 * secondary, hue * 0.26, accent);
    let night_ink = mix(vec3<f32>(0.992,0.994,1.0) - 0.075 * secondary, 0.76 + hue * 0.24, accent);
    return vec4<f32>(select(night_ink, paper_ink, decision > 0.5) * input.color.a, input.color.a) * paint;
}

@fragment fn substrate_gamma(i: VertexOutput) -> @location(0) vec4<f32> { return substrate(i); }
@fragment fn substrate_linear(i: VertexOutput) -> @location(0) vec4<f32> {
    let rgba = substrate(i); return vec4<f32>(linear_from_gamma_rgb(rgba.rgb), rgba.a);
}
@fragment fn lettering_gamma(i: VertexOutput) -> @location(0) vec4<f32> { return lettering(i,false); }
@fragment fn lettering_linear(i: VertexOutput) -> @location(0) vec4<f32> {
    let rgba = lettering(i,true); return vec4<f32>(linear_from_gamma_rgb(rgba.rgb), rgba.a);
}
