//! Print layers (`inspect.layers`): a body's exact sections at every layer of an FDM print, each
//! measured (area, perimeter, islands, loops), a relative estimate of each layer's time, the
//! jumps between one layer and the next, and where islands start. Every section, area, length
//! and island start comes from the kernel ([`solidcraft_kernel::slices_along`], exact plane sections of the
//! B-rep); this is the command layer: the parameters, the time estimate and the comparison of
//! each layer with the one below it. Read-only: the design is not touched.
//!
//! The print setup's names and defaults follow RFC 0023's FDM profile (`print_direction` +Z,
//! `layer_height_mm` 0.2, `line_width_mm` 0.4): the print bed is the body's lowest point along
//! the print direction, and the layer bands are whole layer heights from it.

use serde_json::Value;
use solidcraft_geom::prelude::*;
use solidcraft_kernel::api::record::{Plane, Vec3};
use solidcraft_kernel::api::{SliceLevels, Slices};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::print_layers::{BeadHint, BodyLayers, IslandStartReport, Jump, JumpKind, Layer, PrintLayers, PrintLayersParams};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

const CMD: &str = "inspect.layers";
const CONTRACT: TypedContract<PrintLayersParams> = TypedContract::new();

/// Most bodies one call measures when none is named.
const MAX_BODIES: usize = 16;
/// How far apart a section's loops may end and still be joined, mm.
const JOIN_TOL: f64 = 1e-6;
/// How closely an island's start is placed, mm.
const START_TOL: f64 = 1e-4;
/// Default and range of each setting.
const LAYER: (f64, f64, f64) = (0.2, 0.01, 10.0);
const LINE: (f64, f64, f64) = (0.4, 0.05, 10.0);
const WALLS: (u32, u32, u32) = (2, 1, 20);
const INFILL: (f64, f64, f64) = (0.15, 0.0, 1.0);
const JUMP: (f64, f64, f64) = (0.25, 0.01, 100.0);
/// Walls up to this many line widths thick are read for their beads.
const BEAD_LINES: f64 = 8.0;
/// Where along a wall its thickness is read, in line widths.
const BEAD_STEP: f64 = 0.25;
/// Two beads fill a wall from this many line widths ...
const TWO_BEADS_FROM: f64 = 1.7;
/// ... up to this many.
const TWO_BEADS_TO: f64 = 2.8;

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new(CMD, "Print Layers", crate::checked!("inspect.layers", print_layers))
    .icon("measure")
    .noundo()
    .read_only()
    .contract(&CONTRACT)
    .output(output_schema_for::<PrintLayers>)
    .params(
        "body?: name (default every visible solid body, each on its own); print_direction?: X, Y, Z or [x,y,z] (default +Z); \
         layer_height_mm?: 0.01…10 (default 0.2); line_width_mm?: 0.05…10 (default 0.4); walls?: 1…20 (default 2); infill?: 0…1 (default 0.15); \
         jump_ratio?: 0.01…100 (default 0.25) → print_direction, layer_height_mm, line_width_mm, walls, infill, jump_ratio, \
         bodies: [{body, span_mm, layers: [{index, level_mm, band_mm, area_mm2, perimeter_mm, islands, loops, relative_time, \
         thinnest_wall_mm?, beads?, bead_hint?: clean | odd_beads | too_thin}], \
         island_starts: [{layer, level_mm, level_bound_mm, location, on_bed}], jumps: [{layer, kind: area_increase | area_decrease | \
         time_increase | time_decrease | islands, from, to, ratio}], total_relative_time, max_area_mm2, max_islands}]. \
         Each layer is the exact section at the middle of its band, the bands whole layer heights from the body's lowest point. \
         relative_time is extrusion path length in mm (walls × perimeter + area × infill / line width): relative, not seconds. \
         The bead hint reads the thinnest wall under 8 line widths w: two beads from 1.7 w to 2.8 w, else the thickness over w \
         rounded, an odd count leaving an open bead (typical for slicers with variable-width walls)",
    )];

/// `given` within `[lo, hi]`, or the default.
fn setting(name: &str, given: Option<f64>, (default, lo, hi): (f64, f64, f64)) -> Result<f64> {
    match given {
        None => Ok(default),
        Some(x) if x.is_finite() && (lo..=hi).contains(&x) => Ok(x),
        Some(_) => Err(bad(CMD, format!("`{name}` must be a number from {lo} to {hi}"))),
    }
}

/// The extrusion path of one layer, in mm: `walls` passes round every loop, and the fill (the
/// section's area at `infill` over lines `line` wide). The walls' own area is not taken from the
/// fill: a relative estimate, kept simple so layers compare.
fn relative_time(perimeter: f64, area: f64, walls: u32, infill: f64, line: f64) -> f64 {
    f64::from(walls) * perimeter + area * infill / line
}

/// The beads a wall `t` thick prints as with lines `w` wide, and whether it closes: the rule
/// typical for slicers with variable-width walls ([`BeadHint`]).
fn beads(t: f64, w: f64) -> (u32, BeadHint) {
    let lines = t / w;
    if lines < TWO_BEADS_FROM - 1e-9 {
        return (if lines < 1.0 { 0 } else { 1 }, BeadHint::TooThin);
    }
    if lines <= TWO_BEADS_TO + 1e-9 {
        return (2, BeadHint::Clean);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few lines, positive
    let n = lines.round().min(f64::from(u32::MAX)) as u32;
    (n, if n % 2 == 1 { BeadHint::OddBeads } else { BeadHint::Clean })
}

/// `(to - from) / from`, `None` when the layer below has nothing to compare with.
fn change(from: f64, to: f64) -> Option<f64> {
    (from > 0.0).then(|| (to - from) / from)
}

fn print_layers(s: &mut Session, p: &Value) -> Result<Value> {
    let params: PrintLayersParams = crate::schema::read(CMD, p)?;
    let layer = setting("layer_height_mm", params.layer_height_mm, LAYER)?;
    let line = setting("line_width_mm", params.line_width_mm, LINE)?;
    let infill = setting("infill", params.infill, INFILL)?;
    let jump = setting("jump_ratio", params.jump_ratio, JUMP)?;
    let walls = match params.walls {
        None => WALLS.0,
        Some(w) if (WALLS.1..=WALLS.2).contains(&w) => w,
        Some(_) => return Err(bad(CMD, format!("`walls` must be a whole number from {} to {}", WALLS.1, WALLS.2))),
    };
    let direction = params.print_direction.map_or(Vec3::Z, |d| d.0);
    let plane = Plane::from_normal(Vec3::ZERO, direction).ok_or_else(|| bad(CMD, "`print_direction` must not be zero"))?;
    let normal = plane.normal();

    let st = s.world_state()?;
    let picked: Vec<&solidcraft_doc::ModelBody> = match params.body.as_deref() {
        Some(name) => vec![st.body(name).ok_or_else(|| bad(CMD, format!("no body `{name}`")))?],
        None => st.bodies.iter().filter(|b| s.body_visible(&b.name) && !b.body.is_mesh() && !b.is_surface()).collect(),
    };
    if picked.is_empty() {
        return Err(bad(CMD, "there are no visible solid bodies to measure: name a `body`"));
    }
    if picked.len() > MAX_BODIES {
        return Err(bad(CMD, format!("more than {MAX_BODIES} solid bodies are shown: name the `body` to measure")));
    }
    let cancelled = || solidcraft_kernel::stop_token().is_some_and(|t| t.is_cancelled()) || solidcraft_kernel::watch::cancelled();
    let mut bodies = Vec::new();
    for b in picked {
        if cancelled() {
            return Err(crate::EngineError::Cancelled(CMD.into()));
        }
        if b.body.is_mesh() || b.is_surface() {
            return Err(bad(CMD, format!("`{}` is not a solid with exact faces: its layers can't be measured", b.name)));
        }
        let found = match solidcraft_kernel::slices_along(&b.body, &plane, &SliceLevels::Step(layer), JOIN_TOL, START_TOL) {
            Ok(found) => found,
            Err(_) if cancelled() => return Err(crate::EngineError::Cancelled(CMD.into())),
            Err(e) => return Err(bad(CMD, format!("`{}`: {e}", b.name))),
        };
        bodies.push(body_layers(&b.name, &found, walls, infill, line, jump));
        // a stop while the walls were read left hints out: no whole answer
        if cancelled() {
            return Err(crate::EngineError::Cancelled(CMD.into()));
        }
    }
    let reply = PrintLayers {
        print_direction: [normal.x, normal.y, normal.z],
        layer_height_mm: layer,
        line_width_mm: line,
        walls,
        infill,
        jump_ratio: jump,
        bodies,
    };
    serde_json::to_value(reply).map_err(|e| bad(CMD, e.to_string()))
}

/// One body's layers, island starts and jumps.
fn body_layers(name: &str, found: &Slices, walls: u32, infill: f64, line: f64, jump: f64) -> BodyLayers {
    let layers: Vec<Layer> = found
        .slices
        .iter()
        .enumerate()
        .map(|(index, c)| {
            // the thinnest wall, if any is under BEAD_LINES; a refusal leaves the hint out, the
            // layer's measures stand
            let thinnest = solidcraft_kernel::thinnest_material(&c.regions, BEAD_LINES * line, BEAD_STEP * line, JOIN_TOL).ok().flatten();
            let hint = thinnest.map(|t| beads(t, line));
            Layer {
                index,
                level_mm: c.level,
                band_mm: c.band,
                area_mm2: c.area,
                perimeter_mm: c.perimeter,
                islands: c.regions.len(),
                loops: c.loops,
                relative_time: relative_time(c.perimeter, c.area, walls, infill, line),
                thinnest_wall_mm: thinnest,
                beads: hint.map(|h| h.0),
                bead_hint: hint.map(|h| h.1),
            }
        })
        .collect();
    let mut jumps = Vec::new();
    for (below, at) in layers.iter().zip(layers.iter().skip(1)) {
        let mut flag = |kind_up, kind_down, from: f64, to: f64| {
            if let Some(ratio) = change(from, to).filter(|r| r.abs() > jump) {
                jumps.push(Jump { layer: at.index, kind: if ratio > 0.0 { kind_up } else { kind_down }, from, to, ratio });
            }
        };
        flag(JumpKind::AreaIncrease, JumpKind::AreaDecrease, below.area_mm2, at.area_mm2);
        flag(JumpKind::TimeIncrease, JumpKind::TimeDecrease, below.relative_time, at.relative_time);
        if below.islands != at.islands {
            #[allow(clippy::cast_precision_loss)] // island counts are small
            let (from, to) = (below.islands as f64, at.islands as f64);
            jumps.push(Jump { layer: at.index, kind: JumpKind::Islands, from, to, ratio: to - from });
        }
    }
    let island_starts = found
        .starts
        .iter()
        .map(|t| IslandStartReport {
            layer: t.slice,
            level_mm: t.level,
            level_bound_mm: t.level_bound,
            location: [t.point.x, t.point.y, t.point.z],
            on_bed: t.level - t.level_bound <= found.span[0] + START_TOL,
        })
        .collect();
    BodyLayers {
        body: name.to_string(),
        span_mm: found.span,
        total_relative_time: layers.iter().map(|l| l.relative_time).sum(),
        max_area_mm2: layers.iter().map(|l| l.area_mm2).fold(0.0, f64::max),
        max_islands: layers.iter().map(|l| l.islands).max().unwrap_or(0),
        layers,
        island_starts,
        jumps,
    }
}
