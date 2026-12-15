struct HudVertex {
    @location(0) pos: vec2<f32>, // pixel space, converted to NDC in the VS
    @location(1) uv: vec2<f32>, // glyph atlas coverage
    @location(2) color: vec4<f32>,
};

struct HudUniform {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u_hud: HudUniform;
@group(0) @binding(1) var u_atlas: texture_2d<f32>;
@group(0) @binding(2) var u_sampler: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: HudVertex) -> VsOut {
    let ndc_x = (in.pos.x / u_hud.screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / u_hud.screen_size.y) * 2.0;
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // R8 coverage; untextured rectangles sample a solid-white texel, so the
    // same pipeline draws panels, bars and glyphs.
    let coverage = textureSample(u_atlas, u_sampler, in.uv).r;
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}
