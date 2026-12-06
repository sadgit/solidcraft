//! `surface.chine`: rebuild a B-spline face's hand-drawn chine, two nearly coincident rows of
//! its control net, as a real crease that can fade into a rounded turn along its run.

use serde_json::Value;
use solidcraft_doc::expr::Kind;
use solidcraft_doc::{BodyName, ChineAxis, ChineGirth, ChineLaw, Expr, FacePick, FeatureKind};

use super::CommandSpec;
use super::features::{add_feature, check_expr};
use crate::params::{bad, req_expr, str_, vec3};
use crate::schema::surface_chine::{AT, FACE, MAX_POWER, POWER};
use crate::schema::surface_chine::{ChineParams, ChineReportOut, ChineResult};
use crate::schema::{TypedContract, output_schema_for};
use crate::{EngineError, Result, Session};

const CONTRACT: TypedContract<ChineParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[CommandSpec::new("surface.chine", "Chine", crate::checked!("surface.chine", chine))
    .begins_edit()
    // The control-net family's icon until the panel brings one of its own.
    .icon("spline_cv")
    .contract(&CONTRACT)
    .output(output_schema_for::<ChineResult>)
    .params(
        "body: name; face: [x,y,z] a point on an untrimmed polynomial B-spline face; at: number (the face's girth parameter where the chine runs: the two nearly coincident control rows there become one sharp edge); girth?: u|v (which parameter crosses the chine; default u); axis?: x|y|z (positions along the run are measured on it; default x); sharp_from?, sharp_to?: length exprs (the sharp range along `axis`; default the whole run); setback?: length expr (the setback at the run's ends outside the sharp range, 0 or more; default 0); law?: power|smootherstep (how the setback grows from the sharp range: d_end·ξ^power or smootherstep, both C1 at the junction; default power); power?: number (above 1, at most 8; default 2); match_at?, match_length?: length exprs (a section along `axis` the result still meets in position and tangent; the new shape blends in over `match_length`, whose sign says which way). → the feature's reply and `report`: faces, open_edges, max_deviation (mm from the face), joint_gap, crease_angle [min,max] deg, blend_kink deg, match_error mm, match_angle deg, corner_skew. A one-face body is rebuilt in place, else the chine is a new surface body. A face that would fold, a range off the run or a face that is no B-spline is refused, saying why",
    )];

fn chine(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "surface.chine";
    let body = str_(p, "body").ok_or_else(|| bad(cmd, "`body` is required"))?.to_string();
    let face = p.get("face").and_then(vec3).ok_or_else(|| bad(cmd, FACE))?;
    let at = match p.get("at") {
        None | Some(Value::Null) => return Err(bad(cmd, "`at` is required")),
        Some(v) => v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, AT))?,
    };
    let keyword = |key: &str, expected: &str| -> Result<Option<String>> {
        match p.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(v)) => Ok(Some(v.to_ascii_lowercase())),
            Some(_) => Err(bad(cmd, format!("`{key}` must be one of {expected}"))),
        }
    };
    let girth = match keyword("girth", "u or v")?.as_deref() {
        None | Some("u") => ChineGirth::U,
        Some("v") => ChineGirth::V,
        Some(other) => return Err(bad(cmd, format!("unknown girth `{other}` (u or v)"))),
    };
    let axis = match keyword("axis", "x, y or z")?.as_deref() {
        None | Some("x") => ChineAxis::X,
        Some("y") => ChineAxis::Y,
        Some("z") => ChineAxis::Z,
        Some(other) => return Err(bad(cmd, format!("unknown axis `{other}` (x, y or z)"))),
    };
    let law = match keyword("law", "power or smootherstep")?.as_deref() {
        None | Some("power") => ChineLaw::Power,
        Some("smootherstep") => ChineLaw::Smootherstep,
        Some(other) => return Err(bad(cmd, format!("unknown law `{other}` (power or smootherstep)"))),
    };
    let power = match p.get("power") {
        None | Some(Value::Null) => 2.0,
        Some(v) => v.as_f64().filter(|v| v.is_finite() && *v > 1.0 && *v <= MAX_POWER).ok_or_else(|| bad(cmd, POWER))?,
    };
    // A length given: an expression, checked and evaluated; one given but not an expression is
    // refused, not read as left out.
    let length = |s: &Session, key: &str| -> Result<Option<(Expr, f64)>> {
        match p.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(_) => {
                let e = req_expr(cmd, p, key)?;
                check_expr(s, &e, Kind::Length, cmd, key)?;
                let v = s.doc.eval(&e, Kind::Length).map_err(|err| bad(cmd, format!("{key}: {err}")))?;
                if !v.is_finite() {
                    return Err(bad(cmd, format!("`{key}` must be a finite length")));
                }
                Ok(Some((e, v)))
            }
        }
    };
    let sharp_from = length(s, "sharp_from")?;
    let sharp_to = length(s, "sharp_to")?;
    if let (Some((_, a)), Some((_, b))) = (&sharp_from, &sharp_to)
        && a >= b
    {
        return Err(bad(cmd, "the sharp range must start before it ends (`sharp_from` below `sharp_to`)"));
    }
    let setback = length(s, "setback")?;
    if setback.as_ref().is_some_and(|(_, v)| *v < 0.0) {
        return Err(bad(cmd, "`setback` must be 0 or more"));
    }
    let match_at = length(s, "match_at")?;
    let match_length = length(s, "match_length")?;
    match (&match_at, &match_length) {
        (Some(_), None) | (None, Some(_)) => return Err(bad(cmd, "a matched section needs both `match_at` and `match_length`")),
        (_, Some((_, 0.0))) => return Err(bad(cmd, "`match_length` must not be 0")),
        _ => {}
    }
    // The parameters read in the contract's order first, then the design asked about them.
    if s.model.state().body(&body).is_none() {
        return Err(bad(cmd, format!("no body `{body}`")));
    }
    let kind = FeatureKind::SurfaceChine {
        body: BodyName::from(body),
        face: FacePick(face),
        girth,
        at,
        axis,
        sharp_from: sharp_from.map(|(e, _)| e),
        sharp_to: sharp_to.map(|(e, _)| e),
        setback: setback.map_or_else(|| Expr::from("0"), |(e, _)| e),
        law,
        power,
        match_at: match_at.map(|(e, _)| e),
        match_length: match_length.map(|(e, _)| e),
    };
    let mut out = add_feature(s, p, kind)?;
    let report =
        out.get("feature").and_then(Value::as_u64).and_then(|id| s.model.result(id).and_then(|res| res.state.chine_report(id)).cloned()).map(|r| {
            ChineReportOut {
                faces: r.faces,
                open_edges: r.open_edges,
                max_deviation: r.max_deviation,
                joint_gap: r.joint_gap,
                crease_angle: r.crease_angle,
                blend_kink: r.blend_kink,
                match_error: r.match_error,
                match_angle: r.match_angle,
                corner_skew: r.corner_skew,
            }
        });
    out["report"] = serde_json::to_value(report).map_err(|e| EngineError::Internal(cmd.into(), e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
#[path = "surface_chine_tests.rs"]
mod tests;
