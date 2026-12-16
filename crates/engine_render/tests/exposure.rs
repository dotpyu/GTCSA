//! Workstream I acceptance tests: wet pooling, masked sign emission, the baked
//! street environment card, the three-band mist and the diagnostic views.
//!
//! The reference camera is the market approach from the art guide
//! (`roadmaps/cyber-hong-kong-art-overhaul.md` §3/§4A): eye at
//! `(-62, 1.8, -12)` looking toward the market curve at `(-50, 1.1, -14.8)`.
//! Because this sandbox has no authored HK content loaded, the geometry under that
//! pose is a proxy street (wet ground with a gutter/cover mask, a sign panel with
//! lettering mask and a receiver ledge) — the camera numbers, exposure lock and
//! comparison method are the ones the gate specifies.
//!
//! Every pair is rendered after the same warm-up so the amortised GI probe grid has
//! converged; otherwise two "identical" frames legitimately differ while the probes
//! rotate. Captures are written to `captures/v024-exposure/`. They are lavapipe
//! evidence for layout and gross colour, not a substitute for the Intel release run.

use std::path::{Path, PathBuf};

use engine_render::{
    CameraParams, CpuMesh, DebugView, DrawCmd, FrameFx, FrameParams, GpuMesh, LocalLightGpu,
    PbrMaterial, QualityPreset, RenderContext, Renderer, StreetEnvCard, Vertex, WeatherMode,
};
use glam::{Mat4, Vec3, Vec4};

const CAPTURE_W: u32 = 960;
const CAPTURE_H: u32 = 540;
/// Fixed simulation time so dry/rain captures share the same ripple phase.
const FRAME_TIME: f32 = 12.0;
/// Exposure is pinned for every comparison in this file.
const EXPOSURE: f32 = 1.0;
/// Frames needed for the amortised GI probe cursor to cover the grid twice.
const WARMUP_FRAMES: usize = 26;

fn software_context() -> Option<(wgpu::Instance, RenderContext)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: true,
        apply_limit_buckets: false,
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("exposure_test_device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        default_queue: wgpu::QueueDescriptor {
            label: Some("exposure_test_queue"),
        },
    }))
    .ok()?;
    let ctx = RenderContext::new_headless(
        device,
        queue,
        wgpu::TextureFormat::Rgba8Unorm,
        (CAPTURE_W, CAPTURE_H),
    );
    Some((instance, ctx))
}

fn reference_camera() -> CameraParams {
    let pos = Vec3::new(-62.0, 1.8, -12.0);
    let target = Vec3::new(-50.0, 1.1, -14.8);
    let view = glam::camera::rh::view::look_at_mat4(pos, target, Vec3::Y);
    let proj = glam::camera::rh::proj::directx::perspective(
        58f32.to_radians(),
        CAPTURE_W as f32 / CAPTURE_H as f32,
        0.1,
        300.0,
    );
    CameraParams { pos, view, proj }
}

/// Close-up on the sign and its receiver ledge: the emission gate needs the glyphs
/// larger than the bloom kernel to be measurable at 960x540.
fn sign_camera() -> CameraParams {
    let pos = Vec3::new(-57.2, 2.9, -13.2);
    let target = Vec3::new(-52.2, 2.75, -13.3);
    let view = glam::camera::rh::view::look_at_mat4(pos, target, Vec3::Y);
    let proj = glam::camera::rh::proj::directx::perspective(
        58f32.to_radians(),
        CAPTURE_W as f32 / CAPTURE_H as f32,
        0.1,
        300.0,
    );
    CameraParams { pos, view, proj }
}

fn capture_path(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../captures/v024-exposure");
    std::fs::create_dir_all(&dir).expect("create capture dir");
    dir.join(name)
}

fn frame_params() -> FrameParams {
    FrameParams {
        time: FRAME_TIME,
        dt: 1.0 / 60.0,
        flash_alpha: 0.0,
        damage_vignette: 0.0,
        indoor_factor: 0.0,
        bullet_time: 0.0,
        player_shadow: None,
        fx: FrameFx::default(),
    }
}

// ---------------------------------------------------------------- geometry ----

fn vertex(pos: Vec3, normal: Vec3, uv: (f32, f32), tangent: Vec3) -> Vertex {
    Vertex {
        pos: pos.to_array(),
        normal: normal.to_array(),
        uv: [uv.0, uv.1],
        tangent: Vec4::new(tangent.x, tangent.y, tangent.z, 1.0).to_array(),
    }
}

/// Ground quad in XZ with UV = world mapping used by the mask generator.
fn ground_mesh() -> CpuMesh {
    let (x0, x1, z0, z1) = (-70.0f32, -48.0f32, -24.0f32, -2.0f32);
    let p = |x: f32, z: f32| Vec3::new(x, 0.0, z);
    let uv = |x: f32, z: f32| ((x - x0) / (x1 - x0), (z - z0) / (z1 - z0));
    let verts = vec![
        vertex(p(x0, z0), Vec3::Y, uv(x0, z0), Vec3::X),
        vertex(p(x1, z0), Vec3::Y, uv(x1, z0), Vec3::X),
        vertex(p(x1, z1), Vec3::Y, uv(x1, z1), Vec3::X),
        vertex(p(x0, z1), Vec3::Y, uv(x0, z1), Vec3::X),
    ];
    CpuMesh {
        verts,
        // CCW seen from +Y so the default back-face culling keeps the ground.
        indices: vec![0, 3, 2, 0, 2, 1],
    }
}

/// Vertical panel facing -X (toward the reference camera).
fn sign_mesh(center: Vec3, width: f32, height: f32) -> CpuMesh {
    let right = Vec3::Z;
    let up = Vec3::Y;
    let normal = -Vec3::X;
    let hl = right * (width * 0.5);
    let hh = up * (height * 0.5);
    let verts = vec![
        vertex(center - hl - hh, normal, (0.0, 1.0), right),
        vertex(center + hl - hh, normal, (1.0, 1.0), right),
        vertex(center + hl + hh, normal, (1.0, 0.0), right),
        vertex(center - hl + hh, normal, (0.0, 0.0), right),
    ];
    CpuMesh {
        verts,
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

// ----------------------------------------------------------------- textures ----

type Rgba = (u32, u32, Vec<u8>);

fn ground_albedo() -> Rgba {
    let size = 64u32;
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            let n = ((x * 7 + y * 13) % 11) as i32 - 5;
            let v = (42 + n).clamp(0, 255) as u8;
            data[i..i + 4].copy_from_slice(&[v, v.wrapping_add(1), v.wrapping_add(3), 255]);
        }
    }
    (size, size, data)
}

fn ground_arm() -> Rgba {
    (1, 1, vec![255, 220, 0, 255])
}

/// Gutter/basin on the far half of the street plus a sheltered strip under the
/// sign. `basin`/`cover` let the tests build control masks that differ in exactly
/// one channel, which isolates pooling from the weather's global haze change.
fn ground_mask(basin: bool, cover: bool) -> Rgba {
    let size = 256u32;
    let (x0, x1) = (-70.0f32, -48.0f32);
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / size as f32;
            let wx = x0 + u * (x1 - x0);
            let b = if basin {
                smoothstep(-57.5, -56.0, wx) * (1.0 - smoothstep(-50.0, -48.5, wx))
            } else {
                0.0
            };
            let c = if cover {
                smoothstep(-52.5, -51.0, wx)
            } else {
                0.0
            };
            let i = ((y * size + x) * 4) as usize;
            data[i] = (b * 255.0) as u8;
            data[i + 1] = (c * 255.0) as u8;
            data[i + 2] = 0;
            data[i + 3] = 255;
        }
    }
    (size, size, data)
}

fn letter_at(u: f32, v: f32) -> bool {
    let bar = (0.15..0.28).contains(&u) || (0.42..0.55).contains(&u) || (0.69..0.82).contains(&u);
    bar && (0.30..0.70).contains(&v)
}

fn sign_albedo() -> Rgba {
    let (w, h) = (256u32, 128u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let v = (y as f32 + 0.5) / h as f32;
            let i = ((y * w + x) * 4) as usize;
            // Dirty but visible sign housing: the mask has to keep this panel dark
            // while the lettering stays emissive.
            let c = if letter_at(u, v) { 240u8 } else { 70u8 };
            data[i..i + 4].copy_from_slice(&[c, c, c.saturating_add(4), 255]);
        }
    }
    (w, h, data)
}

fn sign_arm() -> Rgba {
    (1, 1, vec![255, 150, 0, 255])
}

fn sign_mask() -> Rgba {
    let (w, h) = (256u32, 128u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let v = (y as f32 + 0.5) / h as f32;
            let i = ((y * w + x) * 4) as usize;
            // R basin / G cover are irrelevant on a sign; B is the lettering mask.
            data[i + 2] = if letter_at(u, v) { 255 } else { 0 };
            data[i + 3] = 255;
        }
    }
    (w, h, data)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// -------------------------------------------------------------------- scene ----

/// Material ids for each variant, so one renderer can draw several masks.
struct Scene {
    ground_masked: usize,
    ground_no_basin: usize,
    ground_no_cover: usize,
    ground_legacy: usize,
    sign_masked: usize,
    sign_legacy: usize,
    receiver: usize,
    ground_mesh: usize,
    sign_mesh: usize,
    receiver_mesh: usize,
}

fn build_scene(renderer: &mut Renderer) -> Scene {
    let device = renderer.ctx.device.clone();
    let queue = renderer.ctx.queue.clone();
    let layout = renderer.mat_layout.clone();

    let ground_mesh = renderer.add_mesh(GpuMesh::from_cpu(&device, "i_ground", &ground_mesh()));
    let sign_center = Vec3::new(-52.0, 3.4, -13.2);
    let sign_mesh = renderer.add_mesh(GpuMesh::from_cpu(
        &device,
        "i_sign",
        &sign_mesh(sign_center, 3.2, 1.6),
    ));
    let receiver_cpu = GpuMesh::unit_box_cpu(glam::Vec2::ONE);
    let receiver_mesh = renderer.add_mesh(GpuMesh::from_cpu(&device, "i_receiver", &receiver_cpu));

    let (ga_w, ga_h, ga) = ground_albedo();
    let (gr_w, gr_h, gr) = ground_arm();
    let make_ground = |renderer: &mut Renderer, mask: Option<Rgba>| {
        let arm = Some((gr_w, gr_h, gr.as_slice()));
        let albedo = Some((ga_w, ga_h, ga.as_slice()));
        let mat = match mask {
            Some((mw, mh, m)) => PbrMaterial::from_rgba_images_masked(
                &device,
                &queue,
                &layout,
                albedo,
                None,
                arm,
                Some((mw, mh, m.as_slice())),
                Vec3::splat(0.16),
                0.88,
                0.0,
            ),
            None => PbrMaterial::from_rgba_images(
                &device,
                &queue,
                &layout,
                albedo,
                None,
                arm,
                Vec3::splat(0.16),
                0.88,
                0.0,
            ),
        };
        renderer.add_material(mat)
    };
    let ground_masked = make_ground(renderer, Some(ground_mask(true, true)));
    let ground_no_basin = make_ground(renderer, Some(ground_mask(false, true)));
    let ground_no_cover = make_ground(renderer, Some(ground_mask(true, false)));
    let ground_legacy = make_ground(renderer, None);

    let (sa_w, sa_h, sa) = sign_albedo();
    let (sm_w, sm_h, sm) = sign_mask();
    let (sr_w, sr_h, sr) = sign_arm();
    let sign_legacy = renderer.add_material(PbrMaterial::from_rgba_images(
        &device,
        &queue,
        &layout,
        Some((sa_w, sa_h, &sa)),
        None,
        Some((sr_w, sr_h, &sr)),
        Vec3::splat(0.1),
        0.6,
        0.0,
    ));
    let sign_masked = renderer.add_material(PbrMaterial::from_rgba_images_masked(
        &device,
        &queue,
        &layout,
        Some((sa_w, sa_h, &sa)),
        None,
        Some((sr_w, sr_h, &sr)),
        Some((sm_w, sm_h, &sm)),
        Vec3::splat(0.1),
        0.6,
        0.0,
    ));

    let receiver = renderer.add_material(PbrMaterial::from_rgba_images(
        &device,
        &queue,
        &layout,
        None,
        None,
        None,
        Vec3::new(0.45, 0.43, 0.40),
        0.8,
        0.0,
    ));

    Scene {
        ground_masked,
        ground_no_basin,
        ground_no_cover,
        ground_legacy,
        sign_masked,
        sign_legacy,
        receiver,
        ground_mesh,
        sign_mesh,
        receiver_mesh,
    }
}

fn draws(scene: &Scene, ground: usize, sign: usize, tint: Vec3) -> Vec<DrawCmd> {
    vec![
        DrawCmd {
            mesh_id: scene.ground_mesh,
            material_id: ground,
            model: Mat4::IDENTITY,
            tint: Vec3::ONE,
            snow_weight: 0.0,
            cast_shadow: true,
        },
        DrawCmd {
            mesh_id: scene.sign_mesh,
            material_id: sign,
            model: Mat4::IDENTITY,
            tint,
            snow_weight: 0.0,
            cast_shadow: true,
        },
        DrawCmd {
            mesh_id: scene.receiver_mesh,
            material_id: scene.receiver,
            model: Mat4::from_scale_rotation_translation(
                Vec3::new(0.6, 0.16, 1.4),
                glam::Quat::IDENTITY,
                Vec3::new(-51.6, 1.9, -13.2),
            ),
            tint: Vec3::ONE,
            snow_weight: 0.0,
            cast_shadow: true,
        },
    ]
}

fn spill_light(intensity: f32) -> LocalLightGpu {
    LocalLightGpu {
        pos_radius: [-51.0, 3.4, -13.2, 6.0],
        color_int: [1.0, 0.75, 0.4, intensity],
    }
}

fn set_weather(renderer: &mut Renderer, rain: bool) {
    renderer.weather.set_mode(if rain {
        WeatherMode::Monsoon
    } else {
        WeatherMode::Clear
    });
    if rain {
        renderer.weather.snow_intensity = 1.0;
    }
    // Rain particles would dominate pixel statistics; the surface response is the
    // subject here, so the particle draw is disabled for the comparison captures.
    renderer.weather.particle_fraction = 0.0;
}

fn render(
    renderer: &mut Renderer,
    scene: &Scene,
    rain: bool,
    lights: &[LocalLightGpu],
    path: &Path,
) {
    set_weather(renderer, rain);
    let cam = reference_camera();
    let draw_list = draws(
        scene,
        scene.ground_masked,
        scene.sign_masked,
        Vec3::splat(2.2),
    );
    renderer.capture_frame_png(&cam, &frame_params(), &[], lights, &draw_list, &[], path);
}

/// Converges the amortised GI probe cursor before any measured capture.
fn warm_up(renderer: &mut Renderer, scene: &Scene) {
    let path = capture_path("_warmup.png");
    let lights = [spill_light(8.0)];
    for _ in 0..WARMUP_FRAMES {
        render(renderer, scene, true, &lights, &path);
    }
    let _ = std::fs::remove_file(&path);
}

// ------------------------------------------------------------------- pixels ----

fn load(path: &Path) -> image::RgbaImage {
    image::open(path)
        .unwrap_or_else(|e| panic!("decode {}: {e}", path.display()))
        .to_rgba8()
}

fn project(cam: &CameraParams, p: Vec3) -> (i32, i32) {
    let clip = cam.proj * cam.view * p.extend(1.0);
    let ndc = clip.truncate() / clip.w;
    (
        ((ndc.x * 0.5 + 0.5) * CAPTURE_W as f32).round() as i32,
        ((0.5 - ndc.y * 0.5) * CAPTURE_H as f32).round() as i32,
    )
}

/// Mean colour (0..1) of a square window centred on a world point.
fn sample(img: &image::RgbaImage, cam: &CameraParams, p: Vec3, radius: i32) -> Vec3 {
    let (cx, cy) = project(cam, p);
    let mut acc = Vec3::ZERO;
    let mut n: f32 = 0.0;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let x = cx + dx;
            let y = cy + dy;
            if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
                continue;
            }
            let px = img.get_pixel(x as u32, y as u32).0;
            acc += Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 255.0;
            n += 1.0;
        }
    }
    acc / n.max(1.0)
}

fn luma(c: Vec3) -> f32 {
    0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z
}

fn point_delta(a: &image::RgbaImage, b: &image::RgbaImage, cam: &CameraParams, p: Vec3) -> f32 {
    (luma(sample(a, cam, p, 5)) - luma(sample(b, cam, p, 5))).abs()
}

fn mean_abs_diff(a: &image::RgbaImage, b: &image::RgbaImage) -> f32 {
    let mut acc = 0.0;
    let mut n: f32 = 0.0;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        for c in 0..3 {
            acc += (pa.0[c] as f32 - pb.0[c] as f32).abs() / 255.0;
            n += 1.0;
        }
    }
    acc / n.max(1.0)
}

fn append_metric(log: &mut Vec<String>, name: &str, value: f32) {
    log.push(format!("{name} {value:.4}"));
    println!("[i] {name} {value:.4}");
}

// -------------------------------------------------------------------- tests ----

const P_BASIN: Vec3 = Vec3::new(-54.0, 0.02, -13.2);
const P_DRY: Vec3 = Vec3::new(-58.2, 0.02, -13.2);
const P_COVER: Vec3 = Vec3::new(-50.6, 0.02, -13.2);
const P_LETTER: Vec3 = Vec3::new(-52.0, 3.4, -14.11);
/// Panel corner clear of the lettering and the bloom halo, used as the "dark
/// housing" sample for the emission gate.
const P_HOUSING: Vec3 = Vec3::new(-52.0, 4.07, -11.92);
const P_RECEIVER: Vec3 = Vec3::new(-51.6, 1.99, -13.2);

#[test]
fn wet_pooling_follows_basin_and_cover_at_the_market_reference_camera() {
    let Some((_instance, ctx)) = software_context() else {
        eprintln!("skip wet_pooling_follows_basin_and_cover: no software adapter");
        return;
    };
    // Gate I must pass on Performance without SSR.
    let mut renderer = Renderer::new_with_quality(ctx, QualityPreset::Performance);
    renderer.set_exposure_lock(Some(EXPOSURE));
    let scene = build_scene(&mut renderer);
    warm_up(&mut renderer, &scene);
    let cam = reference_camera();
    let lights = [spill_light(8.0)];
    let mut log = Vec::new();

    let masked = |renderer: &mut Renderer, rain: bool, name: &str| {
        let path = capture_path(name);
        render(renderer, &scene, rain, &lights, &path);
        load(&path)
    };
    let draw_variant =
        |renderer: &mut Renderer, ground: usize, tint: Vec3, rain: bool, name: &str| {
            set_weather(renderer, rain);
            let path = capture_path(name);
            renderer.capture_frame_png(
                &cam,
                &frame_params(),
                &[],
                &lights,
                &draws(&scene, ground, scene.sign_masked, tint),
                &[],
                &path,
            );
            load(&path)
        };

    let dry = masked(&mut renderer, false, "market_dry.png");
    let rain = masked(&mut renderer, true, "market_rain.png");
    let no_basin = draw_variant(
        &mut renderer,
        scene.ground_no_basin,
        Vec3::splat(2.2),
        true,
        "market_rain_no_basin_control.png",
    );
    let no_cover = draw_variant(
        &mut renderer,
        scene.ground_no_cover,
        Vec3::splat(2.2),
        true,
        "market_rain_no_cover_control.png",
    );
    let legacy_rain = {
        set_weather(&mut renderer, true);
        let path = capture_path("market_rain_legacy_mask_absent.png");
        renderer.capture_frame_png(
            &cam,
            &frame_params(),
            &[],
            &lights,
            &draws(
                &scene,
                scene.ground_legacy,
                scene.sign_legacy,
                Vec3::splat(2.2),
            ),
            &[],
            &path,
        );
        load(&path)
    };

    // Pooling signal: same weather and lighting, only the basin channel changes.
    let pool_signal = point_delta(&rain, &no_basin, &cam, P_BASIN);
    let non_basin_stability = point_delta(&rain, &no_basin, &cam, P_DRY);
    // Shelter: only the cover channel changes at the sheltered threshold.
    let cover_signal = point_delta(&rain, &no_cover, &cam, P_COVER);
    let open_stability = point_delta(&rain, &no_cover, &cam, P_BASIN);
    // Gate I dry/rain pair at the same pose, exposure fixed. This delta also carries
    // the rain haze, so it is gate evidence only; the isolated pooling signal above
    // (same weather, only the basin/cover channel changes) is the measurement.
    let rain_response = point_delta(&dry, &rain, &cam, P_BASIN);
    // Legacy control on identical content: the dry band must differ from the masked
    // material under the same rain, because the unmasked road wets everywhere.
    let legacy_dry_gap = point_delta(&rain, &legacy_rain, &cam, P_DRY);

    append_metric(&mut log, "pool_signal_basin", pool_signal);
    append_metric(&mut log, "pool_stability_dry_band", non_basin_stability);
    append_metric(&mut log, "cover_signal_sheltered", cover_signal);
    append_metric(&mut log, "cover_stability_open", open_stability);
    append_metric(&mut log, "dry_rain_response_basin", rain_response);
    append_metric(&mut log, "legacy_control_dry_band_gap", legacy_dry_gap);

    assert!(
        pool_signal > 0.015,
        "the gutter must respond to rain: {pool_signal:.4}"
    );
    assert!(
        non_basin_stability < 0.006,
        "the dry band must not respond to the basin mask: {non_basin_stability:.4}"
    );
    assert!(
        cover_signal > 0.02,
        "removing shelter must wet the threshold: {cover_signal:.4}"
    );
    assert!(
        open_stability < 0.006,
        "cover must not change the open gutter: {open_stability:.4}"
    );
    assert!(
        rain_response > 0.02,
        "same-pose dry/rain pair must show a wet response: {rain_response:.4}"
    );
    assert!(
        legacy_dry_gap > 0.02,
        "mask-absent control must wet the dry band: {legacy_dry_gap:.4}"
    );

    // Diagnostic capture of the pool weight actually used.
    renderer.set_debug_view(DebugView::WetPool);
    let debug_pool = capture_path("market_rain_debug_pool.png");
    render(&mut renderer, &scene, true, &lights, &debug_pool);
    renderer.set_debug_view(DebugView::Off);
    let pool_img = load(&debug_pool);
    let pool_basin = luma(sample(&pool_img, &cam, P_BASIN, 5));
    let pool_dry = luma(sample(&pool_img, &cam, P_DRY, 5));
    let pool_cover = luma(sample(&pool_img, &cam, P_COVER, 5));
    append_metric(&mut log, "debug_pool_basin", pool_basin);
    append_metric(&mut log, "debug_pool_dry_band", pool_dry);
    append_metric(&mut log, "debug_pool_sheltered", pool_cover);
    assert!(
        pool_basin > pool_dry + 0.25 && pool_basin > pool_cover + 0.25,
        "pool debug view must light the gutter and darken the dry/sheltered bands"
    );

    // With converged probes, identical inputs must produce identical pixels: all
    // numeric comparisons in this file depend on it.
    let repeat = capture_path("market_rain_repeat.png");
    render(&mut renderer, &scene, true, &lights, &repeat);
    assert_eq!(
        std::fs::read(&capture_path("market_rain.png")).unwrap(),
        std::fs::read(&repeat).unwrap(),
        "identical inputs must produce identical captures"
    );
    let _ = std::fs::remove_file(&repeat);

    std::fs::write(capture_path("metrics_wet.txt"), log.join("\n") + "\n").expect("write metrics");
}

#[test]
fn masked_emission_keeps_the_sign_housing_dark_and_the_glyphs_legible() {
    let Some((_instance, ctx)) = software_context() else {
        eprintln!("skip masked_emission_keeps_the_sign_housing_dark: no software adapter");
        return;
    };
    let mut renderer = Renderer::new_with_quality(ctx, QualityPreset::Standard);
    renderer.set_exposure_lock(Some(EXPOSURE));
    // The emission gate is a night-street sign: at noon the sky alone keeps every
    // housing bright and the test would measure daylight, not the mask.
    renderer.weather.time_of_day = 21.2;
    let scene = build_scene(&mut renderer);
    warm_up(&mut renderer, &scene);
    let cam = sign_camera();
    let tint = Vec3::splat(2.2);
    let mut log = Vec::new();
    let capture_sign =
        |renderer: &mut Renderer, sign: usize, exposure: f32, light: f32, name: &str| {
            renderer.set_exposure_lock(Some(exposure));
            let path = capture_path(name);
            renderer.capture_frame_png(
                &cam,
                &frame_params(),
                &[],
                &[spill_light(light)],
                &draws(&scene, scene.ground_masked, sign, tint),
                &[],
                &path,
            );
            load(&path)
        };

    let masked = capture_sign(
        &mut renderer,
        scene.sign_masked,
        1.0,
        8.0,
        "sign_fixed_exposure.png",
    );
    let legacy = capture_sign(
        &mut renderer,
        scene.sign_legacy,
        1.0,
        8.0,
        "sign_fixed_exposure_legacy_mask_absent.png",
    );
    let no_spill = capture_sign(
        &mut renderer,
        scene.sign_masked,
        1.0,
        0.0,
        "sign_fixed_exposure_no_spill.png",
    );

    let letters = luma(sample(&masked, &cam, P_LETTER, 4));
    let housing = luma(sample(&masked, &cam, P_HOUSING, 4));
    let legacy_housing = luma(sample(&legacy, &cam, P_HOUSING, 4));
    let legacy_letters = luma(sample(&legacy, &cam, P_LETTER, 4));
    let receiver_on = luma(sample(&masked, &cam, P_RECEIVER, 4));
    let receiver_off = luma(sample(&no_spill, &cam, P_RECEIVER, 4));

    append_metric(&mut log, "sign_letter_luma", letters);
    append_metric(&mut log, "sign_housing_luma_masked", housing);
    append_metric(&mut log, "sign_housing_luma_legacy", legacy_housing);
    append_metric(
        &mut log,
        "sign_glyph_contrast_masked",
        letters / housing.max(0.001),
    );
    append_metric(
        &mut log,
        "sign_glyph_contrast_legacy",
        legacy_letters / legacy_housing.max(0.001),
    );
    append_metric(&mut log, "receiver_luma_spill_on", receiver_on);
    append_metric(&mut log, "receiver_luma_spill_off", receiver_off);

    assert!(
        letters > 0.45 && letters > housing * 2.2,
        "white lettering must stay legible at fixed exposure: {letters:.3} vs {housing:.3}"
    );
    assert!(
        housing < 0.5,
        "the sign housing must stay dark, got {housing:.3}"
    );
    assert!(
        legacy_housing > housing + 0.03,
        "without the emission mask the housing lights up: {legacy_housing:.3} vs {housing:.3}"
    );
    assert!(
        receiver_on > receiver_off + 0.01,
        "the bounded spill light must land on the receiver below the sign: {receiver_on:.3} vs {receiver_off:.3}"
    );

    // Exposure sweep with the exposure pinned per shot: the glyphs must not collapse
    // into the housing when the iris moves one stop either way.
    let mut ratios = Vec::new();
    for (exposure, name) in [
        (0.7f32, "sign_exposure_low.png"),
        (1.4f32, "sign_exposure_high.png"),
    ] {
        let img = capture_sign(&mut renderer, scene.sign_masked, exposure, 8.0, name);
        let l = luma(sample(&img, &cam, P_LETTER, 4));
        let h = luma(sample(&img, &cam, P_HOUSING, 4));
        append_metric(
            &mut log,
            &format!("sign_contrast_exposure_{exposure:.1}"),
            l / h.max(0.001),
        );
        ratios.push(l / h.max(0.001));
    }
    assert!(
        ratios.iter().all(|r| *r > 1.8),
        "glyph contrast must survive an exposure shift, got {ratios:?}"
    );

    std::fs::write(capture_path("metrics_sign.txt"), log.join("\n") + "\n")
        .expect("write sign metrics");
}

#[test]
fn street_env_card_tints_wet_reflections_only_when_assigned() {
    let Some((_instance, ctx)) = software_context() else {
        eprintln!("skip street_env_card_tints_wet_reflections: no software adapter");
        return;
    };
    let mut renderer = Renderer::new_with_quality(ctx, QualityPreset::Performance);
    renderer.set_exposure_lock(Some(EXPOSURE));
    let scene = build_scene(&mut renderer);
    warm_up(&mut renderer, &scene);
    let cam = reference_camera();
    let lights = [spill_light(8.0)];

    let sky_only = capture_path("street_env_card_none.png");
    render(&mut renderer, &scene, true, &lights, &sky_only);

    let mut faces = [Vec3::splat(0.05); 6];
    faces[engine_render::ENV_FACE_POS_Y] = Vec3::new(0.85, 0.62, 0.18);
    faces[engine_render::ENV_FACE_POS_X] = Vec3::new(0.55, 0.30, 0.10);
    renderer.set_street_env_card(Some(StreetEnvCard::new(faces, 1.0)));
    assert_eq!(renderer.street_env_strength(), 1.0);
    let with_card = capture_path("street_env_card_warm.png");
    render(&mut renderer, &scene, true, &lights, &with_card);

    let none_img = load(&sky_only);
    let card_img = load(&with_card);
    let diff = mean_abs_diff(&none_img, &card_img);
    let basin_none = sample(&none_img, &cam, P_BASIN, 5);
    let basin_card = sample(&card_img, &cam, P_BASIN, 5);
    let warm_none = basin_none.x - basin_none.z;
    let warm_card = basin_card.x - basin_card.z;
    let mut log = Vec::new();
    append_metric(&mut log, "env_card_mean_abs_diff", diff);
    append_metric(&mut log, "env_card_warm_shift_without", warm_none);
    append_metric(&mut log, "env_card_warm_shift_with", warm_card);
    assert!(
        diff > 0.01,
        "a baked street card must change the wet reflection: {diff:.5}"
    );
    assert!(
        warm_card > warm_none,
        "the warm card must push the wet gutter warmer: {warm_card:.4} vs {warm_none:.4}"
    );

    // Removing the card restores the sky fallback (no recapture drift).
    renderer.set_street_env_card(None);
    assert_eq!(renderer.street_env_strength(), 0.0);
    let back_to_sky = capture_path("street_env_card_removed.png");
    render(&mut renderer, &scene, true, &lights, &back_to_sky);
    let restored = mean_abs_diff(&none_img, &load(&back_to_sky));
    append_metric(&mut log, "env_card_restore_drift", restored);
    assert!(
        restored < 0.002,
        "clearing the card must restore the analytic sky reflection, drift {restored:.5}"
    );

    std::fs::write(capture_path("metrics_env.txt"), log.join("\n") + "\n")
        .expect("write env metrics");
}

#[test]
fn debug_views_expose_roughness_cover_and_emission() {
    let Some((_instance, ctx)) = software_context() else {
        eprintln!("skip debug_views_expose_roughness_cover_and_emission: no software adapter");
        return;
    };
    let mut renderer = Renderer::new_with_quality(ctx, QualityPreset::Performance);
    renderer.set_exposure_lock(Some(EXPOSURE));
    let scene = build_scene(&mut renderer);
    warm_up(&mut renderer, &scene);
    let cam = reference_camera();
    let lights = [spill_light(8.0)];

    for (view, name) in [
        (DebugView::Roughness, "debug_roughness.png"),
        (DebugView::Emission, "debug_emission.png"),
        (DebugView::Cover, "debug_cover.png"),
        (DebugView::GeometricUp, "debug_geometric_up_basin.png"),
        (DebugView::StreetEnv, "debug_street_env.png"),
    ] {
        renderer.set_debug_view(view);
        render(&mut renderer, &scene, true, &lights, &capture_path(name));
    }
    renderer.set_debug_view(DebugView::Off);

    let cover = load(&capture_path("debug_cover.png"));
    let emission = load(&capture_path("debug_emission.png"));
    let roughness = load(&capture_path("debug_roughness.png"));
    let up_basin = load(&capture_path("debug_geometric_up_basin.png"));

    let cover_open = luma(sample(&cover, &cam, P_BASIN, 5));
    let cover_shelter = luma(sample(&cover, &cam, P_COVER, 5));
    assert!(
        cover_shelter > cover_open + 0.2,
        "cover view must separate the sheltered threshold: {cover_shelter:.3} vs {cover_open:.3}"
    );

    let letters = luma(sample(&emission, &cam, P_LETTER, 4));
    let housing = luma(sample(&emission, &cam, P_HOUSING, 4));
    assert!(
        letters > housing + 0.3,
        "emission view must show letters with a dark housing: {letters:.3} vs {housing:.3}"
    );

    // The geometric-up view carries R = geometric up, G = basin, B = cover.
    let basin_channel = sample(&up_basin, &cam, P_BASIN, 5).y;
    let dry_channel = sample(&up_basin, &cam, P_DRY, 5).y;
    assert!(
        basin_channel > dry_channel + 0.2,
        "geometric-up view must carry the basin mask: {basin_channel:.3} vs {dry_channel:.3}"
    );
    assert!(
        mean_abs_diff(&roughness, &cover) > 0.02,
        "diagnostic views must be distinct images"
    );
}
