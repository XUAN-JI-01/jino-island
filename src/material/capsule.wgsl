// Native island material. Distances and pointer coordinates are physical pixels.
// The host supplies a clean image of the desktop and its exact docked silhouette.

fn capsule_luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

struct ButtonSurface {
    displacement: vec2<f32>,
    reflection: f32,
    shade: f32,
};

fn button_surface(pixel: vec2<f32>, dpi: f32) -> ButtonSurface {
    var surface = ButtonSurface(vec2<f32>(0.0), 0.0, 0.0);
    for (var i = 0u; i < min(16u, frame.count.x); i++) {
        let rect = frame.ctl_rect[i];
        let shape = frame.ctl_shape[i];
        let spring = frame.ctl_spring[i];
        let half_size = rect.zw * 0.5 * spring.z;
        let local = pixel - (rect.xy + rect.zw * 0.5 + spring.xy);
        if (any(abs(local) > half_size + vec2<f32>(dpi))) {
            continue;
        }
        let boundary = rr_sdf(local, half_size, min(shape.x * spring.z, min(half_size.x, half_size.y)));
        let cover = clamp(0.5 - boundary, 0.0, 1.0);
        if (cover > 0.0) {
            let rim = 1.0 - smoothstep(0.0, 1.2 * dpi, -boundary);
            let hover = shape.z;
            let press = shape.w;
            let amount = mix(0.32, 1.0, shape.y) * cover;
            // The same press spring positions the native icon above this little lens.
            surface.displacement = (spring.xy * 0.65 - local * (0.025 + 0.045 * press)) * amount;
            surface.reflection = amount * (0.027 + hover * 0.044 + rim * (0.13 + 0.10 * press));
            surface.shade = amount * (0.038 + 0.055 * press);
        }
    }
    return surface;
}

fn material(input: MaterialIn) -> vec4<f32> {
    let pixel = input.px;
    let body_distance = body_sdf_exact(pixel);
    let badge_half = frame.badge.zw * 0.5;
    let badge_center = frame.badge.xy + badge_half;
    let badge_distance = rr_sdf(pixel-badge_center, badge_half, min(badge_half.x,badge_half.y));
    let on_badge = all(badge_half > vec2f(0.0)) && badge_distance < body_distance;
    var distance = select(body_distance, badge_distance, on_badge);
    var centre = select(frame.body.xy + 0.5 * frame.body.zw, badge_center, on_badge);
    var short_side = select(min(frame.body.z, frame.body.w), 2.0 * min(badge_half.x, badge_half.y), on_badge);
    if (frame.source_disks.x > 0.0) {
        let stride = frame.source_rail.zw;
        let first = frame.source_rail.xy;
        let index = clamp(round(dot(pixel - first, stride) / max(dot(stride, stride), 0.001)), 0.0, frame.source_disks.y);
        let disk_center = first + index * stride;
        let disk_distance = length(pixel - disk_center) - frame.source_disks.x;
        if (disk_distance < distance) {
            distance = disk_distance;
            centre = disk_center;
            short_side = 2.0 * frame.source_disks.x;
        }
    }
    // Take derivatives before clipping so adjacent fragments agree on the edge.
    let gradient = vec2<f32>(dpdx(distance), dpdy(distance));
    let coverage = clamp(0.5 - distance / max(0.8, abs(gradient.x) + abs(gradient.y)), 0.0, 1.0);
    if (coverage == 0.0) {
        return vec4<f32>(0.0);
    }

    let dpi = max(frame.env.z, 0.5);
    let opening = clamp(frame.shape.y, 0.0, 1.0);
    let flex = clamp(frame.motion.z, 0.0, 1.0);
    let bevel = max(1.0, min(0.41 * short_side, (8.5 + 12.0 * opening + 4.0 * flex) * dpi));
    let depth = max(0.0, -distance);
    let bevel_position = clamp(1.0 - depth / bevel, 0.0, 1.0);
    let incline = bevel_position * bevel_position * (3.0 - 2.0 * bevel_position);
    let outward = gradient / max(0.001, length(gradient));
    let normal = normalize(vec3<f32>(outward * incline * (1.7 + 0.5 * flex), 1.0));
    // Retrace a viewing ray through the rounded cap into the planar desktop beneath it.
    let ray = refract(vec3<f32>(0.0, 0.0, -1.0), normal, 1.0 / 1.46);
    let thickness = bevel * (0.74 + 0.53 * sqrt(1.0 - bevel_position));
    let focus = (centre - pixel) * (0.028 + 0.012 * flex);
    let button = button_surface(pixel, dpi);
    let sample_pos = pixel + focus + ray.xy * (thickness / max(0.1, -ray.z)) + button.displacement;
    let spread = dpi * (0.85 + 0.62 * opening + 1.1 * incline);
    // The disc of a small aperture suppresses desktop subpixel fringing under text.
    let aperture_a = vec2<f32>(0.91, 0.41) * spread;
    let aperture_b = vec2<f32>(-0.41, 0.91) * spread;
    var rgb = 0.40 * sample_backdrop(sample_pos) + 0.15 * (
        sample_backdrop(sample_pos + aperture_a) + sample_backdrop(sample_pos - aperture_a)
        + sample_backdrop(sample_pos + aperture_b) + sample_backdrop(sample_pos - aperture_b));
    if (incline > 0.02) {
        let spectrum = outward * (1.15 * dpi * incline);
        rgb.r = mix(rgb.r, sample_backdrop(sample_pos - spectrum).r, 0.62);
        rgb.b = mix(rgb.b, sample_backdrop(sample_pos + spectrum).b, 0.62);
    }

    // Optical transmission is local. A neutral smoked plate keeps the
    // foreground readable over light surfaces without inverting individual glyphs.
    let tone = capsule_luma(rgb);
    let local_light = smoothstep(0.15, 0.85, tone);
    // Shorter paths through the bevel transmit more of the plate than the thick middle.
    let transmittance = mix(mix(0.78, 0.52, local_light), 0.84, bevel_position);
    rgb = rgb * transmittance + vec3<f32>(mix(0.011, 0.038, local_light) * (1.0 - bevel_position));

    let lamp = normalize(vec2<f32>(-0.48, -0.88));
    let facing = dot(outward, lamp);
    let key = max(facing, 0.0);
    let bounce = max(-facing, 0.0);
    let hairline = 1.0 - smoothstep(0.2 * dpi, 1.32 * dpi, depth);
    let shoulder = exp(-depth / max(2.0 * dpi, bevel * 0.53));
    let glint = hairline * (0.08 + 0.13 * key + 0.04 * bounce) + shoulder * 0.035;
    // An inner shadow on the opposite face keeps the contour visible on white.
    let shade = hairline * (0.11 + 0.20 * bounce) + shoulder * (0.024 + 0.08 * bounce);
    rgb *= 1.0 - shade - button.shade;
    rgb = mix(rgb, vec3<f32>(1.0), clamp(glint + button.reflection, 0.0, 0.72));
    // Protected or unavailable source windows remain visible through the OS
    // compositor. Paint only the glass rim and a legible translucent wash there.
    let sample_uv = clamp(sample_pos / frame.tex.xy, vec2<f32>(0.0), vec2<f32>(1.0));
    let available = textureSampleLevel(backdrop, backdrop_sampler, sample_uv, 0.0).a;
    let rim_alpha = clamp(0.22 + shade + glint, 0.0, 0.84);
    let pass_through = vec4<f32>(vec3<f32>(glint * 0.8), rim_alpha);
    return mix(pass_through, vec4<f32>(rgb, 1.0), available) * coverage;
}
