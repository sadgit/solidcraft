//! Contract and reply types for `inspect.print_through` in `cmd/print_through.rs`: features that
//! leave witness marks on a thin printed skin, each as a hint card (what was noticed, the numbers,
//! a suggested fix).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::types::StringList;
use super::{AxisDir, present};

/// `inspect.print_through`: find what will show through a thin printed skin.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PrintThroughParams {
    /// One body to check (default: every visible solid body, together on one bed).
    #[serde(default)]
    pub body: Option<String>,
    /// Bodies to check together, by name (default: every visible solid body).
    #[serde(default)]
    pub bodies: Option<StringList>,
    /// The print direction: X, Y, Z or [x, y, z] (default +Z).
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AxisDir")]
    pub print_direction: Option<AxisDir>,
    /// The layer height in mm, 0.01 to 10 (default 0.2).
    #[serde(default)]
    pub layer_height_mm: Option<f64>,
    /// The extrusion line width `w` in mm, 0.05 to 10 (default 0.4). Widths are judged against
    /// it.
    #[serde(default)]
    pub line_width_mm: Option<f64>,
    /// The gap under which the slicer fuses two walls, mm, 0 to 10 (default 0.1).
    #[serde(default)]
    pub fuse_gap_mm: Option<f64>,
    /// The steepest start, in degrees from the skin (the print direction), 1 to 89 (default 45).
    #[serde(default)]
    pub max_start_angle_deg: Option<f64>,
    /// The sharpest in-plane taper, in degrees, 1 to 89 (default 20).
    #[serde(default)]
    pub min_taper_deg: Option<f64>,
}

/// What a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrintThroughKind {
    /// Material narrower than one line: the slicer may drop it or fold it.
    DroppedWall,
    /// Material under about 1.7 lines, too thin for two beads: gap fill, or an outer wall that
    /// opens into separate paths.
    NarrowWall,
    /// A skin that prints as an odd count of beads (past the two that stretch from 1.7 to 2.8
    /// lines): an open bead or gap fill down its middle.
    OpenCentreBead,
    /// A gap under the fuse gap: the slicer fuses the two sides.
    FusedGap,
    /// A gap from the fuse gap up to one line: the beads nearly touch.
    AmbiguousGap,
    /// Material that starts steeper than the limit from the layer below.
    AbruptStart,
    /// An island that starts in the air, off the bed.
    StartsInAir,
    /// An in-plane taper sharper than the limit: feathered slivers.
    FeatheredTaper,
}

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrintThroughSeverity {
    Error,
    Warning,
}

/// The kind of change a fix makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FixAction {
    /// Thicken the material to the target.
    Thicken,
    /// Thicken to the next even number of beads.
    WholeWalls,
    /// Close the gap (fuse) or open it to the target.
    FuseOrSeparate,
    /// Open the gap to the target.
    StandOff,
    /// Taper or fade the start.
    TaperOrFade,
    /// Blunt the tip or steepen the taper.
    Blunt,
}

/// The numbers behind a finding (only those that apply are given).
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct PrintThroughNumbers {
    /// The least width of the material, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    /// The width over two line widths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall_pairs: Option<f64>,
    /// The beads the material prints as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beads: Option<u32>,
    /// The least width of the gap, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    /// How far the material reaches past the layer below, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reach_mm: Option<f64>,
    /// The start's angle from the print direction (the skin), degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_angle_deg: Option<f64>,
    /// The layer's area over the layer below's, less one (0.28: 28 % more material).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material_step: Option<f64>,
    /// The taper's angle, degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taper_deg: Option<f64>,
    /// The length along the boundary the finding covers in its narrowest layer, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
}

/// A suggested fix.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PrintThroughFix {
    /// What kind of change.
    pub action: FixAction,
    /// What the fix does, in one sentence.
    pub text: String,
    /// The width or gap to reach, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_mm: Option<f64>,
    /// The shallowest and steepest taper to use, degrees from the skin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taper_deg: Option<[f64; 2]>,
    /// The shortest fade, mm along the print direction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade_mm: Option<f64>,
}

/// One finding, as a hint card.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PrintThroughFinding {
    /// A stable id: the kind, the body, the first layer and the place in that layer's section.
    pub id: String,
    pub kind: PrintThroughKind,
    pub severity: PrintThroughSeverity,
    /// The body it is on.
    pub body: String,
    /// The first and last layer it is found in (numbered from the bed).
    pub layers: [usize; 2],
    /// The level of its worst layer along the print direction, mm from the world origin.
    pub level_mm: f64,
    /// Where it is worst, world mm.
    pub location: [f64; 3],
    /// The numbers.
    pub numbers: PrintThroughNumbers,
    /// What was noticed, in one sentence.
    pub noticed: String,
    /// The suggested fix.
    pub fix: PrintThroughFix,
}

/// The findings counted.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PrintThroughSummary {
    pub total: usize,
    pub errors: usize,
    pub warnings: usize,
}

/// `inspect.print_through`'s reply.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PrintThrough {
    /// The unit print direction.
    pub print_direction: [f64; 3],
    /// The layer height used, mm.
    pub layer_height_mm: f64,
    /// The line width used, mm.
    pub line_width_mm: f64,
    /// The bodies checked, in order.
    pub bodies_checked: Vec<String>,
    /// How many layers were checked.
    pub layers_checked: usize,
    /// The findings, by layer, then kind.
    pub findings: Vec<PrintThroughFinding>,
    pub summary: PrintThroughSummary,
}

#[cfg(test)]
#[path = "print_through_tests.rs"]
mod tests;
