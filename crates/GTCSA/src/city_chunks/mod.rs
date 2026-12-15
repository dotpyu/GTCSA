//! City chunk streaming (archetypes + HLOD) and the v0.2.3 city geography layer.
//!
//! [`geography`] is workstream C1: the committed `1,280 m x 768 m` metamap, the
//! city-scale envelope handed to C2 / phase G, and the anchor-preservation proof
//! that keeps every v0.2.1 / v0.2.2 anchor resolvable and unchanged.
//!
//! The archetype + HLOD mesh builder (workstream C2) plugs in here next.

pub mod geography;
