//! Print-through (`inspect.print_through`): features that leave witness marks on a thin printed
//! skin, found layer by layer on the exact sections of the bodies and given as hint cards (what was
//! noticed, the numbers, a suggested fix). Every section, width, gap, corner angle and reach comes
//! from the kernel ([`kernel::slices_along`], [`kernel::narrow_stretches`],
//! [`kernel::sharp_corners`], [`kernel::reach_beyond`]): exact plane sections of the B-rep,
//! measured on their exact segments. This is the command layer: the parameters, the thresholds,
//! the joining of one finding's layers and the wording. Read-only: the design is not touched.
//!
//! The thresholds, for a line width `w` (default 0.4 mm), come from black-box slicing tests of
//! coupons (a slicer's output read, never its source):
//! - material under about `1.7 w` is too thin for two beads: gap fill, or an outer wall that opens
//!   into separate paths (`narrow_wall`, error); under `1 w` it may be dropped or folded
//!   (`dropped_wall`, error);
//! - two beads stretch to fill a wall from `1.7 w` to `2.8 w`; past that, up to `8 w`, the beads are
//!   the thickness over `w` rounded, and an odd count leaves an open bead or gap fill down the
//!   middle (`open_centre_bead`, warning). This is the rule typical for slicers with
//!   variable-width walls, shared with `inspect.layers`' bead hint;
//! - a gap under `fuse_gap_mm` (default 0.1) is fused by the slicer (`fused_gap`, warning); from
//!   there up to `1 w` the beads nearly touch (`ambiguous_gap`, warning: fuse, or separate by at
//!   least `1 w`; a cosmetic skin over a pad needs at least `2 w` and a slit of 0.2 to 0.4 mm);
//! - material that starts steeper than `max_start_angle_deg` (default 45°) from the skin, read as
//!   how far a layer reaches past the layer below over the layer height, prints its first layer in
//!   air and steps the material (about 28 % in one layer in a test) (`abrupt_start`, warning: taper
//!   it 30 to 45° or fade it over at least five times its depth); an island that starts off the
//!   bed is `starts_in_air` (warning);
//! - an in-plane taper sharper than `min_taper_deg` (default 20°) leaves feathered slivers
//!   (`feathered_taper`, warning).
//!
//! The print setup's names and defaults follow RFC 0023's FDM profile.

use serde_json::Value;
use solidcraft_geom::prelude::*;
use solidcraft_kernel::api::record::{Plane, Region2, Vec2, Vec3};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::print_layers::BeadHint;
use crate::schema::print_through::{
    FixAction, PrintThrough, PrintThroughFinding, PrintThroughFix, PrintThroughKind as Kind, PrintThroughNumbers, PrintThroughParams,
    PrintThroughSeverity as Severity, PrintThroughSummary,
};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session, kernel};

const CMD: &str = "inspect.print_through";
const CONTRACT: TypedContract<PrintThroughParams> = TypedContract::new();

/// Most bodies one call checks.
const MAX_BODIES: usize = 16;
/// Most layers one call checks.
const MAX_LAYERS: usize = 4000;
/// How far apart a section's loops may end and still be joined, mm.
const JOIN_TOL: f64 = 1e-6;
/// How closely an island's start is placed, mm.
const START_TOL: f64 = 1e-4;
/// Rounding allowed on comparing widths with a threshold, mm.
const TOL: f64 = 1e-7;
/// The thickest skin, in line widths, the bead check judges.
const BEAD_LINES: f64 = 8.0;
/// Under this many line widths a wall is too thin for two beads.
const TWO_BEADS_FROM: f64 = 1.7;
/// Samples along a section's boundary per line width.
const SAMPLES_PER_LINE: f64 = 4.0;
/// The taper and the fade suggested for an abrupt start.
const TAPER: [f64; 2] = [30.0, 45.0];
const FADE_DEPTHS: f64 = 5.0;
/// Default and range of each setting.
const LAYER: (f64, f64, f64) = (0.2, 0.01, 10.0);
const LINE: (f64, f64, f64) = (0.4, 0.05, 10.0);
const FUSE: (f64, f64, f64) = (0.1, 0.0, 10.0);
const START: (f64, f64, f64) = (45.0, 1.0, 89.0);
const SLIVER: (f64, f64, f64) = (20.0, 1.0, 89.0);

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new(CMD, "Check Print-Through", crate::checked!("inspect.print_through", print_through))
    .icon("measure")
    .noundo()
    .read_only()
    .contract(&CONTRACT)
    .output(output_schema_for::<PrintThrough>)
    .params(
        "body?: name; bodies?: [names] (default every visible solid body, together on one bed); print_direction?: X, Y, Z or [x,y,z] (default +Z); \
         layer_height_mm?: 0.01…10 (default 0.2); line_width_mm?: w, 0.05…10 (default 0.4); fuse_gap_mm?: 0…10 (default 0.1); \
         max_start_angle_deg?: 1…89 (default 45, from the skin); min_taper_deg?: 1…89 (default 20) → print_direction, layer_height_mm, line_width_mm, \
         bodies_checked, layers_checked, findings: [{id, kind: dropped_wall | narrow_wall | open_centre_bead | fused_gap | ambiguous_gap | abrupt_start | \
         starts_in_air | feathered_taper, severity: error | warning, body, layers: [first, last], level_mm, location: [x,y,z], numbers: {width_mm?, wall_pairs?, beads?, \
         gap_mm?, reach_mm?, start_angle_deg?, material_step?, taper_deg?, length_mm?}, noticed, fix: {action: thicken | whole_walls | fuse_or_separate | \
         stand_off | taper_or_fade | blunt, text, target_mm?, taper_deg?, fade_mm?}}], summary: {total, errors, warnings}. Read on the exact section of every \
         layer: material under 1.7w is too thin for two beads (under 1w it may be dropped), a skin of an odd bead count past 2.8w leaves an open centre bead, a gap \
         under fuse_gap_mm fuses and one up to 1w is ambiguous, a start steeper than the limit prints in air, a taper sharper than min_taper_deg feathers",
    )];

/// `given` within `[lo, hi]`, or the default.
fn setting(name: &str, given: Option<f64>, (default, lo, hi): (f64, f64, f64)) -> Result<f64> {
    match given {
        None => Ok(default),
        Some(x) if x.is_finite() && (lo..=hi).contains(&x) => Ok(x),
        Some(_) => Err(bad(CMD, format!("`{name}` must be a number from {lo} to {hi}"))),
    }
}

/// A length to a hundredth of a millimetre, as text.
fn mm(x: f64) -> String {
    format!("{:.2}", x)
}

/// The settings one call judges by.
#[derive(Clone, Copy)]
struct Rules {
    layer: f64,
    w: f64,
    fuse: f64,
    start_deg: f64,
    sliver_deg: f64,
}

/// One finding in one layer, before its layers are joined.
struct Seen {
    kind: Kind,
    body: usize,
    region: usize,
    loop_index: usize,
    layer: usize,
    level: f64,
    at: Vec2,
    /// The number the layers are compared by: a width, a gap, a reach or an angle.
    value: f64,
    numbers: PrintThroughNumbers,
}

/// A finding's layers joined.
struct Group {
    seen: Seen,
    first: usize,
    last: usize,
}

impl Kind {
    /// Whether a smaller value is worse (widths, gaps, taper angles) or a larger one (reaches).
    fn smaller_is_worse(self) -> bool {
        !matches!(self, Kind::AbruptStart)
    }
    fn severity(self) -> Severity {
        match self {
            Kind::DroppedWall | Kind::NarrowWall => Severity::Error,
            _ => Severity::Warning,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Kind::DroppedWall => "dropped_wall",
            Kind::NarrowWall => "narrow_wall",
            Kind::OpenCentreBead => "open_centre_bead",
            Kind::FusedGap => "fused_gap",
            Kind::AmbiguousGap => "ambiguous_gap",
            Kind::AbruptStart => "abrupt_start",
            Kind::StartsInAir => "starts_in_air",
            Kind::FeatheredTaper => "feathered_taper",
        }
    }
}

fn print_through(s: &mut Session, p: &Value) -> Result<Value> {
    let params: PrintThroughParams = crate::schema::read(CMD, p)?;
    let rules = Rules {
        layer: setting("layer_height_mm", params.layer_height_mm, LAYER)?,
        w: setting("line_width_mm", params.line_width_mm, LINE)?,
        fuse: setting("fuse_gap_mm", params.fuse_gap_mm, FUSE)?,
        start_deg: setting("max_start_angle_deg", params.max_start_angle_deg, START)?,
        sliver_deg: setting("min_taper_deg", params.min_taper_deg, SLIVER)?,
    };
    if rules.fuse >= rules.w {
        return Err(bad(CMD, "`fuse_gap_mm` must be less than `line_width_mm`"));
    }
    let direction = params.print_direction.map_or(Vec3::Z, |d| d.0);
    let plane = Plane::from_normal(Vec3::ZERO, direction).ok_or_else(|| bad(CMD, "`print_direction` must not be zero"))?;
    let normal = plane.normal();

    let st = s.world_state()?;
    let mut names: Vec<String> = Vec::new();
    for n in params.body.into_iter().chain(params.bodies.into_iter().flat_map(|l| l.0)) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let picked: Vec<&solidcraft_doc::ModelBody> = if names.is_empty() {
        st.bodies.iter().filter(|b| s.body_visible(&b.name) && !b.body.is_mesh() && !b.is_surface()).collect()
    } else {
        names.iter().map(|n| st.body(n).ok_or_else(|| bad(CMD, format!("no body `{n}`")))).collect::<Result<_>>()?
    };
    if picked.is_empty() {
        return Err(bad(CMD, "there are no visible solid bodies to check: name a `body`"));
    }
    if picked.len() > MAX_BODIES {
        return Err(bad(CMD, format!("at most {MAX_BODIES} bodies in one call: name the `bodies` to check")));
    }
    if let Some(b) = picked.iter().find(|b| b.body.is_mesh() || b.is_surface()) {
        return Err(bad(CMD, format!("`{}` is not a solid with exact faces: it can't be checked", b.name)));
    }

    // one bed for every body: the layers run from the lowest point of them all
    let mut span = [f64::INFINITY, f64::NEG_INFINITY];
    for b in &picked {
        let [lo, hi] = kernel::levels_along_direction(&b.body, Vec3::ZERO, direction).map_err(|e| bad(CMD, format!("`{}`: {e}", b.name)))?;
        span = [span[0].min(lo), span[1].max(hi)];
    }
    let levels = layer_levels(span, rules.layer)?;
    let mut per_body = Vec::new();
    for b in &picked {
        let found = kernel::slices_along(&b.body, &plane, &kernel::Levels::At(levels.clone()), JOIN_TOL, START_TOL)
            .map_err(|e| bad(CMD, format!("`{}`: {e}", b.name)))?;
        per_body.push(found);
    }

    let mut seen: Vec<Seen> = Vec::new();
    let mut below: Option<(Vec<Region2>, f64, f64)> = None;
    for (layer, &level) in levels.iter().enumerate() {
        // the layer's regions from every body, each with its body and its index there
        let mut regions: Vec<Region2> = Vec::new();
        let mut owner: Vec<(usize, usize)> = Vec::new();
        let mut area = 0.0;
        for (bi, found) in per_body.iter().enumerate() {
            if let Some(c) = found.slices.get(layer) {
                owner.extend((0..c.regions.len()).map(|r| (bi, r)));
                regions.extend(c.regions.iter().cloned());
                area += c.area.value;
            }
        }
        if !regions.is_empty() {
            layer_findings(&mut seen, &regions, &owner, below.as_ref(), (layer, level, area), rules)?;
        }
        below = Some((regions, level, area));
    }
    for (bi, found) in per_body.iter().enumerate() {
        for t in &found.starts {
            if t.level.value - t.level.bound > span[0] + START_TOL {
                seen.push(Seen {
                    kind: Kind::StartsInAir,
                    body: bi,
                    region: t.region,
                    loop_index: 0,
                    layer: t.slice,
                    level: t.level.value,
                    at: t.at,
                    value: t.level.value,
                    numbers: PrintThroughNumbers::default(),
                });
            }
        }
    }

    let groups = join_layers(seen, rules.w);
    let mut findings: Vec<PrintThroughFinding> = groups
        .into_iter()
        .filter_map(|g| {
            let body = picked.get(g.seen.body)?.name.clone();
            Some(card(g, body, &plane, rules))
        })
        .collect();
    findings.sort_by(|a, b| a.layers[0].cmp(&b.layers[0]).then(a.kind.cmp(&b.kind)).then(a.id.cmp(&b.id)));
    let errors = findings.iter().filter(|f| f.severity == Severity::Error).count();
    let summary = PrintThroughSummary { total: findings.len(), errors, warnings: findings.len() - errors };
    let reply = PrintThrough {
        print_direction: [normal.x, normal.y, normal.z],
        layer_height_mm: rules.layer,
        line_width_mm: rules.w,
        bodies_checked: picked.iter().map(|b| b.name.clone()).collect(),
        layers_checked: levels.len(),
        findings,
        summary,
    };
    serde_json::to_value(reply).map_err(|e| bad(CMD, e.to_string()))
}

/// The middle of each layer's band, the bands whole layer heights from `span`'s low end (the last
/// one ends at its high end).
fn layer_levels([low, high]: [f64; 2], layer: f64) -> Result<Vec<f64>> {
    if !(low.is_finite() && high.is_finite() && low <= high) {
        return Err(bad(CMD, "the bodies' reach along the print direction can't be read"));
    }
    let count = ((high - low) / layer - 1e-9).ceil().max(1.0);
    #[allow(clippy::cast_precision_loss)] // MAX_LAYERS is small
    if count > MAX_LAYERS as f64 {
        return Err(bad(CMD, format!("more than {MAX_LAYERS} layers: use a larger `layer_height_mm`")));
    }
    // a whole number in 1..=MAX_LAYERS (checked above)
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = count as usize;
    Ok((0..n)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let lo = low + layer * i as f64;
            let hi = (lo + layer).min(high);
            lo + (hi - lo) * 0.5
        })
        .collect())
}

/// The findings of one layer: narrow material, skins that are not whole wall pairs, narrow gaps,
/// sharp tapers, and material reaching past the layer below (`below`: its regions, level and
/// area).
fn layer_findings(
    seen: &mut Vec<Seen>,
    regions: &[Region2],
    owner: &[(usize, usize)],
    below: Option<&(Vec<Region2>, f64, f64)>,
    (layer, level, area): (usize, f64, f64),
    rules: Rules,
) -> Result<()> {
    let w = rules.w;
    let step = w / SAMPLES_PER_LINE;
    let fail = |e: kernel::KernelError| bad(CMD, format!("layer {layer}: {e}"));
    let whose = |region: usize| owner.get(region).copied().unwrap_or((0, region));
    let mut push = |kind: Kind, region: usize, loop_index: usize, at: Vec2, value: f64, numbers: PrintThroughNumbers| {
        let (body, region) = whose(region);
        seen.push(Seen { kind, body, region, loop_index, layer, level, at, value, numbers });
    };
    // material too thin for two beads; both sides of a web find it, so the second is left out
    let mut found: Vec<kernel::Narrow> = Vec::new();
    for n in kernel::narrow_stretches(regions, kernel::Side::Material, TWO_BEADS_FROM * w, step, TOL).map_err(fail)? {
        if twin(&found, &n, w) {
            continue;
        }
        found.push(n);
        let kind = if n.min_width < w - TOL { Kind::DroppedWall } else { Kind::NarrowWall };
        let numbers = PrintThroughNumbers {
            width_mm: Some(n.min_width),
            wall_pairs: Some(n.min_width / (2.0 * w)),
            length_mm: Some(n.length),
            ..Default::default()
        };
        push(kind, n.region, n.loop_index, n.at, n.min_width, numbers);
    }
    // skins that print as an odd count of beads
    let mut found: Vec<kernel::Narrow> = Vec::new();
    for n in kernel::narrow_stretches(regions, kernel::Side::Material, BEAD_LINES * w, step, TOL).map_err(fail)? {
        if n.min_width < TWO_BEADS_FROM * w - TOL || twin(&found, &n, w) {
            continue;
        }
        found.push(n);
        let (beads, hint) = super::print_layers::beads(n.min_width, w);
        if hint == BeadHint::OddBeads {
            let numbers = PrintThroughNumbers {
                width_mm: Some(n.min_width),
                wall_pairs: Some(n.min_width / (2.0 * w)),
                beads: Some(beads),
                length_mm: Some(n.length),
                ..Default::default()
            };
            push(Kind::OpenCentreBead, n.region, n.loop_index, n.at, n.min_width, numbers);
        }
    }
    // gaps up to one line; both sides of a gap find it, so the second is left out
    let mut found: Vec<kernel::Narrow> = Vec::new();
    for n in kernel::narrow_stretches(regions, kernel::Side::Gap, w, step, TOL).map_err(fail)? {
        if twin(&found, &n, w) {
            continue;
        }
        found.push(n);
        let kind = if n.min_width < rules.fuse { Kind::FusedGap } else { Kind::AmbiguousGap };
        let numbers = PrintThroughNumbers { gap_mm: Some(n.min_width), length_mm: Some(n.length), ..Default::default() };
        push(kind, n.region, n.loop_index, n.at, n.min_width, numbers);
    }
    // in-plane tapers sharper than the limit
    for c in kernel::sharp_corners(regions, rules.sliver_deg.to_radians()).map_err(fail)? {
        let deg = c.angle.to_degrees();
        push(Kind::FeatheredTaper, c.region, c.loop_index, c.at, deg, PrintThroughNumbers { taper_deg: Some(deg), ..Default::default() });
    }
    // material reaching past the layer below by more than the steepest start allows
    if let Some((lower, below_level, below_area)) = below
        && !lower.is_empty()
    {
        let rise = level - below_level;
        let most = rise * rules.start_deg.to_radians().tan();
        for r in kernel::reach_beyond(regions, lower, most, step, TOL).map_err(fail)? {
            let angle = (r.distance / rise).atan().to_degrees();
            let material_step = (*below_area > 0.0).then(|| (area - below_area) / below_area);
            let numbers = PrintThroughNumbers {
                reach_mm: Some(r.distance),
                start_angle_deg: Some(angle),
                material_step,
                length_mm: Some(r.length),
                ..Default::default()
            };
            push(Kind::AbruptStart, r.region, r.loop_index, r.at, r.distance, numbers);
        }
    }
    Ok(())
}

/// Whether `n` is a stretch already found, seen from its other side or in another piece: as
/// narrow (to a micrometre), on the same middle line within a line width
/// ([`kernel::Narrow::same_place`]).
fn twin(found: &[kernel::Narrow], n: &kernel::Narrow, w: f64) -> bool {
    found.iter().any(|o| (o.min_width - n.min_width).abs() <= 1e-3 && o.same_place(n, w))
}

/// The findings of one kind in one place joined across layers: a finding carries on into the next
/// layer when that layer has one of the same kind on the same loop of the same region of the same
/// body, its number within a quarter of a line width; the group keeps its worst layer.
fn join_layers(mut seen: Vec<Seen>, w: f64) -> Vec<Group> {
    seen.sort_by_key(|s| s.layer);
    let mut groups: Vec<Group> = Vec::new();
    for f in seen {
        let open = groups.iter_mut().rev().find(|g| {
            g.last + 1 == f.layer
                && g.seen.kind == f.kind
                && g.seen.body == f.body
                && g.seen.region == f.region
                && g.seen.loop_index == f.loop_index
                && (g.seen.value - f.value).abs() <= 0.25 * w.max(if f.kind == Kind::FeatheredTaper { 20.0 } else { 0.0 })
        });
        match open {
            Some(g) => {
                g.last = f.layer;
                let worse = if f.kind.smaller_is_worse() { f.value < g.seen.value } else { f.value > g.seen.value };
                if worse {
                    let first = g.first;
                    g.seen = f;
                    g.first = first;
                }
            }
            None => {
                let layer = f.layer;
                groups.push(Group { seen: f, first: layer, last: layer });
            }
        }
    }
    groups
}

/// A group as a hint card: its id, the numbers, what was noticed and the suggested fix.
fn card(g: Group, body: String, plane: &Plane, rules: Rules) -> PrintThroughFinding {
    let w = rules.w;
    let (first, last) = (g.first, g.last);
    let f = g.seen;
    let at = kernel::plane_point(plane, f.at, f.level);
    let id = format!("{}/{}/L{}/r{}l{}", f.kind.name(), body, first, f.region, f.loop_index);
    let n = &f.numbers;
    let (noticed, fix) = match f.kind {
        Kind::DroppedWall => (
            format!("This material is {} mm wide, under one {} mm line: the slicer may drop it or fold it.", mm(f.value), mm(w)),
            PrintThroughFix {
                action: FixAction::Thicken,
                text: format!("Thicken it to at least {} mm (two lines), or remove it.", mm(2.0 * w)),
                target_mm: Some(2.0 * w),
                taper_deg: None,
                fade_mm: None,
            },
        ),
        Kind::NarrowWall => (
            format!(
                "This material is {} mm wide, too thin for two {} mm beads: it prints as gap fill, or its outer wall opens into separate paths and shows on the skin.",
                mm(f.value),
                mm(w)
            ),
            PrintThroughFix {
                action: FixAction::Thicken,
                text: format!("Thicken it to {} mm (two lines).", mm(2.0 * w)),
                target_mm: Some(2.0 * w),
                taper_deg: None,
                fade_mm: None,
            },
        ),
        Kind::OpenCentreBead => {
            // up to the next even count: thinning a skin weakens it
            let beads = n.beads.unwrap_or(3);
            let target = f64::from(beads + 1) * w;
            (
                format!(
                    "This skin is {} mm thick, {} beads of {} mm: an odd count leaves an open bead or gap fill down its middle.",
                    mm(f.value),
                    beads,
                    mm(w)
                ),
                PrintThroughFix {
                    action: FixAction::WholeWalls,
                    text: format!("Thicken it to an even number of beads: {} mm.", mm(target)),
                    target_mm: Some(target),
                    taper_deg: None,
                    fade_mm: None,
                },
            )
        }
        Kind::FusedGap => (
            format!("These two walls are {} mm apart, under {} mm: the slicer fuses them into one.", mm(f.value), mm(rules.fuse)),
            PrintThroughFix {
                action: FixAction::StandOff,
                text: format!("If they should stay apart, separate them by at least {} mm (one line); if not, join them.", mm(w)),
                target_mm: Some(w),
                taper_deg: None,
                fade_mm: None,
            },
        ),
        Kind::AmbiguousGap => (
            format!(
                "These two walls are {} mm apart, under one {} mm line: their beads nearly touch, so they may or may not fuse.",
                mm(f.value),
                mm(w)
            ),
            PrintThroughFix {
                action: FixAction::FuseOrSeparate,
                text: format!(
                    "Fuse them, or separate them by at least {} mm. A cosmetic skin over a pad needs at least {} mm and a slit of 0.2 to 0.4 mm.",
                    mm(w),
                    mm(2.0 * w)
                ),
                target_mm: Some(w),
                taper_deg: None,
                fade_mm: None,
            },
        ),
        Kind::AbruptStart => {
            let depth = f.value;
            (
                format!(
                    "This material starts {} mm out from the layer below, {:.0}° from the skin: its first layer prints in air and leaves a mark{}.",
                    mm(depth),
                    n.start_angle_deg.unwrap_or(90.0),
                    n.material_step.map(|m| format!(" ({:+.0} % material in one layer)", m * 100.0)).unwrap_or_default()
                ),
                PrintThroughFix {
                    action: FixAction::TaperOrFade,
                    text: format!("Taper its start 30 to 45° from the skin, or fade it in over at least {} mm.", mm(FADE_DEPTHS * depth)),
                    target_mm: None,
                    taper_deg: Some(TAPER),
                    fade_mm: Some(FADE_DEPTHS * depth),
                },
            )
        }
        Kind::StartsInAir => (
            format!("This island starts {} mm above the bed with nothing under it.", mm(f.level)),
            PrintThroughFix {
                action: FixAction::TaperOrFade,
                text: "Taper it down to the skin 30 to 45°, or give it a support.".into(),
                target_mm: None,
                taper_deg: Some(TAPER),
                fade_mm: None,
            },
        ),
        Kind::FeatheredTaper => (
            format!("This taper is {:.0}°, sharper than {:.0}°: its tip prints as feathered slivers.", f.value, rules.sliver_deg),
            PrintThroughFix {
                action: FixAction::Blunt,
                text: format!("Make the taper steeper than {:.0}°, or end it in a tip at least {} mm wide.", rules.sliver_deg, mm(2.0 * w)),
                target_mm: Some(2.0 * w),
                taper_deg: None,
                fade_mm: None,
            },
        ),
    };
    PrintThroughFinding {
        id,
        kind: f.kind,
        severity: f.kind.severity(),
        body,
        layers: [first, last],
        level_mm: f.level,
        location: [at.x, at.y, at.z],
        numbers: f.numbers,
        noticed,
        fix,
    }
}

#[cfg(test)]
#[path = "print_through_tests.rs"]
mod tests;
