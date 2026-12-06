//! Contract and reply types for `inspect.layers` in `cmd/print_layers.rs`: a body's exact sections
//! at every print layer, measured, with a relative estimate of each layer's time and the jumps
//! between layers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{AxisDir, present};

/// `inspect.layers`: measure a body's sections at every print layer along the print direction.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PrintLayersParams {
    /// One body to measure (default: every visible solid body, each on its own).
    #[serde(default)]
    pub body: Option<String>,
    /// The print direction, the way the layers stack: X, Y, Z or [x, y, z] (default +Z). The
    /// print bed is the body's lowest point along it.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AxisDir")]
    pub print_direction: Option<AxisDir>,
    /// The layer height in mm, 0.01 to 10 (default 0.2). Each layer is measured at the middle of
    /// its band.
    #[serde(default)]
    pub layer_height_mm: Option<f64>,
    /// The extrusion line width in mm, 0.05 to 10 (default 0.4).
    #[serde(default)]
    pub line_width_mm: Option<f64>,
    /// How many perimeter walls each loop gets, 1 to 20 (default 2).
    #[serde(default)]
    pub walls: Option<u32>,
    /// The fill density inside the walls, 0 to 1 (default 0.15).
    #[serde(default)]
    pub infill: Option<f64>,
    /// The change from one layer to the next, as a fraction of the layer below, above which the
    /// layer is flagged: 0.01 to 100 (default 0.25).
    #[serde(default)]
    pub jump_ratio: Option<f64>,
}

/// What changed between a layer and the one below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JumpKind {
    /// The section's area grew by more than the ratio.
    AreaIncrease,
    /// The section's area shrank by more than the ratio.
    AreaDecrease,
    /// The layer's relative time grew by more than the ratio.
    TimeIncrease,
    /// The layer's relative time shrank by more than the ratio.
    TimeDecrease,
    /// The number of islands changed.
    Islands,
}

/// How the thinnest wall of a layer prints as beads of the line width `w`, the rule typical for
/// slicers with variable-width walls: two beads stretch to fill a wall from about 1.7 w to 2.8 w;
/// past that the count is the thickness over `w`, rounded, and an even count closes while an odd
/// one leaves an open bead or gap fill down the middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BeadHint {
    /// Two beads, or an even count: the wall closes cleanly.
    Clean,
    /// An odd count of three or more: an open bead or gap fill down the middle.
    OddBeads,
    /// Under about 1.7 w: too thin for two beads; gap fill, or an open wall.
    TooThin,
}

/// One print layer, measured on the exact section at the middle of its band.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Layer {
    /// The layer's number, 0 on the bed.
    pub index: usize,
    /// The section's level along the print direction, in mm from the world origin.
    pub level_mm: f64,
    /// The band the layer prints, `[bottom, top]`, in mm along the print direction.
    pub band_mm: [f64; 2],
    /// The section's area, mm².
    pub area_mm2: f64,
    /// The section's perimeter, every loop's length summed, mm.
    pub perimeter_mm: f64,
    /// How many separate regions (islands) the section has.
    pub islands: usize,
    /// How many loops it has, outer loops and holes.
    pub loops: usize,
    /// A relative estimate of the layer's time: the length of extrusion path, in mm, of `walls`
    /// passes round every loop plus the fill (the area times `infill` over the line width). Not
    /// seconds: speeds, travel and acceleration are left out.
    pub relative_time: f64,
    /// The thinnest wall of the section, in mm across the layer (a leaning skin is read across
    /// its section, thicker than square to its faces), when one is under 8 line widths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinnest_wall_mm: Option<f64>,
    /// The beads that wall prints as ([`BeadHint`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beads: Option<u32>,
    /// Whether that wall closes cleanly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bead_hint: Option<BeadHint>,
}

/// A jump between a layer and the one below it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Jump {
    /// The layer, whose value is compared with the layer below.
    pub layer: usize,
    /// What changed.
    pub kind: JumpKind,
    /// The value in the layer below.
    pub from: f64,
    /// The value in this layer.
    pub to: f64,
    /// `(to - from) / from`; for islands, the change in count.
    pub ratio: f64,
}

/// Where an island starts: material with nothing of the layer below under it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct IslandStartReport {
    /// The first layer the island is in.
    pub layer: usize,
    /// The level it starts at along the print direction, mm from the world origin.
    pub level_mm: f64,
    /// How closely `level_mm` is known, mm.
    pub level_bound_mm: f64,
    /// Where it starts, in world mm: the middle of its lowest section found.
    pub location: [f64; 3],
    /// Whether it starts on the bed (its lowest point is the body's lowest point).
    pub on_bed: bool,
}

/// The layers of one body.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BodyLayers {
    /// The body's name.
    pub body: String,
    /// The body's lowest and highest level along the print direction, mm from the world origin.
    pub span_mm: [f64; 2],
    /// Each layer, from the bed up.
    pub layers: Vec<Layer>,
    /// Each island's start, lowest first.
    pub island_starts: Vec<IslandStartReport>,
    /// The jumps above `jump_ratio`, from the bed up.
    pub jumps: Vec<Jump>,
    /// The layers' relative times summed.
    pub total_relative_time: f64,
    /// The largest section area, mm².
    pub max_area_mm2: f64,
    /// The most islands in one layer.
    pub max_islands: usize,
}

/// `inspect.layers`' reply.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PrintLayers {
    /// The unit print direction.
    pub print_direction: [f64; 3],
    /// The layer height used, mm.
    pub layer_height_mm: f64,
    /// The line width used, mm.
    pub line_width_mm: f64,
    /// The walls used.
    pub walls: u32,
    /// The fill density used.
    pub infill: f64,
    /// The jump ratio used.
    pub jump_ratio: f64,
    /// Each body measured, in order.
    pub bodies: Vec<BodyLayers>,
}

#[cfg(test)]
#[path = "print_layers_tests.rs"]
mod tests;
