//! GTCSA adapter: bakes the committed city metamap, the C2 building lots and the
//! gameplay anchors into the neutral [`MinimapData`] the renderer consumes.
//!
//! `engine_render::minimap` deliberately knows nothing about GTCSA's schema, so
//! this file is the single translation layer: lane polylines become roads,
//! lot AABBs become building footprints, chunks become district shading and
//! extraction / mission / fixer anchors become static markers.

use crate::metamap::schema::{CityMetaMap, DistrictId, LaneKindTag, RoadClass};
use engine_core::Aabb;
use engine_render::{
    MinimapBounds, MinimapBuilding, MinimapData, MinimapDistrict, MinimapMarker, MinimapMarkerKind,
    MinimapProjection, MinimapRoad, MinimapRoadClass,
};
use glam::{Vec2, Vec3};

/// One district footprint handed to the adapter by the map layer.
#[derive(Clone, Debug, PartialEq)]
pub struct DistrictPolygon {
    pub name: String,
    pub tint: [f32; 4],
    pub polygon: Vec<Vec2>,
}

/// One static map marker (extraction, mission or point of interest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapMarker {
    pub pos: Vec3,
    pub kind: MinimapMarkerKind,
}

/// Maps a metamap road class onto the minimap palette.
pub const fn road_class(class: RoadClass) -> MinimapRoadClass {
    match class {
        RoadClass::WaterfrontHighway => MinimapRoadClass::Highway,
        RoadClass::TramArterial => MinimapRoadClass::Arterial,
        RoadClass::UrbanMain => MinimapRoadClass::UrbanMain,
        RoadClass::SideStreet => MinimapRoadClass::SideStreet,
        RoadClass::SteepAlley => MinimapRoadClass::Alley,
        RoadClass::ElevatedFlyover => MinimapRoadClass::Flyover,
    }
}

/// Stable tint per district so the full map reads like the C1 zoning.
pub const fn district_tint(district: DistrictId) -> [f32; 4] {
    match district {
        DistrictId::SheungWan => [0.16, 0.13, 0.11, 0.55],
        DistrictId::Central => [0.10, 0.15, 0.22, 0.55],
        DistrictId::Admiralty => [0.10, 0.20, 0.16, 0.55],
        DistrictId::WanChai => [0.22, 0.11, 0.16, 0.55],
        DistrictId::MidLevels => [0.18, 0.17, 0.10, 0.55],
    }
}

pub const fn district_label(district: DistrictId) -> &'static str {
    match district {
        DistrictId::SheungWan => "SHEUNG WAN",
        DistrictId::Central => "CENTRAL",
        DistrictId::Admiralty => "ADMIRALTY",
        DistrictId::WanChai => "WAN CHAI",
        DistrictId::MidLevels => "MID-LEVELS",
    }
}

/// Footprint rectangle for an axis-aligned building box, in world XZ.
pub fn aabb_footprint(bounds: Aabb) -> Vec<Vec2> {
    vec![
        Vec2::new(bounds.min.x, bounds.min.z),
        Vec2::new(bounds.max.x, bounds.min.z),
        Vec2::new(bounds.max.x, bounds.max.z),
        Vec2::new(bounds.min.x, bounds.max.z),
    ]
}

/// Chunk rectangles grouped by district, so the full map shows the five C1
/// districts without a hand-authored polygon file.
pub fn city_district_polygons(map: &CityMetaMap) -> Vec<DistrictPolygon> {
    let size = map.chunk_size_m.max(1.0);
    map.chunks
        .iter()
        .map(|chunk| {
            let origin = chunk.coord.origin();
            let (x, z) = (origin.x, origin.z);
            DistrictPolygon {
                name: district_label(chunk.district).to_string(),
                tint: district_tint(chunk.district),
                polygon: vec![
                    Vec2::new(x, z),
                    Vec2::new(x + size, z),
                    Vec2::new(x + size, z + size),
                    Vec2::new(x, z + size),
                ],
            }
        })
        .collect()
}

/// Builds the minimap document from the metamap, building AABBs, district
/// polygons and static markers.
///
/// Junction connector lanes are dropped: they are 2–4 m stubs that would only
/// thicken the crossroads, and keeping the 421 carriageway lanes under the
/// renderer's `4096` vertex budget keeps the follow view crisp.
pub fn build_minimap_data(
    map: &CityMetaMap,
    building_aabbs: &[Aabb],
    districts: &[DistrictPolygon],
    markers: &[MapMarker],
) -> MinimapData {
    let mut roads = Vec::with_capacity(map.lanes.len());
    for lane in &map.lanes {
        if lane.lane_kind == LaneKindTag::Junction {
            continue;
        }
        let mut points = lane
            .control_points
            .iter()
            .map(|p| Vec2::new(p[0], p[2]))
            .collect::<Vec<_>>();
        if points.len() < 2
            && let Some((start, end)) = map.lane_ends(lane.id)
        {
            points = vec![Vec2::new(start.x, start.z), Vec2::new(end.x, end.z)];
        }
        points.retain(|p| p.is_finite());
        if points.len() < 2 {
            continue;
        }
        roads.push(MinimapRoad {
            points,
            class: road_class(lane.class),
            // Two lanes of a carriageway read as one band on the minimap.
            width_m: (lane.width_m * 2.0).max(road_class(lane.class).default_width_m() * 0.4),
        });
    }

    let buildings = building_aabbs
        .iter()
        .map(|bounds| MinimapBuilding {
            footprint: aabb_footprint(*bounds),
            height_m: (bounds.max.y - bounds.min.y).max(0.0),
        })
        .collect();

    let districts = districts
        .iter()
        .map(|district| MinimapDistrict {
            name: district.name.clone(),
            polygon: district.polygon.clone(),
            tint: district.tint,
        })
        .collect();

    let markers = markers
        .iter()
        .filter(|marker| marker.pos.is_finite())
        .map(|marker| MinimapMarker {
            pos: Vec2::new(marker.pos.x, marker.pos.z),
            kind: marker.kind,
        })
        .collect();

    MinimapData {
        revision: 1,
        roads,
        lanes: Vec::new(),
        buildings,
        districts,
        markers,
    }
}

/// Coarse full-map document for the `Fixed` view: major roads, district shading
/// and markers only. The 136 reference-pixel panel cannot resolve side streets
/// or building footprints, and dropping them keeps the full map inside the
/// renderer's 4096-vertex budget instead of truncating it.
pub fn build_minimap_overview(data: &MinimapData) -> MinimapData {
    // One merged zoning rectangle per district: the 60 per-chunk rectangles
    // would cost more vertices than the full map has left.
    let mut zones: Vec<MinimapDistrict> = Vec::new();
    for district in &data.districts {
        let Some(first) = district.polygon.first().copied() else {
            continue;
        };
        let (mut min, mut max) = (first, first);
        for point in &district.polygon {
            min = min.min(*point);
            max = max.max(*point);
        }
        if let Some(existing) = zones.iter_mut().find(|zone| zone.name == district.name) {
            for point in &existing.polygon {
                min = min.min(*point);
                max = max.max(*point);
            }
            existing.polygon = rect(min, max);
        } else {
            zones.push(MinimapDistrict {
                name: district.name.clone(),
                polygon: rect(min, max),
                tint: district.tint,
            });
        }
    }
    MinimapData {
        revision: data.revision + 1,
        roads: data
            .roads
            .iter()
            .filter(|road| {
                matches!(
                    road.class,
                    MinimapRoadClass::Highway | MinimapRoadClass::Arterial
                )
            })
            .cloned()
            .collect(),
        lanes: Vec::new(),
        buildings: Vec::new(),
        districts: zones,
        markers: data.markers.clone(),
    }
}

/// XZ rectangle polygon.
fn rect(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

/// Bounds of the playable city envelope (`CITY_BOUNDS` XZ), for the fixed view.
pub fn city_bounds() -> MinimapBounds {
    let lo = crate::city_chunks::geography::CITY_BOUNDS_MIN;
    let hi = crate::city_chunks::geography::CITY_BOUNDS_MAX;
    MinimapBounds::new(Vec2::new(lo.x, lo.z), Vec2::new(hi.x, hi.z))
}

/// Full-map projection for a HUD panel, honouring the panel aspect ratio.
pub fn fixed_projection(panel: engine_render::UiRect) -> MinimapProjection {
    MinimapProjection::fit(panel, city_bounds())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city_chunks::geography::city_metamap;
    use engine_render::UiRect;

    #[test]
    fn adapter_drops_junction_stubs_and_keeps_carriageways() {
        let map = city_metamap();
        let data = build_minimap_data(map, &[], &[], &[]);
        let carriageways = map
            .lanes
            .iter()
            .filter(|lane| lane.lane_kind != LaneKindTag::Junction)
            .count();
        assert_eq!(data.roads.len(), carriageways);
        assert!(data.roads.len() > 300);
        assert!(data.roads.iter().all(|road| road.points.len() >= 2));
    }

    #[test]
    fn adapter_maps_every_road_class() {
        assert_eq!(
            road_class(RoadClass::WaterfrontHighway),
            MinimapRoadClass::Highway
        );
        assert_eq!(
            road_class(RoadClass::TramArterial),
            MinimapRoadClass::Arterial
        );
        assert_eq!(
            road_class(RoadClass::UrbanMain),
            MinimapRoadClass::UrbanMain
        );
        assert_eq!(
            road_class(RoadClass::SideStreet),
            MinimapRoadClass::SideStreet
        );
        assert_eq!(road_class(RoadClass::SteepAlley), MinimapRoadClass::Alley);
        assert_eq!(
            road_class(RoadClass::ElevatedFlyover),
            MinimapRoadClass::Flyover
        );
    }

    #[test]
    fn buildings_and_districts_survive_the_translation() {
        let map = city_metamap();
        let aabbs = [
            Aabb::from_center_half(Vec3::new(10.0, 8.0, 20.0), Vec3::new(4.0, 8.0, 6.0)),
            Aabb::from_center_half(Vec3::new(-30.0, 12.0, -5.0), Vec3::new(3.0, 12.0, 3.0)),
        ];
        let districts = city_district_polygons(map);
        let data = build_minimap_data(map, &aabbs, &districts, &[]);
        assert_eq!(data.buildings.len(), 2);
        assert_eq!(data.districts.len(), map.chunks.len());
        assert_eq!(data.buildings[0].height_m, 16.0);
        let first = &data.buildings[0].footprint;
        assert_eq!(first.len(), 4);
        assert!((first[0] - Vec2::new(6.0, 14.0)).length() < 1e-4);
        assert!((first[2] - Vec2::new(14.0, 26.0)).length() < 1e-4);
    }

    #[test]
    fn markers_keep_their_kind_and_drop_non_finite_points() {
        let map = city_metamap();
        let markers = [
            MapMarker {
                pos: Vec3::new(12.0, 1.0, -8.0),
                kind: MinimapMarkerKind::Extraction,
            },
            MapMarker {
                pos: Vec3::new(f32::NAN, 0.0, 0.0),
                kind: MinimapMarkerKind::Poi,
            },
        ];
        let data = build_minimap_data(map, &[], &[], &markers);
        assert_eq!(data.markers.len(), 1);
        assert_eq!(data.markers[0].kind, MinimapMarkerKind::Extraction);
        assert_eq!(
            data.markers[0].kind.icon_kind(),
            engine_render::MinimapIconKind::Extraction
        );
        assert_eq!(data.markers[0].pos, Vec2::new(12.0, -8.0));
    }

    #[test]
    fn fixed_projection_covers_the_city_and_clamps_markers() {
        let panel = UiRect {
            x: 0.0,
            y: 0.0,
            w: 136.0,
            h: 136.0,
        };
        let projection = fixed_projection(panel);
        let bounds = city_bounds();
        // The city envelope projects inside the panel rect.
        for corner in [
            bounds.min,
            Vec2::new(bounds.max.x, bounds.min.y),
            bounds.max,
            Vec2::new(bounds.min.x, bounds.max.y),
        ] {
            let screen = projection.project(corner);
            assert!(screen.x >= panel.x - 0.5 && screen.x <= panel.right() + 0.5);
            assert!(screen.y >= panel.y - 0.5 && screen.y <= panel.bottom() + 0.5);
        }
        // A point outside the map clamps to the panel edge with a `true` flag.
        let (clamped, was_clamped) =
            projection.clamp_to_panel(Vec2::new(bounds.max.x + 2_000.0, 0.0), 2.0);
        assert!(was_clamped);
        assert!(clamped.x <= panel.right() - 2.0 + 0.5);
    }

    #[test]
    fn projection_round_trips_world_points() {
        let panel = UiRect {
            x: 40.0,
            y: 12.0,
            w: 256.0,
            h: 180.0,
        };
        let projection = fixed_projection(panel);
        for point in [Vec2::new(0.0, 0.0), Vec2::new(320.0, -120.0)] {
            let screen = projection.project(point);
            let back = projection.unproject(screen);
            assert!((back - point).length() < 0.5, "{back:?} != {point:?}");
        }
    }

    #[test]
    fn overview_keeps_major_roads_and_drops_the_detail_layers() {
        let map = city_metamap();
        let data = build_minimap_data(map, &[], &city_district_polygons(map), &[]);
        let overview = build_minimap_overview(&data);
        assert!(!data.roads.is_empty());
        assert!(overview.roads.len() < data.roads.len());
        assert!(overview.buildings.is_empty());
        assert_eq!(
            overview.districts.len(),
            data.districts
                .iter()
                .map(|district| district.name.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        );
        assert!(
            overview.districts.len() <= 5,
            "districts were not merged: {}",
            overview.districts.len()
        );
        assert!(
            overview.roads.iter().all(|road| matches!(
                road.class,
                MinimapRoadClass::Highway | MinimapRoadClass::Arterial
            )),
            "overview kept a side street"
        );
    }

    #[test]
    fn data_bounds_cover_the_authored_city() {
        let map = city_metamap();
        let data = build_minimap_data(map, &[], &city_district_polygons(map), &[]);
        let bounds = data.bounds().expect("bounds");
        let city = city_bounds();
        assert!(bounds.contains(city.min));
        assert!(bounds.contains(city.max));
    }
}
