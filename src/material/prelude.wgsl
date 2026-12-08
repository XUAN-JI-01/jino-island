// Byte layout is shared with the host's uniform buffer and the material SDK.
struct Frame {
    capture: vec4f, body: vec4f, shape: vec4f, notch: vec4f,
    env: vec4f, tint: vec4f, tex: vec4f, count: vec4u,
    ctl_rect: array<vec4f,16>, ctl_shape: array<vec4f,16>,
    ctl_spring: array<vec4f,16>, params: array<vec4f,8>, motion: vec4f, badge: vec4f,
    source_rail: vec4f, source_disks: vec4f,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

struct MaterialIn { px: vec2f, uv: vec2f }
fn param(index: u32) -> f32 {
    return frame.params[index >> 2u][index & 3u];
}

// Signed distance to the rectangle's straight inner core, offset by a circular rim.
fn rr_sdf(point: vec2f, half: vec2f, rounding: f32) -> f32 {
    let from_core = abs(point) - (half - rounding);
    let outside = length(max(from_core, vec2f(0.0)));
    let inside = min(0.0, max(from_core.x, from_core.y));
    return outside + inside - rounding;
}

struct DockSpace { point: vec2f, half: vec2f }
fn dock_space(point: vec2f, extent: vec2f) -> DockSpace {
    let edge = frame.count.y;
    let turn = edge == 1u || edge == 2u;
    let reflect = edge == 2u || edge == 3u;
    let rotated = select(point, point.yx, turn);
    return DockSpace(vec2f(rotated.x, select(rotated.y, -rotated.y, reflect)),
                     select(extent, extent.yx, turn));
}

// A docked edge has a smooth shoulder at the screen seam and two outward corners.
fn daozai_notch_sdf(point: vec2f, extent: vec2f, radius: f32, wing: f32, shoulder: f32) -> f32 {
    if point.y > extent.y - radius {
        let corner = vec2f(abs(point.x), point.y) - (extent - radius);
        return length(max(corner, vec2f(0.0))) - radius;
    }
    let seam_distance = point.y + extent.y;
    let shoulder_weight = pow(clamp(1.0 - seam_distance / max(shoulder, 0.0001), 0.0, 1.0), 2.4);
    return max(abs(point.y) - extent.y, abs(point.x) - extent.x - wing * shoulder_weight);
}
fn notch_sdf(point: vec2f, extent: vec2f, radius: f32, wing: f32, shoulder: f32) -> f32 {
    return daozai_notch_sdf(point, extent, radius, wing, max(shoulder, 1.0));
}
fn daozai_body_sdf(pixel: vec2f, inset: f32, limit: f32) -> f32 {
    let center = frame.body.xy + 0.5 * frame.body.zw;
    let half = max(0.5 * frame.body.zw - inset, vec2f(limit));
    let radius = clamp(frame.shape.x - inset, 0.0, min(half.x, half.y));
    if frame.notch.z <= 0.5 { return rr_sdf(pixel - center, half, radius); }
    let dock = dock_space(pixel - center, half);
    let exact_shoulder = max(0.5 * frame.env.z, min(dock.half.y, frame.notch.y));
    let shoulder = select(max(1.0, frame.notch.y), exact_shoulder, inset == 0.0);
    return daozai_notch_sdf(dock.point, dock.half, radius, frame.notch.x, shoulder);
}
fn body_sdf(pixel: vec2f) -> f32 { return daozai_body_sdf(pixel, 3.0, 2.0); }
fn body_sdf_exact(pixel: vec2f) -> f32 { return daozai_body_sdf(pixel, 0.0, 0.0); }

fn sample_backdrop(pixel: vec2f) -> vec3f {
    // A texture can have unused space beyond the allocated clean plate.
    let last_center = max(vec2f(0.5), frame.tex.zw - 0.5);
    let safe = clamp(pixel, vec2f(0.5), last_center);
    return textureSampleLevel(backdrop, backdrop_sampler, safe / frame.tex.xy, 0.0).rgb;
}

struct MaterialVertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}
@vertex
fn daozai_vs(@builtin(vertex_index) index: u32) -> MaterialVertex {
    let x = select(0.0, 2.0, index == 1u);
    let y = select(0.0, 2.0, index == 2u);
    return MaterialVertex(vec4f(2.0*x-1.0, 1.0-2.0*y, 0.0, 1.0), vec2f(x,y));
}

override daozai_srgb_target: bool = false;
@fragment
fn daozai_fs(fragment: MaterialVertex) -> @location(0) vec4f {
    let surface = material(MaterialIn(frame.capture.zw * fragment.uv, fragment.uv));
    if !daozai_srgb_target { return surface; }
    let srgb = max(surface.rgb, vec3f(0.0));
    let low = srgb / 12.92;
    let high = pow((srgb + 0.055) / 1.055, vec3f(2.4));
    return vec4f(select(low, high, srgb >= vec3f(0.04045)), surface.a);
}
