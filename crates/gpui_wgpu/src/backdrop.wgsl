// The backdrop blur of `gpui_apple`'s `shaders.metal`, so that pictures drawn on Linux show the
// same glass. Coordinates are in pixels from the top left, as there.

struct Rect {
    origin: vec2<f32>,
    size: vec2<f32>,
}

// Corner radii are stored as top left, top right, bottom right, bottom left.
struct Composite {
    bounds: Rect,
    mask_bounds: Rect,
    corner_radii: vec4<f32>,
    mask_corner_radii: vec4<f32>,
    viewport_size: vec2<f32>,
    opacity: f32,
    offset: f32,
}

@group(0) @binding(0) var<uniform> params: Composite;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

fn sample_at(pixel: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(source, linear_sampler, pixel / vec2<f32>(textureDimensions(source)), 0.0);
}

@vertex
fn vs_pass(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((vertex_id << 1u) & 2u), f32(vertex_id & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_down(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let center = position.xy * 2.0;
    let offset = params.offset;
    var sum = sample_at(center) * 4.0;
    sum += sample_at(center + vec2<f32>(-offset, -offset));
    sum += sample_at(center + vec2<f32>(offset, -offset));
    sum += sample_at(center + vec2<f32>(offset, offset));
    sum += sample_at(center + vec2<f32>(-offset, offset));
    return sum / 8.0;
}

@fragment
fn fs_up(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let center = position.xy * 0.5;
    let spacing = 0.5 * params.offset;
    var sum = sample_at(center + vec2<f32>(-2.0 * spacing, 0.0));
    sum += sample_at(center + vec2<f32>(-spacing, spacing)) * 2.0;
    sum += sample_at(center + vec2<f32>(0.0, 2.0 * spacing));
    sum += sample_at(center + vec2<f32>(spacing, spacing)) * 2.0;
    sum += sample_at(center + vec2<f32>(2.0 * spacing, 0.0));
    sum += sample_at(center + vec2<f32>(spacing, -spacing)) * 2.0;
    sum += sample_at(center + vec2<f32>(0.0, -2.0 * spacing));
    sum += sample_at(center + vec2<f32>(-spacing, -spacing)) * 2.0;
    return sum / 12.0;
}

@vertex
fn vs_composite(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let unit = vec2<f32>(f32(vertex_id & 1u), f32(vertex_id >> 1u));
    let pixel = params.bounds.origin + unit * params.bounds.size;
    let device = pixel / params.viewport_size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return vec4<f32>(device, 0.0, 1.0);
}

fn rounded_distance(point: vec2<f32>, rect: Rect, radii: vec4<f32>) -> f32 {
    let half_size = rect.size / 2.0;
    let from_center = point - rect.origin - half_size;
    let side = select(vec2<f32>(radii.x, radii.y), vec2<f32>(radii.w, radii.z), from_center.y >= 0.0);
    let radius = select(side.x, side.y, from_center.x >= 0.0);
    let corner = abs(from_center) - half_size + radius;
    if (radius == 0.0) {
        return max(corner.x, corner.y);
    }
    return length(max(vec2<f32>(0.0), corner)) + min(0.0, max(corner.x, corner.y)) - radius;
}

fn interleaved_gradient_noise(position: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(position, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_composite(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = position.xy;
    let mask = params.mask_bounds;
    if (any(pixel < mask.origin) || any(pixel > mask.origin + mask.size)) {
        discard;
    }
    let color = sample_at(pixel * 0.5);
    let noise = interleaved_gradient_noise(pixel) +
        interleaved_gradient_noise(pixel + vec2<f32>(5.588238, 5.588238)) - 1.0;
    var coverage = saturate(0.5 - rounded_distance(pixel, params.bounds, params.corner_radii)) *
        params.opacity;
    if (any(params.mask_corner_radii != vec4<f32>(0.0))) {
        coverage *= saturate(0.5 - rounded_distance(pixel, mask, params.mask_corner_radii));
    }
    return vec4<f32>(color.rgb + noise / 255.0, color.a * coverage);
}
