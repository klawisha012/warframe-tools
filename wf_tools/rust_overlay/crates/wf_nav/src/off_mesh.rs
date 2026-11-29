//! Unified Off-Mesh Link domain types (Parkour Links, teleports, elevators, Interactive Barriers).

use serde::{Deserialize, Serialize};

/// Canonical Off-Mesh Link classification (GLOSSARY.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffMeshKind {
    /// Synthetic 3D Warframe parkour maneuver (drop-down, balcony climb, window pass-through, air bridge).
    Parkour,
    /// Zero-distance teleport transition (portal/zip/pad).
    Teleport,
    /// Vertical elevator or platform transition.
    Elevator,
    /// Interactive barrier passage (destructible grate or console-activated door).
    InteractiveBarrier,
}

/// Directed off-mesh edge metadata with optional Traversal Portal pass-through point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OffMeshLink {
    pub from_node: u32,
    pub to_node: u32,
    pub kind: OffMeshKind,
    pub cost: f32,
    /// Optional 3D Traversal Portal (window center, balcony lip, doorway threshold).
    pub portal: Option<[f32; 3]>,
}

impl OffMeshLink {
    /// Returns true if any-angle line-of-sight shortcuts must stop at this link's endpoints.
    #[inline]
    pub fn is_los_barrier(self) -> bool {
        true
    }
}
