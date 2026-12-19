// 90s arcade pixel path (RETRO / F7).
//
// The frame is already tonemapped into the LDR target by `post_composite`.
// Two point-sampled passes replace the FXAA/RCAS grade:
//   fs_down: LDR -> 480x270 (one scene texel per low-res pixel, no AA) with a
//            4x4 Bayer offset and a 256-colour quantise in display space.
//   fs_up:   the 480x270 buffer -> swapchain with nearest-neighbour sampling.

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var s_src: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    // Fullscreen triangle.
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    let p = corners[vi];
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

// Ordered 4x4 Bayer matrix (rows), normalised by the caller.
fn bayer_threshold(px: vec2<u32>) -> f32 {
    var matrix = mat4x4<f32>(
        vec4<f32>(0.0, 8.0, 2.0, 10.0),
        vec4<f32>(12.0, 4.0, 14.0, 6.0),
        vec4<f32>(3.0, 11.0, 1.0, 9.0),
        vec4<f32>(15.0, 7.0, 13.0, 5.0),
    );
    return (matrix[px.y % 4u][px.x % 4u] + 0.5) / 16.0 - 0.5;
}

@fragment
fn fs_down(in: VsOut) -> @location(0) vec4<f32> {
    // Point-sampled source: one texel, no filtering, no anti-aliasing.
    let src = textureSample(t_src, s_src, in.uv);
    // Quantise in display space (the target is sRGB), so the banding reads
    // like a 256-colour VGA palette instead of compressing the shadows.
    var disp = pow(clamp(src.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    let px = vec2<u32>(in.pos.xy);
    let threshold = bayer_threshold(px);
    // 8 x 8 x 4 levels = 256 colours. The Bayer offset is one quantisation
    // step, which is what produces the crosshatch dither instead of flat bands.
    let levels = vec3<f32>(7.0, 7.0, 3.0);
    disp = floor(disp * levels + threshold + 0.5) / levels;
    disp = clamp(disp, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(pow(disp, vec3<f32>(2.2)), 1.0);
}

@fragment
fn fs_up(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(t_src, s_src, in.uv);
}
