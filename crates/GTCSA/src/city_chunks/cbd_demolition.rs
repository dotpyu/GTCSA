//! Demolition policy for the Chongqing Jiefangbei CBD facades.
//!
//! The slice is meshed from parcel rows plus texture families that are rebuilt
//! in parallel with gameplay work, so nothing here names a building instance or
//! a parcel id. A policy is resolved from the material ID a batch already
//! carries — the facade family directory for parcel shells, the texture family
//! for the landmark prop draws — and handed to
//! `engine_physics::mesh_destruction::DestructibleBatch` at registration time.
//!
//! The five surface families the CBD is built from:
//!
//! | family | material | behaviour |
//! | --- | --- | --- |
//! | `cq_glass_tower_blue`, `cq_glass_tower_ribbon` | glass curtain wall | a pane pops on the first burst and falls as slabs |
//! | `cq_stone_tower_dark`, `cq_stone_department`, `cq_fin_tower`, podium band | stone cladding | panels spall, then the wall opens |
//! | `cq_board_concrete`, `cq_panel_midrise` | board/tile concrete | craters and rubble, breaches under sustained fire |
//! | `cq_led_*` | LED media wall | bursts on the first round into lit shards |
//!
//! Every massing shell is a single surface, so each policy declares
//! `thin_shell`: the engine's thickness probe has no back face to measure on a
//! facade quad and would otherwise classify the wall as solid.

use engine_core::{MaterialKind, SurfaceDamageStyle};
use engine_physics::mesh_destruction::DemolitionProfile;

/// One facade family's failure behaviour plus the label the registration log
/// reports, so a capture can say which families joined destruction.
#[derive(Clone, Copy, Debug)]
pub struct CbdDemolition {
    pub profile: DemolitionProfile,
    pub label: &'static str,
}

/// Builds a policy from a material baseline, overriding only the failure style,
/// toughness and the accumulated damage (per 18 cm spot) that opens the surface.
fn tuned(
    label: &'static str,
    kind: MaterialKind,
    style: SurfaceDamageStyle,
    strength: f32,
    threshold: f32,
) -> CbdDemolition {
    let mut props = kind.props();
    props.style = style;
    props.strength = strength;
    // Facades are dressing on a massing shell, never the bullet-blocking core:
    // once the surface opens the round keeps its energy.
    props.destructible = true;
    // Readable spall radius. The engine skips mesh deformation for small-arms
    // rounds (0.11 m gate) because ported wall meshes get a parallax decal
    // instead; a massing facade has no authored detail under the decal, so its
    // policy demands a crater it can actually show.
    let effect_radius = match style {
        SurfaceDamageStyle::Shatter => 0.0,
        SurfaceDamageStyle::Crumble => 0.24,
        SurfaceDamageStyle::ChipAndBreach => 0.28,
        SurfaceDamageStyle::DentAndSpark => 0.20,
        SurfaceDamageStyle::Splinter | SurfaceDamageStyle::Organic => 0.0,
    };
    CbdDemolition {
        profile: DemolitionProfile::from_material(kind)
            .with_props(props)
            .with_threshold(threshold)
            .with_effect_radius(effect_radius)
            .with_sustain_widening()
            .thin_shell(),
        label,
    }
}

/// Curtain-wall glazing: one burst opens a pane.
fn curtain_glass(label: &'static str, strength: f32, threshold: f32) -> CbdDemolition {
    tuned(
        label,
        MaterialKind::Glass,
        SurfaceDamageStyle::Shatter,
        strength,
        threshold,
    )
}

/// Policy for a facade family directory (`geography_cq::FACADE_FAMILIES`).
///
/// The library is keyed by building type (see `geography_cq::BuildingType`), so
/// each arm below is one facade type, not one parcel or one building. Unknown
/// families fall back to the concrete baseline; `every_cbd_family_is_
/// registered` keeps that fallback from silently swallowing a new family.
pub fn for_facade_family(family: &str) -> CbdDemolition {
    match family {
        // Reflective blue-glass curtain wall (WFC / 英利 class).
        "cq_glass_tower_blue" => curtain_glass("glass_curtain", 0.16, 6.0),
        // Ribbon-window office or hotel slab: more mullion over the glazing.
        "cq_glass_tower_ribbon" => curtain_glass("glass_ribbon", 0.20, 9.0),
        // Granite-pier tower with horizontal glazing (WTC / 新华 class).
        "cq_stone_tower_dark" => tuned(
            "stone_cladding",
            MaterialKind::Stone,
            SurfaceDamageStyle::ChipAndBreach,
            0.78,
            88.0,
        ),
        // Stone-clad department store / 1990s CBD block.
        "cq_stone_department" => tuned(
            "stone_cladding_dept",
            MaterialKind::Stone,
            SurfaceDamageStyle::ChipAndBreach,
            0.70,
            96.0,
        ),
        // Stone-fin tower (金渝 / 复星 class).
        "cq_fin_tower" => tuned(
            "stone_cladding_fin",
            MaterialKind::Stone,
            SurfaceDamageStyle::ChipAndBreach,
            0.85,
            110.0,
        ),
        // Board-formed concrete service block or shear core.
        "cq_board_concrete" => tuned(
            "concrete_board",
            MaterialKind::Concrete,
            SurfaceDamageStyle::Crumble,
            0.90,
            95.0,
        ),
        // Grey panel mid-rise with punched windows.
        "cq_panel_midrise" => tuned(
            "concrete_panel",
            MaterialKind::Concrete,
            SurfaceDamageStyle::Crumble,
            0.95,
            105.0,
        ),
        // Slot 7 is the same 4.2 m retail band the podium batches carry.
        "cq_podium_frontage" => for_podium(),
        _ => tuned(
            "concrete_default",
            MaterialKind::Concrete,
            SurfaceDamageStyle::Crumble,
            0.95,
            105.0,
        ),
    }
}

/// Policy for the 4.2 m podium band that rings every parcel at grade: dark
/// stone cladding panels over the storefronts the player stands next to.
pub fn for_podium() -> CbdDemolition {
    tuned(
        "podium_stone_cladding",
        MaterialKind::Stone,
        SurfaceDamageStyle::ChipAndBreach,
        0.62,
        80.0,
    )
}

/// Policy for a landmark prop draw, keyed by its texture family. Only the media
/// walls are live-destructible dressing today; every other prop keeps its
/// authored look.
pub fn for_prop_texture(family: &str) -> Option<CbdDemolition> {
    if family.starts_with("cq_led_") {
        // LED media wall: a diode sheet over the podium face. It bursts on the
        // first round and falls as lit slabs, so it reads as glass with a
        // hotter, bluer debris tint.
        return Some(tuned(
            "led_media_wall",
            MaterialKind::LedScreen,
            SurfaceDamageStyle::Shatter,
            0.22,
            5.0,
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city_chunks::geography_cq::FACADE_FAMILIES;

    #[test]
    fn every_cbd_family_is_registered() {
        // A new family must be classified deliberately instead of inheriting the
        // concrete fallback, because the fallback is a gameplay decision.
        for family in FACADE_FAMILIES {
            let policy = for_facade_family(family);
            assert_ne!(
                policy.label, "concrete_default",
                "facade family {family} has no demolition policy"
            );
        }
    }

    #[test]
    fn glass_and_led_open_on_the_first_burst() {
        for family in ["cq_glass_tower_blue", "cq_glass_tower_ribbon"] {
            let policy = for_facade_family(family);
            assert_eq!(policy.profile.props.style, SurfaceDamageStyle::Shatter);
            // One AK round accumulates 12.5 + penetration bonus in one spot.
            assert!(
                policy.profile.breach_threshold <= 12.5,
                "{family} needs more than one rifle round"
            );
        }
        let led = for_prop_texture("cq_led_cyan").expect("media walls are live");
        assert_eq!(led.profile.props.kind, MaterialKind::LedScreen);
        assert!(led.profile.props.style == SurfaceDamageStyle::Shatter);
        assert!(led.profile.breach_threshold <= 12.5);
    }

    #[test]
    fn concrete_and_stone_need_sustained_fire() {
        for family in [
            "cq_board_concrete",
            "cq_panel_midrise",
            "cq_stone_tower_dark",
            "cq_stone_department",
            "cq_fin_tower",
        ] {
            let policy = for_facade_family(family);
            assert!(
                policy.profile.breach_threshold > 40.0,
                "{family} must survive a single round"
            );
            assert!(
                policy.profile.breach_threshold < 140.0,
                "{family} must open inside one magazine"
            );
        }
        let podium = for_podium();
        assert_eq!(podium.profile.props.kind, MaterialKind::Stone);
        assert_eq!(
            for_facade_family("cq_podium_frontage").label,
            podium.label,
            "slot 7 must resolve to the podium band, not the concrete fallback"
        );
    }

    #[test]
    fn every_shell_policy_declares_a_single_surface() {
        // Without `thin_shell` the thickness probe never finds a back face on a
        // facade quad and the wall silently becomes unbreachable.
        for family in FACADE_FAMILIES {
            assert!(for_facade_family(family).profile.thin_shell);
        }
        assert!(for_podium().profile.thin_shell);
        assert!(
            for_prop_texture("cq_led_red")
                .expect("media wall")
                .profile
                .thin_shell
        );
    }

    #[test]
    fn concrete_and_stone_spall_at_rifle_scale() {
        // These families have no authored detail under the decal, so their
        // policy must demand a crater radius the mesh path actually deforms at.
        for family in [
            "cq_board_concrete",
            "cq_panel_midrise",
            "cq_stone_tower_dark",
            "cq_stone_department",
            "cq_fin_tower",
        ] {
            let policy = for_facade_family(family);
            assert!(
                policy.profile.min_effect_radius >= 0.11,
                "{family} would only leave a decal"
            );
        }
        assert!(for_podium().profile.min_effect_radius >= 0.11);
        // Glass and LED already pop through the Shatter style's radius gain.
        assert_eq!(
            for_facade_family("cq_glass_tower_blue")
                .profile
                .min_effect_radius,
            0.0
        );
    }

    #[test]
    fn only_media_walls_join_from_the_prop_draws() {
        assert!(for_prop_texture("cq_plaza_granite").is_none());
        assert!(for_prop_texture("cq_apple_glass").is_none());
        assert!(for_prop_texture("cq_apple_metal").is_none());
        assert!(for_prop_texture("cq_lamp_enamel").is_none());
    }
}
