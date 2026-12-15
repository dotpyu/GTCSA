//! v0.2.3 minimap renderer.
//!
//! This module is deliberately independent of the gameplay crate. The caller
//! converts its map document (roads, lanes, building AABBs, districts and POIs)
//! into [`MinimapData`], passes the local player pose and a [`MinimapView`], and
//! receives triangles in the existing [`HudVertex`] format. The renderer never
//! touches `GTCSA`, the filesystem or GPU state, so it can be unit tested and
//! previewed on the CPU.
//!
//! Coordinate contract: the map is authored in the XZ plane, `+X` points east
//! and `+Z` points south. A fixed view is north-up: east is screen-right and
//! south is screen-down. `yaw` radians run from `+X` towards `+Z`, which keeps
//! the player arrow consistent with a forward vector of
//! `(cos(yaw), sin(yaw))` in world XZ.
//!
//! Static road/lane/building/district geometry is cached as world-projected
//! triangles. In follow mode the cache covers the view plus a margin; per frame
//! the cached triangles are translated and clipped to the panel, so only icons
//! are rebuilt each frame. The cache is invalidated by a data revision bump, a
//! panel/layout change, a zoom change, a fixed-bounds change, or when the player
//! walks out of the cached margin.

use crate::hud::{Hud2d, HudVertex, UiLayout, UiRect};
use crate::text::{ATLAS_HEIGHT, ATLAS_WIDTH};
use glam::Vec2;

/// Default per-frame vertex budget for the minimap layer. The HUD pool is
/// 65,536 vertices; 4,096 leaves headroom for the rest of the in-game HUD.
pub const MINIMAP_VERTEX_BUDGET: usize = 4096;

/// Placeholder used when the atlas is unavailable during CPU previews. It is
/// the same 2x2 white texel sampled by every untextured HUD quad.
const WHITE_UV: [f32; 2] = [0.5 / ATLAS_WIDTH as f32, 0.5 / ATLAS_HEIGHT as f32];

// ---------------------------------------------------------------------------
// Data model
// ---------------------------------------------------------------------------

/// Road taxonomy used only to pick a default width and a fill colour. Gameplay
/// classes are mapped by the adapter, so this module stays neutral.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MinimapRoadClass {
    Highway,
    Arterial,
    #[default]
    UrbanMain,
    SideStreet,
    Alley,
    Flyover,
}

impl MinimapRoadClass {
    pub const COUNT: usize = 6;

    pub const fn index(self) -> usize {
        match self {
            Self::Highway => 0,
            Self::Arterial => 1,
            Self::UrbanMain => 2,
            Self::SideStreet => 3,
            Self::Alley => 4,
            Self::Flyover => 5,
        }
    }

    /// Authored width when a road does not carry an explicit `width_m`.
    pub const fn default_width_m(self) -> f32 {
        match self {
            Self::Highway => 22.0,
            Self::Arterial => 18.0,
            Self::UrbanMain => 16.0,
            Self::SideStreet => 11.0,
            Self::Alley => 5.0,
            Self::Flyover => 9.0,
        }
    }
}

/// A road centreline with an authored carriageway width.
#[derive(Clone, Debug, PartialEq)]
pub struct MinimapRoad {
    pub points: Vec<Vec2>,
    pub class: MinimapRoadClass,
    pub width_m: f32,
}

/// A lane centreline. Lanes are drawn as thin guide lines above the road fill.
#[derive(Clone, Debug, PartialEq)]
pub struct MinimapLane {
    pub points: Vec<Vec2>,
    pub width_m: f32,
}

/// A building footprint polygon in world XZ. `height_m` is kept for callers
/// that want to tint landmarks; the default styling ignores it.
#[derive(Clone, Debug, PartialEq)]
pub struct MinimapBuilding {
    pub footprint: Vec<Vec2>,
    pub height_m: f32,
}

/// A district boundary and its tint. Concave polygons are supported.
#[derive(Clone, Debug, PartialEq)]
pub struct MinimapDistrict {
    pub name: String,
    pub polygon: Vec<Vec2>,
    pub tint: [f32; 4],
}

/// Static map markers baked into the data document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MinimapMarkerKind {
    Extraction,
    Mission,
    Poi,
}

impl MinimapMarkerKind {
    /// Marker glyph reused from the dynamic icon palette.
    pub const fn icon_kind(self) -> MinimapIconKind {
        match self {
            Self::Extraction => MinimapIconKind::Extraction,
            Self::Mission => MinimapIconKind::Objective,
            Self::Poi => MinimapIconKind::Fixer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapMarker {
    pub pos: Vec2,
    pub kind: MinimapMarkerKind,
}

/// Neutral map document handed to [`MinimapRenderer`].
///
/// `revision` must change whenever the geometry is rebuilt; the renderer uses it
/// to invalidate its static cache. A map loaded once can leave it at `0`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MinimapData {
    pub revision: u64,
    pub roads: Vec<MinimapRoad>,
    pub lanes: Vec<MinimapLane>,
    pub buildings: Vec<MinimapBuilding>,
    pub districts: Vec<MinimapDistrict>,
    pub markers: Vec<MinimapMarker>,
}

impl MinimapData {
    /// Union of every finite road/lane/building/district/marker position.
    pub fn bounds(&self) -> Option<MinimapBounds> {
        let mut bounds: Option<MinimapBounds> = None;
        let mut include = |candidate: Option<MinimapBounds>| {
            if let Some(candidate) = candidate {
                bounds = Some(bounds.map_or(candidate, |current| current.union(candidate)));
            }
        };
        for road in &self.roads {
            include(MinimapBounds::from_points(&road.points));
        }
        for lane in &self.lanes {
            include(MinimapBounds::from_points(&lane.points));
        }
        for building in &self.buildings {
            include(MinimapBounds::from_points(&building.footprint));
        }
        for district in &self.districts {
            include(MinimapBounds::from_points(&district.polygon));
        }
        for marker in &self.markers {
            if marker.pos.is_finite() {
                include(Some(MinimapBounds::new(marker.pos, marker.pos)));
            }
        }
        bounds
    }
}

/// Dynamic icon billboards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MinimapIconKind {
    Player,
    Police,
    Objective,
    Extraction,
    Fixer,
    Vehicle,
}

impl MinimapIconKind {
    pub const COUNT: usize = 6;

    pub const fn index(self) -> usize {
        match self {
            Self::Player => 0,
            Self::Police => 1,
            Self::Objective => 2,
            Self::Extraction => 3,
            Self::Fixer => 4,
            Self::Vehicle => 5,
        }
    }

    /// Objectives and extraction/fixer markers clamp to the panel edge when
    /// they are outside the visible window. Police/vehicles are culled instead
    /// so the map never implies a hostile is at the border.
    pub const fn clamps_to_edge(self) -> bool {
        matches!(
            self,
            Self::Player | Self::Objective | Self::Extraction | Self::Fixer
        )
    }
}

/// A per-frame icon. `yaw` rotates the player/vehicle glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapIcon {
    pub kind: MinimapIconKind,
    pub pos: Vec2,
    pub yaw: f32,
}

/// Player pose used both for the follow view centre and the player glyph.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MinimapPose {
    pub position: Vec2,
    pub yaw: f32,
}

/// Top-down view selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MinimapView {
    /// Fixed north-up view of an explicit world rectangle.
    Fixed(MinimapBounds),
    /// Player-centred window; [`MinimapStyle::zoom`] sets the scale.
    Follow,
}

/// Visual tuning. Everything is authored in 1920x1080 reference units and
/// converted to physical pixels through [`UiLayout`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapStyle {
    /// Follow-mode scale in reference pixels per world metre (higher = closer).
    pub zoom: f32,
    /// Extra fraction of the visible window cached around the player.
    pub cache_margin: f32,
    pub background: [f32; 4],
    pub border: [f32; 4],
    pub border_width: f32,
    pub district_outline: [f32; 4],
    pub district_outline_width: f32,
    pub building_fill: [f32; 4],
    pub building_outline: [f32; 4],
    pub building_outline_width: f32,
    pub road_casing: [f32; 4],
    pub road_class_colors: [[f32; 4]; MinimapRoadClass::COUNT],
    pub road_min_width: f32,
    pub road_outline_width: f32,
    pub lane_color: [f32; 4],
    pub lane_width: f32,
    pub icon_size: f32,
    pub icon_border_width: f32,
    pub icon_border: [f32; 4],
    pub icon_colors: [[f32; 4]; MinimapIconKind::COUNT],
    /// Inset from the panel edge for clamped icons, in reference units.
    pub edge_inset: f32,
}

impl Default for MinimapStyle {
    fn default() -> Self {
        Self {
            zoom: 0.55,
            cache_margin: 0.35,
            background: [0.02, 0.03, 0.05, 0.86],
            border: [0.10, 0.90, 0.70, 0.95],
            border_width: 1.0,
            district_outline: [0.30, 0.55, 0.65, 0.30],
            district_outline_width: 0.8,
            building_fill: [0.10, 0.14, 0.20, 0.95],
            building_outline: [0.24, 0.32, 0.40, 0.85],
            building_outline_width: 0.6,
            road_casing: [0.02, 0.03, 0.04, 0.95],
            road_class_colors: [
                [0.55, 0.60, 0.68, 1.0],
                [0.48, 0.52, 0.60, 1.0],
                [0.42, 0.46, 0.54, 1.0],
                [0.36, 0.40, 0.46, 1.0],
                [0.30, 0.33, 0.38, 1.0],
                [0.60, 0.48, 0.30, 1.0],
            ],
            road_min_width: 1.5,
            road_outline_width: 0.75,
            lane_color: [0.58, 0.78, 0.88, 0.65],
            lane_width: 0.7,
            icon_size: 7.0,
            icon_border_width: 1.0,
            icon_border: [0.01, 0.02, 0.03, 0.95],
            icon_colors: [
                [0.25, 1.00, 0.55, 1.0],
                [1.00, 0.28, 0.22, 1.0],
                [1.00, 0.78, 0.15, 1.0],
                [0.20, 0.85, 1.00, 1.0],
                [0.85, 0.35, 1.00, 1.0],
                [0.95, 0.95, 0.75, 1.0],
            ],
            edge_inset: 5.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Projection
// ---------------------------------------------------------------------------

/// Axis-aligned world XZ rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MinimapBounds {
    pub min: Vec2,
    pub max: Vec2,
}

impl MinimapBounds {
    pub fn new(a: Vec2, b: Vec2) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    pub fn from_center_half(center: Vec2, half: Vec2) -> Self {
        let half = half.max(Vec2::ZERO);
        Self {
            min: center - half,
            max: center + half,
        }
    }

    pub fn from_points(points: &[Vec2]) -> Option<Self> {
        let mut iter = points.iter().copied().filter(|p| p.is_finite());
        let first = iter.next()?;
        let mut bounds = Self {
            min: first,
            max: first,
        };
        for point in iter {
            bounds.min = bounds.min.min(point);
            bounds.max = bounds.max.max(point);
        }
        Some(bounds)
    }

    pub fn width(self) -> f32 {
        (self.max.x - self.min.x).max(0.0)
    }

    pub fn height(self) -> f32 {
        (self.max.y - self.min.y).max(0.0)
    }

    pub fn center(self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Expand by `fraction` of the half extents on every side.
    pub fn expand(self, fraction: f32) -> Self {
        let half = (self.max - self.min) * 0.5;
        let half = half.max(Vec2::splat(0.5)) * (1.0 + fraction.max(0.0));
        Self::from_center_half(self.center(), half)
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    pub fn contains(self, point: Vec2) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
    }

    pub fn contains_bounds(self, other: Self) -> bool {
        other.min.x >= self.min.x
            && other.min.y >= self.min.y
            && other.max.x <= self.max.x
            && other.max.y <= self.max.y
    }

    pub fn intersects(self, other: Self) -> bool {
        self.max.x >= other.min.x
            && other.max.x >= self.min.x
            && self.max.y >= other.min.y
            && other.max.y >= self.min.y
    }
}

/// Uniform world-XZ to panel-pixel mapping. North-up and axis aligned: `+X`
/// maps to screen-right, `+Z` maps to screen-down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapProjection {
    pub panel: UiRect,
    pub bounds: MinimapBounds,
    /// Physical pixels per world metre.
    pub scale: f32,
}

impl MinimapProjection {
    /// Fit `bounds` inside `panel` without stretching.
    pub fn fit(panel: UiRect, bounds: MinimapBounds) -> Self {
        let sx = panel.w.max(1.0) / bounds.width().max(1.0e-3);
        let sy = panel.h.max(1.0) / bounds.height().max(1.0e-3);
        let mut scale = sx.min(sy);
        if !scale.is_finite() || scale <= 0.0 {
            scale = 1.0;
        }
        Self {
            panel,
            bounds,
            scale,
        }
    }

    /// Use a known scale; `bounds` may be larger than the panel (cache margin).
    pub fn with_scale(panel: UiRect, bounds: MinimapBounds, scale: f32) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        Self {
            panel,
            bounds,
            scale,
        }
    }

    pub fn project(self, world: Vec2) -> Vec2 {
        let screen_center = Vec2::new(
            self.panel.x + self.panel.w * 0.5,
            self.panel.y + self.panel.h * 0.5,
        );
        screen_center + (world - self.bounds.center()) * self.scale
    }

    pub fn unproject(self, screen: Vec2) -> Vec2 {
        let screen_center = Vec2::new(
            self.panel.x + self.panel.w * 0.5,
            self.panel.y + self.panel.h * 0.5,
        );
        self.bounds.center() + (screen - screen_center) / self.scale
    }

    /// Clamp a projected world point to the panel, inset by `inset_px`.
    /// Returns the clamped position and whether the source was outside.
    pub fn clamp_to_panel(self, world: Vec2, inset_px: f32) -> (Vec2, bool) {
        let projected = self.project(world);
        let inset = inset_px.max(0.0);
        let min = Vec2::new(self.panel.x + inset, self.panel.y + inset);
        let max = Vec2::new(self.panel.right() - inset, self.panel.bottom() - inset);
        let inside = projected.x >= min.x
            && projected.x <= max.x
            && projected.y >= min.y
            && projected.y <= max.y;
        let center = Vec2::new(
            self.panel.x + self.panel.w * 0.5,
            self.panel.y + self.panel.h * 0.5,
        );
        let x = if min.x <= max.x {
            projected.x.clamp(min.x, max.x)
        } else {
            center.x
        };
        let y = if min.y <= max.y {
            projected.y.clamp(min.y, max.y)
        } else {
            center.y
        };
        (Vec2::new(x, y), !inside)
    }

    pub fn contains_screen(self, point: Vec2, inset_px: f32) -> bool {
        let inset = inset_px.max(0.0);
        point.x >= self.panel.x + inset
            && point.x <= self.panel.right() - inset
            && point.y >= self.panel.y + inset
            && point.y <= self.panel.bottom() - inset
    }
}

// ---------------------------------------------------------------------------
// Renderer
// ---------------------------------------------------------------------------

/// Per-frame diagnostics returned by [`MinimapRenderer::draw`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MinimapStats {
    pub static_rebuilt: bool,
    pub static_builds: usize,
    pub cached_triangles: usize,
    pub static_vertices: usize,
    pub chrome_vertices: usize,
    pub icon_vertices: usize,
    pub clamped_icons: usize,
    pub culled_icons: usize,
    pub total_vertices: usize,
    pub budget_hit: bool,
}

#[derive(Clone, Copy, Debug)]
struct CachedTriangle {
    points: [Vec2; 3],
    color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct StaticKey {
    revision: u64,
    panel: UiRect,
    unit: f32,
    zoom: f32,
    view: MinimapView,
}

struct StaticCache {
    key: Option<StaticKey>,
    projection: MinimapProjection,
    bounds: MinimapBounds,
    triangles: Vec<CachedTriangle>,
}

impl Default for StaticCache {
    fn default() -> Self {
        Self {
            key: None,
            projection: MinimapProjection {
                panel: UiRect {
                    x: 0.0,
                    y: 0.0,
                    w: 1.0,
                    h: 1.0,
                },
                bounds: MinimapBounds::default(),
                scale: 1.0,
            },
            bounds: MinimapBounds::default(),
            triangles: Vec::new(),
        }
    }
}

/// Turns a [`MinimapData`] document plus player pose and icons into HUD
/// triangles. Static map geometry is cached; only icons are rebuilt per frame.
pub struct MinimapRenderer {
    style: MinimapStyle,
    budget: usize,
    cache: StaticCache,
    static_builds: usize,
}

impl Default for MinimapRenderer {
    fn default() -> Self {
        Self::new(MinimapStyle::default())
    }
}

impl MinimapRenderer {
    pub fn new(style: MinimapStyle) -> Self {
        Self {
            style,
            budget: MINIMAP_VERTEX_BUDGET,
            cache: StaticCache::default(),
            static_builds: 0,
        }
    }

    pub fn with_budget(mut self, budget: usize) -> Self {
        self.budget = budget.max(3);
        self
    }

    pub fn style(&self) -> &MinimapStyle {
        &self.style
    }

    /// Replaces the style and invalidates cached geometry.
    pub fn set_style(&mut self, style: MinimapStyle) {
        self.style = style;
        self.invalidate_static();
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget.max(3);
    }

    /// Number of times static geometry has been tessellated in this renderer's
    /// lifetime. Useful for assertions and telemetry.
    pub fn static_builds(&self) -> usize {
        self.static_builds
    }

    /// Forces the next frame to rebuild roads/buildings/districts.
    pub fn invalidate_static(&mut self) {
        self.cache.key = None;
    }

    /// Appends one minimap layer to `out`.
    ///
    /// `out` may already contain other HUD geometry; the renderer only spends
    /// its own [`Self::budget`] vertices and never touches earlier entries.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        data: &MinimapData,
        pose: MinimapPose,
        view: MinimapView,
        icons: &[MinimapIcon],
        layout: &UiLayout,
        panel: UiRect,
        out: &mut Vec<HudVertex>,
    ) -> MinimapStats {
        let unit = layout.unit;
        let pose = MinimapPose {
            position: if pose.position.is_finite() {
                pose.position
            } else {
                Vec2::ZERO
            },
            yaw: if pose.yaw.is_finite() { pose.yaw } else { 0.0 },
        };
        let visible = Self::visible_bounds(&self.style, pose, view, unit, panel);
        let projection = Self::projection_for(&self.style, pose, view, unit, panel, visible);
        let key = StaticKey {
            revision: data.revision,
            panel,
            unit,
            zoom: self.style.zoom,
            view,
        };
        let cache_valid = self.cache.key == Some(key) && self.cache.bounds.contains_bounds(visible);
        let static_rebuilt = !cache_valid;
        if static_rebuilt {
            self.rebuild_static(data, key, view, visible, panel, unit);
        }

        let start = out.len();
        let limit = start.saturating_add(self.budget);
        let mut sink = VertexSink::new(out, limit);
        let mut stats = MinimapStats {
            static_rebuilt,
            ..MinimapStats::default()
        };

        self.draw_chrome(&mut sink, panel, unit, &mut stats);

        // Keep room for the icons so a dense road cache cannot hide objectives.
        let icon_reserve = (icons.len() + data.markers.len() + 1) * 24;
        let full_limit = sink.limit;
        sink.limit = full_limit.saturating_sub(icon_reserve);
        let static_start = sink.out.len();
        let pan = (self.cache.projection.bounds.center() - projection.bounds.center())
            * self.cache.projection.scale;
        for triangle in &self.cache.triangles {
            sink.push_triangle_clipped(
                [
                    triangle.points[0] + pan,
                    triangle.points[1] + pan,
                    triangle.points[2] + pan,
                ],
                triangle.color,
                panel,
            );
        }
        stats.static_vertices = sink.out.len() - static_start;
        stats.cached_triangles = self.cache.triangles.len();
        sink.limit = full_limit;

        let icon_start = sink.out.len();
        let icon_px = layout.px(self.style.icon_size).max(2.0);
        let radius = icon_px * 0.5;

        for marker in &data.markers {
            self.draw_one_icon(
                &mut sink,
                projection,
                unit,
                radius,
                marker.kind.icon_kind(),
                marker.pos,
                0.0,
                &mut stats,
            );
        }
        for icon in icons {
            self.draw_one_icon(
                &mut sink, projection, unit, radius, icon.kind, icon.pos, icon.yaw, &mut stats,
            );
        }
        self.draw_one_icon(
            &mut sink,
            projection,
            unit,
            radius,
            MinimapIconKind::Player,
            pose.position,
            pose.yaw,
            &mut stats,
        );

        stats.icon_vertices = sink.out.len() - icon_start;
        stats.total_vertices = sink.out.len() - start;
        stats.static_builds = self.static_builds;
        stats.budget_hit = sink.hit;
        stats
    }

    /// Convenience wrapper for the live HUD. Caps the layer to the remaining
    /// space in the shared [`Hud2d`] vertex pool, so the minimap can never
    /// truncate HUD text or weapon panels that were queued earlier.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_into_hud(
        &mut self,
        hud: &mut Hud2d,
        data: &MinimapData,
        pose: MinimapPose,
        view: MinimapView,
        icons: &[MinimapIcon],
        layout: &UiLayout,
        panel: UiRect,
    ) -> MinimapStats {
        let remaining = hud
            .max_verts()
            .saturating_sub(hud.vertex_count())
            .min(self.budget);
        if remaining < 3 {
            return MinimapStats {
                budget_hit: true,
                static_builds: self.static_builds,
                ..MinimapStats::default()
            };
        }
        let saved = self.budget;
        self.budget = remaining;
        let stats = self.draw(data, pose, view, icons, layout, panel, &mut hud.vertices);
        self.budget = saved;
        stats
    }

    fn visible_bounds(
        style: &MinimapStyle,
        pose: MinimapPose,
        view: MinimapView,
        unit: f32,
        panel: UiRect,
    ) -> MinimapBounds {
        match view {
            MinimapView::Fixed(bounds) => bounds,
            MinimapView::Follow => {
                let scale = (style.zoom * unit).max(1.0e-4);
                let half = Vec2::new(panel.w * 0.5 / scale, panel.h * 0.5 / scale);
                MinimapBounds::from_center_half(pose.position, half)
            }
        }
    }

    fn projection_for(
        style: &MinimapStyle,
        _pose: MinimapPose,
        view: MinimapView,
        unit: f32,
        panel: UiRect,
        visible: MinimapBounds,
    ) -> MinimapProjection {
        match view {
            MinimapView::Fixed(bounds) => MinimapProjection::fit(panel, bounds),
            MinimapView::Follow => {
                let scale = (style.zoom * unit).max(1.0e-4);
                MinimapProjection::with_scale(panel, visible, scale)
            }
        }
    }

    fn rebuild_static(
        &mut self,
        data: &MinimapData,
        key: StaticKey,
        view: MinimapView,
        visible: MinimapBounds,
        panel: UiRect,
        unit: f32,
    ) {
        let (bounds, projection) = match view {
            MinimapView::Fixed(bounds) => (bounds, MinimapProjection::fit(panel, bounds)),
            MinimapView::Follow => {
                let scale = (self.style.zoom * unit).max(1.0e-4);
                let bounds = visible.expand(self.style.cache_margin);
                (bounds, MinimapProjection::with_scale(panel, bounds, scale))
            }
        };
        let mut triangles = Vec::new();
        let style = &self.style;

        for district in &data.districts {
            if district.polygon.len() < 3 {
                continue;
            }
            let Some(bbox) = MinimapBounds::from_points(&district.polygon) else {
                continue;
            };
            if !bbox.intersects(bounds) {
                continue;
            }
            add_polygon_fill(&mut triangles, &district.polygon, projection, district.tint);
            add_polygon_outline(
                &mut triangles,
                &district.polygon,
                projection,
                style.district_outline_width * unit,
                style.district_outline,
            );
        }

        for building in &data.buildings {
            if building.footprint.len() < 3 {
                continue;
            }
            let Some(bbox) = MinimapBounds::from_points(&building.footprint) else {
                continue;
            };
            if !bbox.intersects(bounds) {
                continue;
            }
            add_polygon_fill(
                &mut triangles,
                &building.footprint,
                projection,
                style.building_fill,
            );
        }
        for building in &data.buildings {
            if building.footprint.len() < 3 {
                continue;
            }
            let Some(bbox) = MinimapBounds::from_points(&building.footprint) else {
                continue;
            };
            if !bbox.intersects(bounds) {
                continue;
            }
            add_polygon_outline(
                &mut triangles,
                &building.footprint,
                projection,
                style.building_outline_width * unit,
                style.building_outline,
            );
        }

        // Casings first, then fills, so a wide road never paints over the fill
        // of the road it overlaps at a junction.
        for road in &data.roads {
            let Some(bbox) = MinimapBounds::from_points(&road.points) else {
                continue;
            };
            if road.points.len() < 2 || !bbox.intersects(bounds) {
                continue;
            }
            let width = road_width_px(road, projection.scale, style, unit);
            add_polyline(
                &mut triangles,
                &road.points,
                projection,
                width + style.road_outline_width * unit * 2.0,
                style.road_casing,
            );
        }
        for road in &data.roads {
            let Some(bbox) = MinimapBounds::from_points(&road.points) else {
                continue;
            };
            if road.points.len() < 2 || !bbox.intersects(bounds) {
                continue;
            }
            let width = road_width_px(road, projection.scale, style, unit);
            let color = style.road_class_colors[road.class.index()];
            add_polyline(&mut triangles, &road.points, projection, width, color);
        }
        for lane in &data.lanes {
            let Some(bbox) = MinimapBounds::from_points(&lane.points) else {
                continue;
            };
            if lane.points.len() < 2 || !bbox.intersects(bounds) {
                continue;
            }
            add_polyline(
                &mut triangles,
                &lane.points,
                projection,
                style.lane_width * unit,
                style.lane_color,
            );
        }

        self.cache = StaticCache {
            key: Some(key),
            projection,
            bounds,
            triangles,
        };
        self.static_builds += 1;
    }

    fn draw_chrome(
        &self,
        sink: &mut VertexSink<'_>,
        panel: UiRect,
        unit: f32,
        stats: &mut MinimapStats,
    ) {
        let before = sink.out.len();
        if self.style.background[3] > 0.0 {
            sink.push_rect(panel, self.style.background);
        }
        let border = self.style.border_width * unit;
        if border > 0.0 && self.style.border[3] > 0.0 {
            let border = border.min(panel.w * 0.5).min(panel.h * 0.5);
            if border > 0.0 {
                sink.push_rect(
                    UiRect {
                        x: panel.x,
                        y: panel.y,
                        w: panel.w,
                        h: border,
                    },
                    self.style.border,
                );
                sink.push_rect(
                    UiRect {
                        x: panel.x,
                        y: panel.bottom() - border,
                        w: panel.w,
                        h: border,
                    },
                    self.style.border,
                );
                let inner_h = (panel.h - border * 2.0).max(0.0);
                if inner_h > 0.0 {
                    sink.push_rect(
                        UiRect {
                            x: panel.x,
                            y: panel.y + border,
                            w: border,
                            h: inner_h,
                        },
                        self.style.border,
                    );
                    sink.push_rect(
                        UiRect {
                            x: panel.right() - border,
                            y: panel.y + border,
                            w: border,
                            h: inner_h,
                        },
                        self.style.border,
                    );
                }
            }
        }
        stats.chrome_vertices = sink.out.len() - before;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_one_icon(
        &self,
        sink: &mut VertexSink<'_>,
        projection: MinimapProjection,
        unit: f32,
        radius: f32,
        kind: MinimapIconKind,
        world: Vec2,
        yaw: f32,
        stats: &mut MinimapStats,
    ) {
        if !world.is_finite() {
            stats.culled_icons += 1;
            return;
        }
        let inset = radius + self.style.edge_inset * unit;
        let (center, clamped) = projection.clamp_to_panel(world, inset);
        if clamped && !kind.clamps_to_edge() {
            stats.culled_icons += 1;
            return;
        }
        if clamped {
            stats.clamped_icons += 1;
        }
        let scale = if clamped { 1.15 } else { 1.0 };
        let outer_r = radius * scale;
        let inner_r = (radius - self.style.icon_border_width * unit).max(radius * 0.35) * scale;
        let color = self.style.icon_colors[kind.index()];
        let border = self.style.icon_border;
        match kind {
            MinimapIconKind::Player => {
                push_arrow(sink, center, yaw, outer_r, border);
                push_arrow(sink, center, yaw, inner_r, color);
            }
            MinimapIconKind::Vehicle => {
                push_vehicle(sink, center, yaw, outer_r, border);
                push_vehicle(sink, center, yaw, inner_r, color);
            }
            MinimapIconKind::Police => {
                push_square(sink, center, outer_r, border);
                push_square(sink, center, inner_r, color);
            }
            MinimapIconKind::Objective => {
                push_diamond(sink, center, outer_r, border);
                push_diamond(sink, center, inner_r, color);
            }
            MinimapIconKind::Extraction => {
                push_diamond(sink, center, outer_r, border);
                push_square(sink, center, inner_r * 0.7, color);
            }
            MinimapIconKind::Fixer => {
                push_square(sink, center, outer_r, border);
                push_diamond(sink, center, inner_r * 0.85, color);
            }
        }
    }
}

fn road_width_px(road: &MinimapRoad, scale: f32, style: &MinimapStyle, unit: f32) -> f32 {
    let authored = if road.width_m.is_finite() && road.width_m > 0.0 {
        road.width_m
    } else {
        road.class.default_width_m()
    };
    (authored * scale).max(style.road_min_width * unit)
}

// ---------------------------------------------------------------------------
// Vertex sink + clipping
// ---------------------------------------------------------------------------

struct VertexSink<'a> {
    out: &'a mut Vec<HudVertex>,
    limit: usize,
    hit: bool,
}

impl<'a> VertexSink<'a> {
    fn new(out: &'a mut Vec<HudVertex>, limit: usize) -> Self {
        Self {
            out,
            limit,
            hit: false,
        }
    }

    fn push_fan(&mut self, points: &[Vec2], color: [f32; 4]) {
        if points.len() < 3 {
            return;
        }
        let needed = (points.len() - 2) * 3;
        if self.out.len().saturating_add(needed) > self.limit {
            self.hit = true;
            return;
        }
        for index in 1..points.len() - 1 {
            for vertex in [points[0], points[index], points[index + 1]] {
                self.out.push(HudVertex {
                    pos: [vertex.x, vertex.y],
                    uv: WHITE_UV,
                    color,
                });
            }
        }
    }

    fn push_rect(&mut self, rect: UiRect, color: [f32; 4]) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let points = [
            Vec2::new(rect.x, rect.y),
            Vec2::new(rect.right(), rect.y),
            Vec2::new(rect.right(), rect.bottom()),
            Vec2::new(rect.x, rect.bottom()),
        ];
        self.push_fan(&points, color);
    }

    fn push_triangle_clipped(&mut self, triangle: [Vec2; 3], color: [f32; 4], panel: UiRect) {
        if !triangle.iter().all(|point| point.is_finite()) {
            return;
        }
        if triangle.iter().all(|point| rect_contains(panel, *point)) {
            self.push_fan(&triangle, color);
            return;
        }
        if !triangle_bbox_intersects(triangle, panel) {
            return;
        }
        let (clipped, len) = clip_triangle_to_rect(triangle, panel);
        if len >= 3 {
            self.push_fan(&clipped[..len], color);
        }
    }
}

fn rect_contains(rect: UiRect, point: Vec2) -> bool {
    point.x >= rect.x && point.x <= rect.right() && point.y >= rect.y && point.y <= rect.bottom()
}

fn triangle_bbox_intersects(triangle: [Vec2; 3], rect: UiRect) -> bool {
    let min_x = triangle[0].x.min(triangle[1].x).min(triangle[2].x);
    let max_x = triangle[0].x.max(triangle[1].x).max(triangle[2].x);
    let min_y = triangle[0].y.min(triangle[1].y).min(triangle[2].y);
    let max_y = triangle[0].y.max(triangle[1].y).max(triangle[2].y);
    max_x >= rect.x && min_x <= rect.right() && max_y >= rect.y && min_y <= rect.bottom()
}

fn clip_triangle_to_rect(triangle: [Vec2; 3], rect: UiRect) -> ([Vec2; 8], usize) {
    let mut a = [Vec2::ZERO; 8];
    let mut b = [Vec2::ZERO; 8];
    a[..3].copy_from_slice(&triangle);
    let mut len = clip_half_plane(&a[..3], &mut b, 0, rect.x, true);
    len = clip_half_plane(&b[..len], &mut a, 0, rect.right(), false);
    len = clip_half_plane(&a[..len], &mut b, 1, rect.y, true);
    len = clip_half_plane(&b[..len], &mut a, 1, rect.bottom(), false);
    (a, len)
}

fn clip_half_plane(
    input: &[Vec2],
    out: &mut [Vec2],
    axis: usize,
    boundary: f32,
    keep_greater: bool,
) -> usize {
    let count = input.len();
    if count == 0 {
        return 0;
    }
    let mut len = 0;
    for index in 0..count {
        let a = input[index];
        let b = input[(index + 1) % count];
        let da = signed_distance(a, axis, boundary, keep_greater);
        let db = signed_distance(b, axis, boundary, keep_greater);
        let a_inside = da >= -1.0e-5;
        let b_inside = db >= -1.0e-5;
        if a_inside != b_inside {
            let denom = da - db;
            let t = if denom.abs() > 1.0e-9 {
                (da / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if len < out.len() {
                out[len] = a + (b - a) * t;
                len += 1;
            }
        }
        if b_inside && len < out.len() {
            out[len] = b;
            len += 1;
        }
    }
    len
}

fn signed_distance(point: Vec2, axis: usize, boundary: f32, keep_greater: bool) -> f32 {
    let value = if axis == 0 { point.x } else { point.y };
    if keep_greater {
        value - boundary
    } else {
        boundary - value
    }
}

// ---------------------------------------------------------------------------
// Static geometry authoring
// ---------------------------------------------------------------------------

fn add_polyline(
    out: &mut Vec<CachedTriangle>,
    points: &[Vec2],
    projection: MinimapProjection,
    width: f32,
    color: [f32; 4],
) {
    if points.len() < 2 || width <= 0.0 || color[3] <= 0.0 {
        return;
    }
    let screen: Vec<Vec2> = points
        .iter()
        .map(|point| projection.project(*point))
        .collect();
    for window in screen.windows(2) {
        add_segment(out, window[0], window[1], width, color);
    }
    // Square joints hide the wedge gaps between consecutive segments.
    for point in screen.iter().skip(1).take(screen.len().saturating_sub(2)) {
        add_square(out, *point, width * 0.5, color);
    }
}

fn add_polygon_outline(
    out: &mut Vec<CachedTriangle>,
    points: &[Vec2],
    projection: MinimapProjection,
    width: f32,
    color: [f32; 4],
) {
    if points.len() < 2 || width <= 0.0 || color[3] <= 0.0 {
        return;
    }
    let screen: Vec<Vec2> = points
        .iter()
        .map(|point| projection.project(*point))
        .collect();
    for index in 0..screen.len() {
        add_segment(
            out,
            screen[index],
            screen[(index + 1) % screen.len()],
            width,
            color,
        );
        add_square(out, screen[index], width * 0.5, color);
    }
}

fn add_polygon_fill(
    out: &mut Vec<CachedTriangle>,
    points: &[Vec2],
    projection: MinimapProjection,
    color: [f32; 4],
) {
    if points.len() < 3 || color[3] <= 0.0 {
        return;
    }
    let screen: Vec<Vec2> = points
        .iter()
        .map(|point| projection.project(*point))
        .collect();
    for triangle in triangulate_polygon(&screen) {
        add_triangle(out, triangle, color);
    }
}

fn add_segment(out: &mut Vec<CachedTriangle>, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
    let delta = b - a;
    let length = delta.length();
    if length < 1.0e-5 || width <= 0.0 {
        return;
    }
    let normal = Vec2::new(-delta.y, delta.x) / length * (width * 0.5);
    add_quad(out, [a + normal, b + normal, b - normal, a - normal], color);
}

fn add_square(out: &mut Vec<CachedTriangle>, center: Vec2, radius: f32, color: [f32; 4]) {
    if radius <= 0.0 {
        return;
    }
    add_quad(
        out,
        [
            center + Vec2::new(-radius, -radius),
            center + Vec2::new(radius, -radius),
            center + Vec2::new(radius, radius),
            center + Vec2::new(-radius, radius),
        ],
        color,
    );
}

fn add_quad(out: &mut Vec<CachedTriangle>, points: [Vec2; 4], color: [f32; 4]) {
    add_triangle(out, [points[0], points[1], points[2]], color);
    add_triangle(out, [points[0], points[2], points[3]], color);
}

fn add_triangle(out: &mut Vec<CachedTriangle>, points: [Vec2; 3], color: [f32; 4]) {
    if !points.iter().all(|point| point.is_finite()) {
        return;
    }
    let area = (points[1] - points[0]).perp_dot(points[2] - points[0]);
    if area.abs() < 1.0e-6 {
        return;
    }
    out.push(CachedTriangle { points, color });
}

/// Ear-clipping triangulation for simple polygons (convex or concave).
fn triangulate_polygon(points: &[Vec2]) -> Vec<[Vec2; 3]> {
    let mut polygon: Vec<Vec2> = points
        .iter()
        .copied()
        .filter(|point| point.is_finite())
        .collect();
    polygon.dedup_by(|a, b| (*a - *b).length_squared() < 1.0e-8);
    if polygon.len() > 1 && (polygon[0] - polygon[polygon.len() - 1]).length_squared() < 1.0e-8 {
        polygon.pop();
    }
    if polygon.len() < 3 {
        return Vec::new();
    }
    if signed_area(&polygon) < 0.0 {
        polygon.reverse();
    }

    let mut indices: Vec<usize> = (0..polygon.len()).collect();
    let mut triangles = Vec::new();
    let mut guard = 0usize;
    let max_guard = polygon.len() * polygon.len();
    while indices.len() > 3 && guard < max_guard {
        guard += 1;
        let mut clipped = false;
        for index in 0..indices.len() {
            let previous = indices[(index + indices.len() - 1) % indices.len()];
            let current = indices[index];
            let next = indices[(index + 1) % indices.len()];
            let a = polygon[previous];
            let b = polygon[current];
            let c = polygon[next];
            if (b - a).perp_dot(c - b) <= 1.0e-6 {
                continue;
            }
            let contains_other = indices.iter().any(|other| {
                *other != previous
                    && *other != current
                    && *other != next
                    && point_in_triangle(polygon[*other], a, b, c)
            });
            if contains_other {
                continue;
            }
            triangles.push([a, b, c]);
            indices.remove(index);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if indices.len() == 3 {
        triangles.push([
            polygon[indices[0]],
            polygon[indices[1]],
            polygon[indices[2]],
        ]);
    }
    if triangles.is_empty() && polygon.len() >= 3 {
        for index in 1..polygon.len() - 1 {
            triangles.push([polygon[0], polygon[index], polygon[index + 1]]);
        }
    }
    triangles
}

fn signed_area(points: &[Vec2]) -> f32 {
    let mut area = 0.0;
    for index in 0..points.len() {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        area += a.perp_dot(b);
    }
    area * 0.5
}

fn point_in_triangle(point: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let ab = (b - a).perp_dot(point - a);
    let bc = (c - b).perp_dot(point - b);
    let ca = (a - c).perp_dot(point - c);
    ab >= -1.0e-6 && bc >= -1.0e-6 && ca >= -1.0e-6
}

// ---------------------------------------------------------------------------
// Icon glyphs
// ---------------------------------------------------------------------------

fn push_square(sink: &mut VertexSink<'_>, center: Vec2, radius: f32, color: [f32; 4]) {
    if radius <= 0.0 {
        return;
    }
    let points = [
        center + Vec2::new(-radius, -radius),
        center + Vec2::new(radius, -radius),
        center + Vec2::new(radius, radius),
        center + Vec2::new(-radius, radius),
    ];
    sink.push_fan(&points, color);
}

fn push_diamond(sink: &mut VertexSink<'_>, center: Vec2, radius: f32, color: [f32; 4]) {
    if radius <= 0.0 {
        return;
    }
    let points = [
        center + Vec2::new(0.0, -radius),
        center + Vec2::new(radius, 0.0),
        center + Vec2::new(0.0, radius),
        center + Vec2::new(-radius, 0.0),
    ];
    sink.push_fan(&points, color);
}

fn push_arrow(sink: &mut VertexSink<'_>, center: Vec2, yaw: f32, radius: f32, color: [f32; 4]) {
    if radius <= 0.0 {
        return;
    }
    let direction = Vec2::new(yaw.cos(), yaw.sin());
    let perpendicular = Vec2::new(-direction.y, direction.x);
    let points = [
        center + direction * radius,
        center - direction * radius * 0.7 + perpendicular * radius * 0.7,
        center - direction * radius * 0.7 - perpendicular * radius * 0.7,
    ];
    sink.push_fan(&points, color);
}

fn push_vehicle(sink: &mut VertexSink<'_>, center: Vec2, yaw: f32, radius: f32, color: [f32; 4]) {
    if radius <= 0.0 {
        return;
    }
    let direction = Vec2::new(yaw.cos(), yaw.sin());
    let perpendicular = Vec2::new(-direction.y, direction.x);
    let front = center + direction * radius * 1.1;
    let back = center - direction * radius * 1.1;
    let side = perpendicular * radius * 0.55;
    let points = [front + side, front - side, back - side, back + side];
    sink.push_fan(&points, color);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> UiLayout {
        UiLayout::new(1920, 1080, 1.0, None)
    }

    fn panel() -> UiRect {
        UiRect {
            x: 20.0,
            y: 30.0,
            w: 136.0,
            h: 136.0,
        }
    }

    fn road_data() -> MinimapData {
        MinimapData {
            revision: 1,
            roads: vec![
                MinimapRoad {
                    points: vec![
                        Vec2::new(-1000.0, 0.0),
                        Vec2::new(0.0, 0.0),
                        Vec2::new(1000.0, 0.0),
                    ],
                    class: MinimapRoadClass::Arterial,
                    width_m: 18.0,
                },
                MinimapRoad {
                    points: vec![Vec2::new(0.0, -1000.0), Vec2::new(0.0, 1000.0)],
                    class: MinimapRoadClass::UrbanMain,
                    width_m: 16.0,
                },
            ],
            lanes: vec![MinimapLane {
                points: vec![Vec2::new(-1000.0, 3.0), Vec2::new(1000.0, 3.0)],
                width_m: 3.5,
            }],
            buildings: vec![MinimapBuilding {
                footprint: vec![
                    Vec2::new(-40.0, -40.0),
                    Vec2::new(40.0, -40.0),
                    Vec2::new(40.0, 40.0),
                    Vec2::new(-40.0, 40.0),
                ],
                height_m: 120.0,
            }],
            districts: vec![MinimapDistrict {
                name: "Central".into(),
                polygon: vec![
                    Vec2::new(-200.0, -200.0),
                    Vec2::new(200.0, -200.0),
                    Vec2::new(200.0, 200.0),
                    Vec2::new(-200.0, 200.0),
                ],
                tint: [0.1, 0.3, 0.35, 0.15],
            }],
            markers: vec![MinimapMarker {
                pos: Vec2::new(0.0, 0.0),
                kind: MinimapMarkerKind::Extraction,
            }],
        }
    }

    #[test]
    fn projection_is_north_up_and_centered() {
        let panel = UiRect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 100.0,
        };
        let bounds = MinimapBounds::new(Vec2::splat(-500.0), Vec2::splat(500.0));
        let projection = MinimapProjection::fit(panel, bounds);
        assert!((projection.scale - 0.1).abs() < 1.0e-4);
        assert!((projection.project(Vec2::ZERO) - Vec2::new(60.0, 70.0)).length() < 1.0e-4);
        // East is screen-right.
        assert!(
            (projection.project(Vec2::new(100.0, 0.0)) - Vec2::new(70.0, 70.0)).length() < 1.0e-4
        );
        // South is screen-down, so north (-Z) is screen-up.
        assert!(
            (projection.project(Vec2::new(0.0, 100.0)) - Vec2::new(60.0, 80.0)).length() < 1.0e-4
        );
        assert!(
            (projection.project(Vec2::new(0.0, -100.0)) - Vec2::new(60.0, 60.0)).length() < 1.0e-4
        );
        let round_trip = projection.unproject(projection.project(Vec2::new(37.0, -81.0)));
        assert!((round_trip - Vec2::new(37.0, -81.0)).length() < 1.0e-3);
    }

    #[test]
    fn follow_projection_centers_the_player_and_applies_ui_scale() {
        let hd = layout();
        let panel = panel();
        let style = MinimapStyle {
            zoom: 1.0,
            ..MinimapStyle::default()
        };
        let pose = MinimapPose {
            position: Vec2::new(100.0, 200.0),
            yaw: 0.0,
        };
        let visible =
            MinimapRenderer::visible_bounds(&style, pose, MinimapView::Follow, hd.unit, panel);
        let projection = MinimapRenderer::projection_for(
            &style,
            pose,
            MinimapView::Follow,
            hd.unit,
            panel,
            visible,
        );
        let center = Vec2::new(panel.x + panel.w * 0.5, panel.y + panel.h * 0.5);
        assert!((projection.project(pose.position) - center).length() < 1.0e-4);
        assert!(
            (projection.project(pose.position + Vec2::new(10.0, 0.0))
                - (center + Vec2::new(10.0, 0.0)))
            .length()
                < 1.0e-4
        );

        // A 4K layout has unit 2.0, so the same world offset is twice the pixels.
        let uhd = UiLayout::new(3840, 2160, 1.0, None);
        let uhd_panel = UiRect {
            x: 0.0,
            y: 0.0,
            w: 272.0,
            h: 272.0,
        };
        let uhd_visible =
            MinimapRenderer::visible_bounds(&style, pose, MinimapView::Follow, uhd.unit, uhd_panel);
        let uhd_projection = MinimapRenderer::projection_for(
            &style,
            pose,
            MinimapView::Follow,
            uhd.unit,
            uhd_panel,
            uhd_visible,
        );
        let uhd_center = Vec2::new(136.0, 136.0);
        assert!(
            (uhd_projection.project(pose.position + Vec2::new(10.0, 0.0))
                - (uhd_center + Vec2::new(20.0, 0.0)))
            .length()
                < 1.0e-4
        );
    }

    #[test]
    fn off_map_objectives_clamp_to_the_panel_edge() {
        let panel = UiRect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 100.0,
        };
        let bounds = MinimapBounds::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let projection = MinimapProjection::fit(panel, bounds);
        let (inside, clamped) = projection.clamp_to_panel(Vec2::ZERO, 5.0);
        assert!(!clamped);
        assert!((inside - Vec2::new(60.0, 70.0)).length() < 1.0e-4);

        let (edge, clamped) = projection.clamp_to_panel(Vec2::new(1000.0, 0.0), 5.0);
        assert!(clamped);
        assert!((edge.x - (panel.right() - 5.0)).abs() < 1.0e-4);
        assert!((edge.y - 70.0).abs() < 1.0e-4);

        let (corner, clamped) = projection.clamp_to_panel(Vec2::new(1000.0, 1000.0), 5.0);
        assert!(clamped);
        assert!((corner.x - (panel.right() - 5.0)).abs() < 1.0e-4);
        assert!((corner.y - (panel.bottom() - 5.0)).abs() < 1.0e-4);
    }

    #[test]
    fn static_cache_is_reused_while_the_player_pans_inside_the_margin() {
        let mut renderer = MinimapRenderer::new(MinimapStyle {
            zoom: 0.5,
            ..MinimapStyle::default()
        });
        let data = road_data();
        let layout = layout();
        let panel = panel();
        let mut out = Vec::new();

        let first = renderer.draw(
            &data,
            MinimapPose {
                position: Vec2::ZERO,
                yaw: 0.0,
            },
            MinimapView::Follow,
            &[],
            &layout,
            panel,
            &mut out,
        );
        assert_eq!(first.static_builds, 1);
        assert!(first.static_rebuilt);
        assert!(first.static_vertices > 0);
        let static_start = first.chrome_vertices;
        let static_end = static_start + first.static_vertices;
        let static_first = out[static_start..static_end].to_vec();

        out.clear();
        let second = renderer.draw(
            &data,
            MinimapPose {
                position: Vec2::new(5.0, 0.0),
                yaw: 0.0,
            },
            MinimapView::Follow,
            &[],
            &layout,
            panel,
            &mut out,
        );
        assert_eq!(second.static_builds, 1);
        assert!(!second.static_rebuilt);
        let static_second = out[static_start..static_start + second.static_vertices].to_vec();
        assert_eq!(static_first.len(), static_second.len());
        assert!(
            (static_first[0].pos[0] - static_second[0].pos[0]).abs() > 0.5,
            "panning must translate the cached static layer"
        );

        out.clear();
        let moved = renderer.draw(
            &data,
            MinimapPose {
                position: Vec2::new(5000.0, 0.0),
                yaw: 0.0,
            },
            MinimapView::Follow,
            &[],
            &layout,
            panel,
            &mut out,
        );
        assert_eq!(moved.static_builds, 2);
        assert!(moved.static_rebuilt);
    }

    #[test]
    fn fixed_view_static_layer_ignores_player_movement() {
        let mut renderer = MinimapRenderer::default();
        let data = road_data();
        let layout = layout();
        let panel = panel();
        let bounds = MinimapBounds::new(Vec2::splat(-500.0), Vec2::splat(500.0));
        let mut out = Vec::new();

        let first = renderer.draw(
            &data,
            MinimapPose {
                position: Vec2::new(-100.0, 20.0),
                yaw: 0.0,
            },
            MinimapView::Fixed(bounds),
            &[],
            &layout,
            panel,
            &mut out,
        );
        out.clear();
        let second = renderer.draw(
            &data,
            MinimapPose {
                position: Vec2::new(300.0, -200.0),
                yaw: 1.0,
            },
            MinimapView::Fixed(bounds),
            &[],
            &layout,
            panel,
            &mut out,
        );
        assert_eq!(first.static_builds, second.static_builds);
        assert!(!second.static_rebuilt);
        assert_eq!(first.total_vertices, second.total_vertices);
    }

    #[test]
    fn only_icons_change_between_frames() {
        let mut renderer = MinimapRenderer::new(MinimapStyle {
            zoom: 0.5,
            ..MinimapStyle::default()
        });
        let data = road_data();
        let layout = layout();
        let panel = panel();
        let mut out = Vec::new();
        let pose = MinimapPose {
            position: Vec2::ZERO,
            yaw: 0.0,
        };
        let icons_a = [MinimapIcon {
            kind: MinimapIconKind::Police,
            pos: Vec2::new(20.0, 10.0),
            yaw: 0.0,
        }];
        let icons_b = [MinimapIcon {
            kind: MinimapIconKind::Police,
            pos: Vec2::new(-30.0, 40.0),
            yaw: 0.5,
        }];

        let a = renderer.draw(
            &data,
            pose,
            MinimapView::Follow,
            &icons_a,
            &layout,
            panel,
            &mut out,
        );
        let static_a = out[a.chrome_vertices..a.chrome_vertices + a.static_vertices].to_vec();
        out.clear();
        let b = renderer.draw(
            &data,
            pose,
            MinimapView::Follow,
            &icons_b,
            &layout,
            panel,
            &mut out,
        );
        let static_b = out[b.chrome_vertices..b.chrome_vertices + b.static_vertices].to_vec();
        assert_eq!(a.static_builds, b.static_builds);
        assert!(!b.static_rebuilt);
        assert_eq!(static_a.len(), static_b.len());
        for (left, right) in static_a.iter().zip(static_b.iter()) {
            assert_eq!(left.pos, right.pos);
            assert_eq!(left.uv, right.uv);
            assert_eq!(left.color, right.color);
        }
        assert!(a.icon_vertices > 0);
        assert_eq!(a.icon_vertices, b.icon_vertices);
    }

    #[test]
    fn vertex_budget_is_never_exceeded() {
        let mut data = MinimapData {
            revision: 7,
            ..MinimapData::default()
        };
        for index in 0..60 {
            let offset = index as f32 * 6.0 - 180.0;
            data.roads.push(MinimapRoad {
                points: vec![Vec2::new(-600.0, offset), Vec2::new(600.0, offset)],
                class: MinimapRoadClass::SideStreet,
                width_m: 10.0,
            });
            data.roads.push(MinimapRoad {
                points: vec![Vec2::new(offset, -600.0), Vec2::new(offset, 600.0)],
                class: MinimapRoadClass::SideStreet,
                width_m: 10.0,
            });
        }
        for index in 0..30 {
            let x = index as f32 * 20.0 - 300.0;
            data.buildings.push(MinimapBuilding {
                footprint: vec![
                    Vec2::new(x, -50.0),
                    Vec2::new(x + 12.0, -50.0),
                    Vec2::new(x + 12.0, 50.0),
                    Vec2::new(x, 50.0),
                ],
                height_m: 40.0,
            });
        }
        let mut renderer = MinimapRenderer::new(MinimapStyle {
            zoom: 0.5,
            ..MinimapStyle::default()
        })
        .with_budget(600);
        let mut out = Vec::new();
        let stats = renderer.draw(
            &data,
            MinimapPose::default(),
            MinimapView::Follow,
            &[MinimapIcon {
                kind: MinimapIconKind::Objective,
                pos: Vec2::new(5000.0, 5000.0),
                yaw: 0.0,
            }],
            &layout(),
            panel(),
            &mut out,
        );
        assert!(
            stats.total_vertices <= 600,
            "budget exceeded: {}",
            stats.total_vertices
        );
        assert!(stats.budget_hit);
        assert!(stats.cached_triangles > 0);
    }

    #[test]
    fn objective_icon_clamps_and_police_is_culled() {
        let mut renderer = MinimapRenderer::default();
        let data = MinimapData {
            revision: 1,
            markers: vec![MinimapMarker {
                pos: Vec2::new(10_000.0, 10_000.0),
                kind: MinimapMarkerKind::Extraction,
            }],
            ..MinimapData::default()
        };
        let bounds = MinimapBounds::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let mut out = Vec::new();
        let stats = renderer.draw(
            &data,
            MinimapPose::default(),
            MinimapView::Fixed(bounds),
            &[
                MinimapIcon {
                    kind: MinimapIconKind::Objective,
                    pos: Vec2::new(10_000.0, 0.0),
                    yaw: 0.0,
                },
                MinimapIcon {
                    kind: MinimapIconKind::Police,
                    pos: Vec2::new(10_000.0, 0.0),
                    yaw: 0.0,
                },
            ],
            &layout(),
            panel(),
            &mut out,
        );
        assert_eq!(stats.clamped_icons, 2);
        assert_eq!(stats.culled_icons, 1);
        assert!(stats.icon_vertices > 0);
    }

    #[test]
    fn data_bounds_cover_every_primitive() {
        let data = road_data();
        let bounds = data.bounds().expect("fixture has geometry");
        assert!(bounds.contains(Vec2::new(-1000.0, 0.0)));
        assert!(bounds.contains(Vec2::new(1000.0, 1000.0)));
        assert!(bounds.contains(Vec2::new(200.0, 200.0)));
        assert_eq!(bounds.min, Vec2::splat(-1000.0));
        assert_eq!(bounds.max, Vec2::splat(1000.0));
    }

    #[test]
    fn concave_building_footprint_triangulates() {
        let polygon = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(0.0, 10.0),
        ];
        let triangles = triangulate_polygon(&polygon);
        assert!(!triangles.is_empty());
        let area: f32 = triangles
            .iter()
            .map(|triangle| {
                (triangle[1] - triangle[0])
                    .perp_dot(triangle[2] - triangle[0])
                    .abs()
                    * 0.5
            })
            .sum();
        assert!((area - 70.0).abs() < 0.01, "area {area} does not match 70");
    }
}
