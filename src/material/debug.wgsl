// Compare screen-coordinate capture pixels with the exact hit regions of controls.
fn debug_edge(point: vec2f, slot: u32) -> f32 {
    let block = frame.ctl_rect[slot];
    let properties = frame.ctl_shape[slot];
    let extent = 0.5 * block.zw;
    let from_center = point - block.xy - extent;
    let distance = abs(rr_sdf(from_center, extent, clamp(properties.x, 0.0, min(extent.x, extent.y))));
    return select(0.0, 1.0 - smoothstep(0.35, 1.25, distance), properties.y > 0.5);
}
fn material(input: MaterialIn) -> vec4f {
    let cell = clamp(vec2i(floor(input.px)), vec2i(0), vec2i(frame.tex.zw) - 1);
    let plate = textureLoad(backdrop, cell, 0).rgb;
    let coverage = smoothstep(-0.6, 0.6, -body_sdf(input.px));
    var ink = 0.0;
    for (var slot = min(frame.count.x,16u); slot > 0u; slot -= 1u) {
        ink = max(ink, debug_edge(input.px,slot - 1u));
    }
    let image = vec4f(plate,1.0) * coverage;
    return mix(image, vec4f(0.0,0.9,0.8,1.0), ink);
}
