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
            let press = shape.w;
            let amount = mix(0.32, 1.0, shape.y) * cover;
            // The same press spring positions the native icon above this little lens.
            surface.displacement = (spring.xy * 0.65 - local * (0.025 + 0.045 * press)) * amount;
            // A stable material edge, independent of the pointer. Pressure
            // changes lens depth and the contact shadow, never a cursor light.
            surface.reflection = amount * (0.021 + rim * 0.137);
            surface.shade = amount * (0.038 + 0.055 * press);
        }
    }
    return surface;
}

// The analytic body and the optical response are shared with the island.
// Only the free, straight edge moves. The two round caps stay tangent.
fn shoulder_at(x: f32, ridge: vec4f) -> f32 {
    if (ridge.y <= 0.0) { return 0.0; }
    let d = abs(x - ridge.x);
    let q = d * sqrt(d*d+0.49*ridge.w*ridge.w) / ((d+ridge.w+0.001)*ridge.z);
    return ridge.y * exp(-q*q);
}
fn lifted_body_distance(pixel: vec2f) -> f32 {
    let pulse = frame.ctl_rect[15];
    if (frame.count.x != 0u || pulse.w == 0.0) { return body_sdf_exact(pixel); }
    let x = pixel.x - frame.body.x;
    let radius = frame.shape.x;
    let room = min(x, frame.body.z - x) - radius;
    if (room <= 0.0) { return body_sdf_exact(pixel); }
    let h = max(shoulder_at(x,frame.ctl_rect[13]), shoulder_at(x,frame.ctl_rect[14]));
    let u = (x - pulse.x) / max(1.0,pulse.z);
    let wave = pulse.y * exp(-u*u) * (1.0-0.55*u*u);
    let rise = (h+wave)*smoothstep(0.0,max(1.0,0.55*radius),room);
    let y = (pixel.y-frame.body.y-frame.body.w*0.5)*pulse.w;
    return max(-y-rise,y)-frame.body.w*0.5;
}
fn material(input: MaterialIn) -> vec4<f32> {
    let pixel = input.px;
    let body_distance = lifted_body_distance(pixel);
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
    let bevel = max(1.0, min(0.435 * short_side, (10.8 + 10.0 * opening + 3.0 * flex) * dpi));
    let depth = max(0.0, -distance);
    let bevel_position = clamp(1.0 - depth / bevel, 0.0, 1.0);
    let incline = bevel_position * bevel_position * (3.0 - 2.0 * bevel_position);
    var outward = gradient / max(0.001, length(gradient));
    // Use the continuous rounded-rect normal on capsules to avoid visible
    // 2x2 derivative steps when a fine desktop line crosses a corner.
    if ((frame.count.x != 0u || frame.ctl_rect[15].w == 0.0) && frame.notch.z < 0.5 && !on_badge && distance == body_distance) {
        let extent = frame.body.zw * 0.5;
        let core = max(vec2f(0.0),extent - min(frame.shape.x,min(extent.x,extent.y)));
        let local = pixel - centre;
        let edge = local - clamp(local,-core,core);
        let radius = length(edge);
        outward = mix(outward, edge/max(0.001,radius),smoothstep(0.1,1.0,radius));
    }
    let normal = normalize(vec3<f32>(outward * incline * (1.7 + 0.5 * flex), 1.0));
    // Retrace a viewing ray through the rounded cap into the planar desktop beneath it.
    let ray = refract(vec3<f32>(0.0, 0.0, -1.0), normal, 1.0 / 1.46);
    let thickness = bevel * (1.27 + 0.74 * sqrt(max(0.0, 1.0 - bevel_position)));
    // Limit central magnification on wide cards; the lens should not smear long edges.
    let axis = centre - pixel;
    let focus = axis * min(0.056 + 0.020 * flex, 6.0 * dpi / max(1.0, length(axis)));
    let button = button_surface(pixel, dpi);
    let sample_pos = pixel + focus + ray.xy * (thickness / max(0.1, -ray.z)) + button.displacement;
    // Increase the diffusion under reading areas, keep the rim transparent.
    // Sample gradients from existing taps so the transition costs no extra pass.
    let interior = smoothstep(0.0, 0.84, 1.0 - incline);
    let spread = dpi * mix(1.05, 2.55 + 1.72 * opening, interior);
    // The disc of a small aperture suppresses desktop subpixel fringing under text.
    // Scatter along the bevel tangent and across its normal. The footprint rotates
    // continuously around the end caps and narrows at the centre of the plate.
    let tangent_axis = vec2<f32>(-outward.y, outward.x);
    let aperture_a = mix(vec2<f32>(0.91,0.41),tangent_axis,incline) * spread * (1.0 + incline * 0.67);
    let aperture_b = mix(vec2<f32>(-0.41,0.91),outward,incline) * spread * (1.0 + incline * 0.30);
    let center_sample = sample_backdrop(sample_pos);
    let scatter = 0.25 * (sample_backdrop(sample_pos + aperture_a) + sample_backdrop(sample_pos - aperture_a)
        + sample_backdrop(sample_pos + aperture_b) + sample_backdrop(sample_pos - aperture_b));
    let detail = smoothstep(0.015, 0.24, abs(capsule_luma(center_sample - scatter)));
    var rgb = mix(center_sample, scatter, 0.42 + interior * (0.20 + 0.17 * detail));
    if (incline > 0.02) {
        let wide = 0.5 * (sample_backdrop(sample_pos + aperture_a*1.85 + aperture_b) +
            sample_backdrop(sample_pos - aperture_a*1.85 - aperture_b));
        let contrast = clamp(length(wide - rgb) * 1.6, 0.0, 1.0);
        rgb = mix(rgb, wide, incline*(0.10 + 0.24*contrast));
        let spectrum = outward * (1.06 * dpi * incline * smoothstep(0.0, 1.6 * dpi, depth));
        rgb.r = mix(rgb.r, sample_backdrop(sample_pos - spectrum).r, 0.62);
        rgb.b = mix(rgb.b, sample_backdrop(sample_pos + spectrum).b, 0.62);
    }

    // Adapt transmission to the same filtered light signal as foreground ink.
    // Keep local contrast in the centre, leaving more colour through the lip.
    let tone = capsule_luma(rgb);
    let day = smoothstep(0.32, 0.68, frame.motion.y);
    let bright = smoothstep(0.10, 0.94, tone);
    let shadow_plate = rgb * mix(0.91, 0.45, bright) + vec3f(0.016,0.018,0.024);
    let sun_plate = mix(rgb, vec3f(0.965,0.978,1.0), mix(0.58,0.065,bright));
    let filtered = mix(shadow_plate, sun_plate, day);
    rgb = mix(filtered, rgb, 0.66 * incline);

    // Two soft reflections travel with the curvature of the edge. Their
    // direction responds to the existing spring velocity without a new timer.
    let lamp = normalize(vec2f(-0.58 + clamp(frame.motion.x,-1.0,1.0)*0.16,-0.82));
    let facing = dot(outward,lamp);
    let key = max(facing,0.0);
    let bounce = max(-facing,0.0);
    let rim = 1.0 - smoothstep(0.16*dpi,1.32*dpi,depth);
    let shoulder = exp(-depth/max(1.25*dpi,bevel*0.39));
    let pool = 1.0 - smoothstep(0.0,0.32,abs(bevel_position-0.53));
    let sweep = smoothstep(0.43, 1.0, facing) * (1.0 - smoothstep(0.8, 5.2, depth/dpi));
    let glint = sweep * (0.045 + flex * 0.16) + rim*(0.10 + 0.39*key*key + 0.23*bounce*bounce)
              + shoulder*(0.026 + 0.085*key) + pool*(0.028+bounce*0.096);
    let shade = rim*(0.06+0.22*bounce+0.14*day) + shoulder*(0.025+0.075*bounce);
    rgb *= 1.0 - shade - button.shade;
    rgb = mix(rgb, vec3f(0.965,0.985,1.0), clamp(glint + button.reflection,0.0,0.70));
    // Protected or unavailable source windows remain visible through the OS
    // compositor. Paint only the glass rim and a legible translucent wash there.
    let sample_uv = clamp(sample_pos, vec2f(0.5), max(vec2f(0.5),frame.tex.zw-0.5)) / frame.tex.xy;
    let available = textureSampleLevel(backdrop, backdrop_sampler, sample_uv, 0.0).a;
    let rim_alpha = clamp(0.22 + shade + glint, 0.0, 0.84);
    let pass_through = vec4f(vec3f(min(rim_alpha,glint*0.8 + 0.20*day)), rim_alpha);
    let weight = available + (1.0-available)*min(1.0,available*4.0)*incline*0.46;
    return mix(pass_through, vec4<f32>(rgb, 1.0), weight) * coverage;
}
