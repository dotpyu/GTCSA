@group(0) @binding(0) var<uniform> u_frame: FrameUniforms;
@group(0) @binding(1) var t_hdr: texture_2d<f32>;
@group(0) @binding(2) var t_vol: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(pos[vid], 0.0, 1.0);
    out.uv = vec2<f32>(pos[vid].x * 0.5 + 0.5, 0.5 - pos[vid].y * 0.5);
    return out;
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn sample_bloom(uv: vec2<f32>, texel: vec2<f32>) -> vec3<f32> {
    var acc = vec3<f32>(0.0);
    let r1 = texel * 3.5;
    let r2 = texel * 9.5;
    let dirs = array<vec2<f32>, 8>(
        vec2<f32>( 1.0,  0.0), vec2<f32>(-1.0,  0.0),
        vec2<f32>( 0.0,  1.0), vec2<f32>( 0.0, -1.0),
        vec2<f32>( 0.707,  0.707), vec2<f32>(-0.707,  0.707),
        vec2<f32>( 0.707, -0.707), vec2<f32>(-0.707, -0.707)
    );
    for (var i = 0u; i < 8u; i++) {
        let c1 = textureSampleLevel(t_hdr, s_linear, clamp(uv + dirs[i] * r1, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
        let c2 = textureSampleLevel(t_hdr, s_linear, clamp(uv + dirs[i] * r2, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
        acc += max(c1 - vec3<f32>(1.05), vec3<f32>(0.0)) * 0.65;
        acc += max(c2 - vec3<f32>(1.05), vec3<f32>(0.0)) * 0.35;
    }
    return acc / 8.0;
}

fn sample_ldr(uv: vec2<f32>, texel: vec2<f32>) -> vec3<f32> {
    let hdr = textureSampleLevel(t_hdr, s_linear, uv, 0.0).rgb;
    let bloom = sample_bloom(uv, texel);
    let vol = textureSampleLevel(t_vol, s_linear, uv, 0.0);
    // Composite volumetric scatter & transmittance + HDR neon bloom
    var col = (hdr + bloom * 0.48) * (1.0 - vol.a) + vol.rgb;
    col *= u_frame.sky_horizon.w; // auto-exposure
    var ldr = aces_filmic(col);
    // Flashbang whiteout
    ldr = mix(ldr, vec3<f32>(1.0), clamp(u_frame.flash_params.x, 0.0, 1.0));
    return pow(ldr, vec3<f32>(1.0 / 2.2));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(t_hdr));
    let texel = 1.0 / dims;
    var rgb = sample_ldr(in.uv, texel);

    // Fast AA (FXAA) when enabled
    if (u_frame.flash_params.w > 0.5) {
        let rgb_nw = sample_ldr(in.uv + vec2<f32>(-1.0, -1.0) * texel, texel);
        let rgb_ne = sample_ldr(in.uv + vec2<f32>( 1.0, -1.0) * texel, texel);
        let rgb_sw = sample_ldr(in.uv + vec2<f32>(-1.0,  1.0) * texel, texel);
        let rgb_se = sample_ldr(in.uv + vec2<f32>( 1.0,  1.0) * texel, texel);

        let l_nw = luma(rgb_nw);
        let l_ne = luma(rgb_ne);
        let l_sw = luma(rgb_sw);
        let l_se = luma(rgb_se);
        let l_m = luma(rgb);

        let l_min = min(l_m, min(min(l_nw, l_ne), min(l_sw, l_se)));
        let l_max = max(l_m, max(max(l_nw, l_ne), max(l_sw, l_se)));
        let contrast = l_max - l_min;

        if (contrast > max(0.04, l_max * 0.125)) {
            var dir = vec2<f32>(
                -((l_nw + l_ne) - (l_sw + l_se)),
                ((l_nw + l_sw) - (l_ne + l_se))
            );
            let dir_reduce = max((l_nw + l_ne + l_sw + l_se) * 0.03125, 0.0078125);
            let rcp_min = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
            dir = clamp(dir * rcp_min, vec2<f32>(-8.0), vec2<f32>(8.0)) * texel;

            let a = 0.5 * (sample_ldr(in.uv + dir * (1.0 / 3.0 - 0.5), texel) + sample_ldr(in.uv + dir * (2.0 / 3.0 - 0.5), texel));
            let b = a * 0.5 + 0.25 * (sample_ldr(in.uv + dir * -0.5, texel) + sample_ldr(in.uv + dir * 0.5, texel));
            let lb = luma(b);
            rgb = select(b, a, lb < l_min || lb > l_max);
        }
    }

    // Damage & bullet-time focus vignette
    let d_center = length(in.uv - vec2<f32>(0.5));
    let vig = smoothstep(0.25, 0.78, d_center) * clamp(u_frame.flash_params.y, 0.0, 1.0);
    rgb = mix(rgb, vec3<f32>(0.85, 0.05, 0.05), vig * 0.65);
    let bt = clamp(u_frame.player_foot_r.w, 0.0, 1.0);
    rgb *= 1.0 - smoothstep(0.32, 0.88, d_center) * bt * 0.28;

    return vec4<f32>(rgb, 1.0);
}
