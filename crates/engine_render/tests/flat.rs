//! Workstream F acceptance tests for the flat editor renderer.
//!
//! The pipeline and capture tests use a software Vulkan adapter (lavapipe)
//! when one is available so they can run without a window or a real GPU. The
//! structural test needs a device too, but only to build the real engine_render
//! layouts; the assertions inspect the declared binding plan.

use std::path::PathBuf;

use engine_core::Aabb;
use engine_render::{
    AxisGizmo, CameraParams, DrawCmd, FLAT_DEPTH_FORMAT, FLAT_GRID_SPACING_M, FLAT_SHADER_SRC,
    FlatBindingKind, FlatFrame, FlatGrid, FlatMaterial, FlatOverlays, FlatRenderer, FlatScene,
    capture_flat_frame, supports_target_format, target_is_srgb,
};
use glam::{Mat4, Quat, Vec2, Vec3};

fn software_device() -> Option<(wgpu::Instance, wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: true,
        apply_limit_buckets: false,
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("flat_test_device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        default_queue: wgpu::QueueDescriptor {
            label: Some("flat_test_queue"),
        },
    }))
    .ok()?;
    Some((instance, device, queue))
}

fn scene_camera() -> CameraParams {
    let pos = Vec3::new(11.0, 8.0, 13.0);
    let view = glam::camera::rh::view::look_at_mat4(pos, Vec3::new(0.0, 0.8, 0.0), Vec3::Y);
    let proj =
        glam::camera::rh::proj::directx::perspective(50f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
    CameraParams { pos, view, proj }
}

fn draw(mesh_id: usize, material_id: usize, model: Mat4, tint: Vec3) -> DrawCmd {
    DrawCmd {
        mesh_id,
        material_id,
        model,
        tint,
        snow_weight: 0.0,
        cast_shadow: true,
    }
}

#[test]
fn flat_pipeline_creates_on_software_adapter() {
    let Some((instance, device, queue)) = software_device() else {
        eprintln!("skip flat_pipeline_creates_on_software_adapter: no software adapter");
        return;
    };
    // Every supported surface shape must build, including the BGRA formats the
    // adapter may configure for the window surface.
    for format in [
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureFormat::Rgba8Unorm,
    ] {
        assert!(supports_target_format(format));
        let flat = FlatRenderer::new(&device, format);
        assert_eq!(flat.target_format(), format);
        assert_eq!(flat.target_srgb(), target_is_srgb(format));
        assert_eq!(flat.depth_format(), FLAT_DEPTH_FORMAT);
        assert_eq!(flat.bind_group_count(), 3);
        assert_eq!(flat.bind_group_layouts().len(), 3);
        assert_eq!(flat.material_count(), 1);
        // Force both entry points to have compiled by referencing the pipelines.
        let _ = flat.pipeline();
        let _ = flat.line_pipeline();
    }
    // Keep the adapter and queue alive until every pipeline is built.
    drop(queue);
    drop(device);
    drop(instance);
}

#[test]
fn flat_path_has_no_shadow_or_gi_bindings() {
    let Some((instance, device, queue)) = software_device() else {
        eprintln!("skip flat_path_has_no_shadow_or_gi_bindings: no software adapter");
        return;
    };
    let flat = FlatRenderer::new(&device, wgpu::TextureFormat::Bgra8UnormSrgb);

    let plan = flat.binding_plan();
    assert_eq!(plan.len(), 3, "flat path declares exactly three bindings");
    assert_eq!(flat.bind_group_count(), 3);

    let mut uniforms = 0;
    let mut storages = 0;
    for (index, desc) in plan.iter().enumerate() {
        assert_eq!(desc.group, index as u32);
        assert_eq!(desc.binding, 0, "one buffer per group");
        assert!(desc.is_buffer(), "no texture or sampler bindings exist");
        match desc.kind {
            FlatBindingKind::Uniform => uniforms += 1,
            FlatBindingKind::Storage => storages += 1,
        }
    }
    assert_eq!(uniforms, 2, "frame + material uniforms");
    assert_eq!(storages, 1, "instance storage only");

    // Structural negative: no shadow cascade, GI probe/light, volumetrics,
    // bloom/tonemap/SSAO input or temporal binding can exist in the shader.
    for token in [
        "t_csm",
        "sampler_comparison",
        "u_probes",
        "u_lights",
        "texture_depth_2d_array",
        "textureSample",
        "texture_2d",
        "storage_texture",
        "u_gi",
        "froxel",
    ] {
        assert!(
            !FLAT_SHADER_SRC.contains(token),
            "flat shader unexpectedly mentions `{token}`"
        );
    }

    drop(flat);
    drop(queue);
    drop(device);
    drop(instance);
}

#[test]
fn flat_scene_lavapipe_capture() {
    let Some((_instance, device, queue)) = software_device() else {
        eprintln!("skip flat_scene_lavapipe_capture: no software adapter");
        return;
    };

    let box_cpu = engine_render::GpuMesh::unit_box_cpu(Vec2::ONE);
    let cube = engine_render::GpuMesh::from_cpu(&device, "flat_test_cube", &box_cpu);
    let meshes = vec![cube];
    let mut flat = FlatRenderer::new(&device, wgpu::TextureFormat::Bgra8UnormSrgb);
    let material = flat.add_material(
        &device,
        FlatMaterial {
            base_color: Vec3::new(0.78, 0.78, 0.80),
        },
    );

    let draws = vec![
        // Ground plate.
        draw(
            0,
            material,
            Mat4::from_scale_rotation_translation(
                Vec3::new(48.0, 0.2, 48.0),
                Quat::IDENTITY,
                Vec3::new(0.0, -0.1, 0.0),
            ),
            Vec3::ONE,
        ),
        // Three tinted blocks; per-draw tint comes from DrawCmd.
        draw(
            0,
            material,
            Mat4::from_scale_rotation_translation(
                Vec3::new(2.0, 3.0, 2.0),
                Quat::IDENTITY,
                Vec3::new(-3.0, 1.5, 0.0),
            ),
            Vec3::new(1.0, 0.35, 0.28),
        ),
        draw(
            0,
            material,
            Mat4::from_scale_rotation_translation(
                Vec3::new(2.5, 1.5, 2.5),
                Quat::from_rotation_y(0.4),
                Vec3::new(1.2, 0.75, -1.4),
            ),
            Vec3::new(0.30, 0.75, 1.0),
        ),
        draw(
            0,
            material,
            Mat4::from_scale_rotation_translation(
                Vec3::new(1.2, 4.0, 1.2),
                Quat::IDENTITY,
                Vec3::new(3.6, 2.0, 1.8),
            ),
            Vec3::new(0.95, 0.88, 0.35),
        ),
    ];

    let mut overlays = FlatOverlays {
        grid: Some(FlatGrid::new(Vec3::new(-2.0, 0.0, -2.0), 12.0)),
        selection: vec![Aabb::from_center_half(
            Vec3::new(-3.0, 1.5, 0.0),
            Vec3::new(1.1, 1.6, 1.1),
        )],
        gizmo: Some(AxisGizmo {
            origin: Vec3::new(-5.2, 0.0, 1.6),
            length_m: 2.0,
        }),
    };
    overlays.push_selection(Aabb::from_center_half(
        Vec3::new(3.6, 2.0, 1.8),
        Vec3::new(0.7, 2.1, 0.7),
    ));

    let camera = scene_camera();
    let frame = FlatFrame::new(&camera, (960, 540));
    let scene = FlatScene::new(&draws, &meshes, &overlays);
    let capture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../captures/v024-flat/flat_editor_lavapipe.png");
    let stats = capture_flat_frame(&mut flat, &device, &queue, &frame, &scene, &capture_path)
        .expect("flat capture");

    assert_eq!(stats.world_draws, 4);
    assert!(stats.batches >= 1);
    assert!(
        stats.overlay_vertices >= 12 * 2 * 2,
        "two selection boxes contribute at least 48 line vertices"
    );
    assert_eq!(stats.overlay_draws, 1);
    assert!(capture_path.is_file(), "capture file written");

    let image = image::open(&capture_path).expect("decode flat capture");
    assert_eq!(image.width(), 960);
    assert_eq!(image.height(), 540);
    let rgba = image.to_rgba8();
    // The clear colour is (0.09, 0.10, 0.12) linear; in an sRGB target that is
    // roughly (84, 89, 97). Count pixels covered by lit geometry or overlays.
    let background = (84i32, 89i32, 97i32);
    let mut covered = 0usize;
    let mut colors = std::collections::HashSet::new();
    let mut has_red_tint = false;
    let mut has_blue_tint = false;
    for pixel in rgba.pixels() {
        let [r, g, b, _] = pixel.0;
        colors.insert([r, g, b]);
        if r as i32 > g as i32 + 25 && r as i32 > b as i32 + 25 {
            has_red_tint = true;
        }
        if b as i32 > r as i32 + 20 && b as i32 > g as i32 + 10 {
            has_blue_tint = true;
        }
        if (r as i32 - background.0).abs() > 10
            || (g as i32 - background.1).abs() > 10
            || (b as i32 - background.2).abs() > 10
        {
            covered += 1;
        }
    }
    let total = (rgba.width() * rgba.height()) as usize;
    assert!(
        covered * 100 / total > 20,
        "flat capture should be dominated by lit geometry, got {covered}/{total} covered pixels"
    );
    // Flat Lambert shading legitimately produces few unique colours (one per
    // face orientation plus overlays), but the image must not be a solid fill.
    assert!(
        colors.len() > 12,
        "flat capture should show shading and overlays, got {} colours",
        colors.len()
    );
    // Per-draw tint reaches the fragment shader: the red and blue blocks are
    // visibly distinguishable in the capture.
    assert!(has_red_tint, "capture should contain the red-tinted block");
    assert!(
        has_blue_tint,
        "capture should contain the blue-tinted block"
    );
    assert_eq!(FLAT_GRID_SPACING_M, 1.0);

    println!("flat capture: {}", capture_path.display());
}
