//! Headless minimap captures (`--minimap-capture <dir>`).
//!
//! The v0.2.9 minimap/metamap work needs pictures at two scales: the shipped
//! 42-chunk slice exactly as the runtime draws it today, and the walled-city
//! expansion at district and full-city zoom. No window, GPU or audio device is
//! opened: the renderer emits HUD triangles, this module rasterises them into
//! PNGs, and the process exits before the event loop is created.
//!
//! Run:
//!
//! ```text
//! cargo run -p GTCSA -- --minimap-capture captures/v029
//! ```
//!
//! Each capture prints its vertex budget, LOD, gate count and file SHA-256, so
//! the release report can quote exact numbers.

use std::path::{Path, PathBuf};

use engine_render::{
    HudVertex, MinimapBounds, MinimapData, MinimapPose, MinimapRenderer, MinimapStyle, MinimapView,
    UiLayout, UiRect,
};
use glam::Vec2;
use image::{Rgba, RgbaImage};

/// Reference-pixel panel the HUD actually uses (1920x1080 layout units).
const PANEL: f32 = 136.0;
/// Integer upscale for the published captures; the 1:1 render is what the HUD
/// draws, the upscale only makes it readable in a report.
const UPSCALE: u32 = 4;

/// One rendered capture.
struct Capture {
    name: &'static str,
    image: RgbaImage,
    vertices: usize,
    chrome_vertices: usize,
    static_vertices: usize,
    icon_vertices: usize,
    budget: usize,
    cached_triangles: usize,
    budget_hit: bool,
    lod: &'static str,
    gates_drawn: usize,
    gates_merged: usize,
}

impl Capture {
    fn upscaled(&self) -> RgbaImage {
        image::imageops::resize(
            &self.image,
            self.image.width() * UPSCALE,
            self.image.height() * UPSCALE,
            image::imageops::FilterType::Nearest,
        )
    }
}

/// Renders every capture into `dir` and returns a one-line-per-file summary.
pub fn run(dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let mut report = String::new();

    for capture in captures()? {
        for (suffix, image) in [("", capture.upscaled()), ("-1x", capture.image.clone())] {
            let path: PathBuf = dir.join(format!("{}{suffix}.png", capture.name));
            image
                .save(&path)
                .map_err(|err| format!("{}: {err}", path.display()))?;
            let digest = sha256_file(&path)?;
            report.push_str(&format!(
                "{} {}x{} sha256={} vertices={} (chrome={} static={} icons={}) budget={} tris={} clipped={} lod={} gates={}+{}merged\n",
                path.display(),
                image.width(),
                image.height(),
                digest,
                capture.vertices,
                capture.chrome_vertices,
                capture.static_vertices,
                capture.icon_vertices,
                capture.budget,
                capture.cached_triangles,
                capture.budget_hit,
                capture.lod,
                capture.gates_drawn,
                capture.gates_merged,
            ));
        }
    }
    Ok(report)
}

fn captures() -> Result<Vec<Capture>, String> {
    let layout = UiLayout::new(1920, 1080, 1.0, None);
    let panel = UiRect {
        x: 0.0,
        y: 0.0,
        w: PANEL,
        h: PANEL,
    };

    // The shipped 42-chunk Chongqing slice, built exactly as `GameApp::new`
    // builds it (compiled district rows + ledger markers + CQ lanes).
    let slice_map = crate::city_chunks::geography_cq::metamap();
    let slice_lots = crate::city_chunks::geography_cq::lot_aabbs();
    let (slice_data, slice_index) = crate::minimap_data::build_compiled_minimap(
        &crate::w4_manifest::DistrictSelector::all_enabled(),
        slice_map,
        &slice_lots,
    )?;
    let slice_overview = crate::minimap_data::build_minimap_overview(&slice_data);
    let (lo, hi) = crate::city_chunks::geography_cq::playable_bounds();
    let slice_bounds = MinimapBounds::new(Vec2::new(lo.x, lo.z), Vec2::new(hi.x, hi.z));
    let spawn = crate::city_chunks::geography_cq::spawn_pose();
    let slice_pose = MinimapPose {
        position: Vec2::new(spawn.x, spawn.z),
        yaw: 0.6,
    };

    // The walled-city expansion.
    let walled = crate::walled_city::document();
    let (city_data, city_index) = walled.minimap();
    let city_overview = walled.overview();
    let city_bounds = walled.chunk_bounds();
    let city_center = city_bounds.center();
    let district_bounds = MinimapBounds::from_center_half(city_center, Vec2::splat(750.0));
    // "Compiles and validates": the expansion metamap is built and checked
    // before a single triangle is emitted.
    let city_metamap = walled.metamap();
    city_metamap
        .validate()
        .map_err(|err| format!("walled-city metamap: {err}"))?;
    // The slice's own geography, without the compiled Hong Kong district rows
    // the runtime overlay carries today (kept as a diagnostic picture).
    let slice_native = crate::minimap_data::build_minimap_data(
        slice_map,
        &slice_lots,
        &crate::minimap_data::city_district_polygons(slice_map),
        &[],
    );

    let mut out = Vec::with_capacity(4);
    out.push(render(
        "v029-slice-follow",
        &slice_data,
        slice_pose,
        MinimapView::Follow,
        &layout,
        panel,
    ));
    out.push(render(
        "v029-slice-fixed",
        &slice_overview,
        MinimapPose::default(),
        MinimapView::Fixed(slice_bounds),
        &layout,
        panel,
    ));
    out.push(render(
        "v029-slice-native",
        &slice_native,
        slice_pose,
        MinimapView::Follow,
        &layout,
        panel,
    ));
    out.push(render(
        "v029-slice-native-fixed",
        &slice_native,
        MinimapPose::default(),
        MinimapView::Fixed(slice_bounds),
        &layout,
        panel,
    ));
    out.push(render(
        "v029-city-district",
        &city_data,
        MinimapPose::default(),
        MinimapView::Fixed(district_bounds),
        &layout,
        panel,
    ));
    out.push(render(
        "v029-city-overview",
        &city_overview,
        MinimapPose::default(),
        MinimapView::Fixed(city_bounds),
        &layout,
        panel,
    ));

    // The captions quote the ids the documents were built from, so a dropped
    // row shows up in the capture log as well as in the tests.
    eprintln!(
        "[minimap-capture] slice chunks={} lanes={} markers={} | city chunks={} lanes={} blocks={} gates={} districts={} metamap_nodes={} metamap_lanes={}",
        slice_index.chunk_ids.len(),
        slice_index.lane_ids.len(),
        slice_index.marker_ids.len(),
        city_index.chunk_ids.len(),
        city_index.lane_ids.len(),
        city_index.block_ids.len(),
        city_index.gate_ids.len(),
        city_index.district_ids.len(),
        city_metamap.nodes.len(),
        city_metamap.lanes.len(),
    );
    Ok(out)
}

fn render(
    name: &'static str,
    data: &MinimapData,
    pose: MinimapPose,
    view: MinimapView,
    layout: &UiLayout,
    panel: UiRect,
) -> Capture {
    let mut renderer = MinimapRenderer::new(MinimapStyle::default());
    let mut vertices = Vec::new();
    let stats = renderer.draw(data, pose, view, &[], layout, panel, &mut vertices);
    Capture {
        name,
        image: rasterize(&vertices, PANEL as u32, PANEL as u32),
        vertices: stats.total_vertices,
        chrome_vertices: stats.chrome_vertices,
        static_vertices: stats.static_vertices,
        icon_vertices: stats.icon_vertices,
        budget: stats.budget,
        cached_triangles: stats.cached_triangles,
        budget_hit: stats.budget_hit,
        lod: match stats.lod {
            engine_render::MinimapLod::Follow => "follow",
            engine_render::MinimapLod::District => "district",
            engine_render::MinimapLod::Overview => "overview",
        },
        gates_drawn: stats.gates_drawn,
        gates_merged: stats.gates_merged,
    }
}

fn rasterize(vertices: &[HudVertex], width: u32, height: u32) -> RgbaImage {
    let mut image = RgbaImage::from_pixel(width, height, Rgba([7, 10, 16, 255]));
    for triangle in vertices.chunks_exact(3) {
        let points = [
            Vec2::new(triangle[0].pos[0], triangle[0].pos[1]),
            Vec2::new(triangle[1].pos[0], triangle[1].pos[1]),
            Vec2::new(triangle[2].pos[0], triangle[2].pos[1]),
        ];
        let area = edge(points[0], points[1], points[2]);
        if area.abs() < 1.0e-6 {
            continue;
        }
        let min_x = points[0]
            .x
            .min(points[1].x)
            .min(points[2].x)
            .floor()
            .max(0.0) as u32;
        let max_x = points[0]
            .x
            .max(points[1].x)
            .max(points[2].x)
            .ceil()
            .min((width - 1) as f32) as u32;
        let min_y = points[0]
            .y
            .min(points[1].y)
            .min(points[2].y)
            .floor()
            .max(0.0) as u32;
        let max_y = points[0]
            .y
            .max(points[1].y)
            .max(points[2].y)
            .ceil()
            .min((height - 1) as f32) as u32;
        let color = triangle[0].color;
        let alpha = (color[3].clamp(0.0, 1.0) * 255.0).round() as u32;
        if alpha == 0 {
            continue;
        }
        let source = [
            (color[0].clamp(0.0, 1.0) * 255.0).round() as u32,
            (color[1].clamp(0.0, 1.0) * 255.0).round() as u32,
            (color[2].clamp(0.0, 1.0) * 255.0).round() as u32,
        ];
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let sample = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w0 = edge(points[1], points[2], sample) / area;
                let w1 = edge(points[2], points[0], sample) / area;
                let w2 = edge(points[0], points[1], sample) / area;
                if w0 < -1.0e-4 || w1 < -1.0e-4 || w2 < -1.0e-4 {
                    continue;
                }
                let pixel = image.get_pixel_mut(x, y);
                for channel in 0..3 {
                    let destination = pixel[channel] as u32;
                    pixel[channel] =
                        ((source[channel] * alpha + destination * (255 - alpha)) / 255) as u8;
                }
                pixel[3] = 255;
            }
        }
    }
    image
}

fn edge(a: Vec2, b: Vec2, point: Vec2) -> f32 {
    (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
    Ok(digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
