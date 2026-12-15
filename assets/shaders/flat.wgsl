// Flat-lit editor shader (v0.2.4 workstream F).
//
// One forward pass, one directional Lambert term and a constant ambient term.
// It deliberately declares only three buffer bindings: the flat frame uniform,
// the flat material uniform and the shared instance storage buffer. There are no
// shadow maps, GI probe grids, volumetrics, bloom/tonemap/SSAO inputs or temporal
// resources; `flat_path_has_no_shadow_or_gi_bindings` asserts that layout.

struct FlatFrame {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,   // xyz = camera position, w = target is sRGB (1) / UNORM (0)
    sun_dir: vec4<f32>,   // xyz = direction toward the sun, w = intensity
    sun_color: vec4<f32>, // rgb = sun colour, w = ambient strength
};

struct FlatMaterial {
    base_color: vec4<f32>, // rgb = linear albedo, a = spare
};

// Same per-instance layout as the HDR path, so DrawCmd/GpuMesh content is shared
// without a second upload format.
struct InstanceData {
    model: mat4x4<f32>,
    tint_snow: vec4<f32>, // rgb = per-draw tint, w = unused by the flat path
};

@group(0) @binding(0) var<uniform> u_frame: FlatFrame;
@group(1) @binding(0) var<uniform> u_material: FlatMaterial;
@group(2) @binding(0) var<storage, read> u_instances: array<InstanceData>;

const FLAT_AMBIENT: vec3<f32> = vec3<f32>(0.34, 0.35, 0.38);

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
    @builtin(instance_index) instance_index: u32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_n: vec3<f32>,
    @location(1) albedo: vec3<f32>,
    @location(2) tint: vec3<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let inst = u_instances[in.instance_index];
    let world = inst.model * vec4<f32>(in.pos, 1.0);
    let n_mat = mat3x3<f32>(
        inst.model[0].xyz,
        inst.model[1].xyz,
        inst.model[2].xyz,
    );

    var out: VsOut;
    out.clip_pos = u_frame.view_proj * world;
    out.world_n = n_mat * in.normal;
    out.albedo = u_material.base_color.rgb;
    out.tint = inst.tint_snow.rgb;
    return out;
}

/// Encodes a linear colour for the configured surface format. Targets with an
/// `*Srgb` format let the GPU encode, so the shader returns linear; UNORM
/// targets (including the BGRA UNORM the game surface usually configures)
/// receive the sRGB transfer function here.
fn encode_target(linear: vec3<f32>) -> vec3<f32> {
    let c = clamp(linear, vec3<f32>(0.0), vec3<f32>(1.0));
    if (u_frame.cam_pos.w > 0.5) {
        return c;
    }
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    // One triangle pipeline serves single- and double-sided content, so the
    // geometric normal follows the facing side instead of discarding.
    let n = normalize(in.world_n) * select(-1.0, 1.0, front_facing);
    let l = normalize(u_frame.sun_dir.xyz);
    let ndl = max(dot(n, l), 0.0);
    let ambient = FLAT_AMBIENT * u_frame.sun_color.w;
    let direct = u_frame.sun_color.rgb * u_frame.sun_dir.w * ndl;
    let lit = in.albedo * in.tint * (ambient + direct);
    return vec4<f32>(encode_target(lit), 1.0);
}

// --- Editor overlays: 1 m grid, selection outline and axis gizmo -------------

struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(in: LineIn) -> LineOut {
    var out: LineOut;
    out.clip_pos = u_frame.view_proj * vec4<f32>(in.pos, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(encode_target(in.color.rgb), 1.0);
}
