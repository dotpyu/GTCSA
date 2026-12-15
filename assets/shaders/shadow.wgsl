// CSM depth-only pass. The per-cascade light matrix lives in a small dynamic
// uniform; the model matrix comes from the shared per-instance storage buffer
// through `@builtin(instance_index)`, which lets one `draw_indexed` submit a
// whole batch of identical meshes.

struct InstanceData {
    model: mat4x4<f32>,
    tint_snow: vec4<f32>,
};

struct CascadeUniform {
    light_view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> u_cascade: CascadeUniform;
@group(0) @binding(1) var<storage, read> u_instances: array<InstanceData>;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @builtin(instance_index) instance_index: u32,
};

@vertex
fn vs_main(in: VsIn) -> @builtin(position) vec4<f32> {
    let model = u_instances[in.instance_index].model;
    return u_cascade.light_view_proj * model * vec4<f32>(in.pos, 1.0);
}
