//! CPU preview for the v0.2.3 minimap renderer.
//!
//! Builds a small Central fixture (waterfront roads, lane guide lines, six
//! building footprints, a district tint and extraction/mission/POI markers),
//! renders one fixed north-up panel and one player-centred panel, then rasterises
//! the HUD vertices into `docs/media/v023-minimap-preview.png`. No GPU or window
//! is created, so it runs on a headless machine.

use engine_render::minimap::{
    MinimapBuilding, MinimapData, MinimapDistrict, MinimapIcon, MinimapIconKind, MinimapLane,
    MinimapMarker, MinimapMarkerKind, MinimapPose, MinimapRenderer, MinimapRoad, MinimapRoadClass,
    MinimapStyle, MinimapView,
};
use engine_render::{HudVertex, UiLayout, UiRect};
use glam::Vec2;
use image::{Rgba, RgbaImage};
use std::fs;
use std::path::PathBuf;

const IMAGE_WIDTH: u32 = 912;
const IMAGE_HEIGHT: u32 = 480;

fn main() {
    let layout = UiLayout::new(1920, 1080, 1.0, None);
    let fixed_panel = UiRect {
        x: 48.0,
        y: 56.0,
        w: 384.0,
        h: 384.0,
    };
    let follow_panel = UiRect {
        x: 480.0,
        y: 56.0,
        w: 384.0,
        h: 384.0,
    };
    let data = central_fixture();
    let pose = MinimapPose {
        position: Vec2::new(250.0, 350.0),
        yaw: 0.6,
    };
    let icons = [
        MinimapIcon {
            kind: MinimapIconKind::Police,
            pos: Vec2::new(330.0, 370.0),
            yaw: 0.0,
        },
        MinimapIcon {
            kind: MinimapIconKind::Vehicle,
            pos: Vec2::new(230.0, 396.0),
            yaw: 0.1,
        },
        MinimapIcon {
            kind: MinimapIconKind::Fixer,
            pos: Vec2::new(470.0, 270.0),
            yaw: 0.0,
        },
        MinimapIcon {
            kind: MinimapIconKind::Objective,
            pos: Vec2::new(900.0, 620.0),
            yaw: 0.0,
        },
    ];
    let style = MinimapStyle {
        zoom: 0.8,
        ..MinimapStyle::default()
    };
    let mut renderer = MinimapRenderer::new(style);
    let mut vertices = Vec::new();
    let fixed = renderer.draw(
        &data,
        pose,
        MinimapView::Fixed(data.bounds().expect("fixture bounds")),
        &icons,
        &layout,
        fixed_panel,
        &mut vertices,
    );
    let follow = renderer.draw(
        &data,
        pose,
        MinimapView::Follow,
        &icons,
        &layout,
        follow_panel,
        &mut vertices,
    );

    let image = rasterize(&vertices, IMAGE_WIDTH, IMAGE_HEIGHT);
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/media/v023-minimap-preview.png");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create preview directory");
    }
    image.save(&path).expect("write preview png");
    println!(
        "minimap preview: {} ({}x{}, {} vertices)",
        path.display(),
        IMAGE_WIDTH,
        IMAGE_HEIGHT,
        vertices.len()
    );
    println!(
        "fixed: {} static tris, {} static / {} icon verts, {} clamped, {} culled, {} builds",
        fixed.cached_triangles,
        fixed.static_vertices,
        fixed.icon_vertices,
        fixed.clamped_icons,
        fixed.culled_icons,
        fixed.static_builds
    );
    println!(
        "follow: {} static tris, {} static / {} icon verts, {} clamped, {} culled, {} builds",
        follow.cached_triangles,
        follow.static_vertices,
        follow.icon_vertices,
        follow.clamped_icons,
        follow.culled_icons,
        follow.static_builds
    );
}

fn road(points: &[(f32, f32)], class: MinimapRoadClass, width_m: f32) -> MinimapRoad {
    MinimapRoad {
        points: points.iter().map(|(x, z)| Vec2::new(*x, *z)).collect(),
        class,
        width_m,
    }
}

fn lane(points: &[(f32, f32)]) -> MinimapLane {
    MinimapLane {
        points: points.iter().map(|(x, z)| Vec2::new(*x, *z)).collect(),
        width_m: 3.4,
    }
}

fn building(x0: f32, z0: f32, x1: f32, z1: f32, height_m: f32) -> MinimapBuilding {
    MinimapBuilding {
        footprint: vec![
            Vec2::new(x0, z0),
            Vec2::new(x1, z0),
            Vec2::new(x1, z1),
            Vec2::new(x0, z1),
        ],
        height_m,
    }
}

fn central_fixture() -> MinimapData {
    MinimapData {
        revision: 1,
        roads: vec![
            road(
                &[(20.0, 450.0), (580.0, 450.0)],
                MinimapRoadClass::Highway,
                24.0,
            ),
            road(
                &[(20.0, 390.0), (580.0, 390.0)],
                MinimapRoadClass::Arterial,
                20.0,
            ),
            road(
                &[(20.0, 310.0), (580.0, 310.0)],
                MinimapRoadClass::UrbanMain,
                16.0,
            ),
            road(
                &[(250.0, 80.0), (250.0, 450.0)],
                MinimapRoadClass::SideStreet,
                12.0,
            ),
            road(
                &[(360.0, 300.0), (470.0, 150.0), (520.0, 80.0)],
                MinimapRoadClass::SideStreet,
                10.0,
            ),
            road(
                &[(330.0, 150.0), (330.0, 390.0)],
                MinimapRoadClass::Alley,
                6.0,
            ),
            road(
                &[(100.0, 450.0), (160.0, 420.0), (210.0, 400.0)],
                MinimapRoadClass::Flyover,
                8.0,
            ),
        ],
        lanes: vec![
            lane(&[(20.0, 384.0), (580.0, 384.0)]),
            lane(&[(20.0, 396.0), (580.0, 396.0)]),
            lane(&[(20.0, 304.0), (580.0, 304.0)]),
            lane(&[(20.0, 316.0), (580.0, 316.0)]),
            lane(&[(245.0, 80.0), (245.0, 450.0)]),
            lane(&[(255.0, 80.0), (255.0, 450.0)]),
        ],
        buildings: vec![
            building(90.0, 410.0, 170.0, 470.0, 210.0),
            building(200.0, 400.0, 290.0, 450.0, 180.0),
            building(330.0, 330.0, 420.0, 390.0, 180.0),
            building(440.0, 250.0, 510.0, 320.0, 315.0),
            building(280.0, 240.0, 350.0, 290.0, 140.0),
            building(420.0, 150.0, 470.0, 210.0, 90.0),
        ],
        districts: vec![MinimapDistrict {
            name: "Central".into(),
            polygon: vec![
                Vec2::new(20.0, 60.0),
                Vec2::new(580.0, 60.0),
                Vec2::new(580.0, 520.0),
                Vec2::new(20.0, 520.0),
            ],
            tint: [0.10, 0.36, 0.42, 0.18],
        }],
        markers: vec![
            MinimapMarker {
                pos: Vec2::new(130.0, 440.0),
                kind: MinimapMarkerKind::Extraction,
            },
            MinimapMarker {
                pos: Vec2::new(375.0, 360.0),
                kind: MinimapMarkerKind::Mission,
            },
            MinimapMarker {
                pos: Vec2::new(300.0, 350.0),
                kind: MinimapMarkerKind::Poi,
            },
        ],
        ..MinimapData::default()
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
