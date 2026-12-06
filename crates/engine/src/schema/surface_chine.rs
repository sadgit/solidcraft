//! Contract and result type for `surface.chine` (`cmd/surface_chine.rs`).

use schemars::JsonSchema;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::check::whole;
use super::features::FeatureResult;
use super::types::{ChineAxisParam, ChineGirthParam, ChineLawParam, FeatureCommon, LengthExpr, Point3, feature_common};

/// Rebuild a B-spline face's hand-drawn chine (two nearly coincident rows of its control net) as
/// a real crease: two faces meeting on one edge over the sharp range, and a blend face between
/// them that fades in to `setback` outside it.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ChineParams {
    /// The body the face is on, by name.
    #[serde(deserialize_with = "req_body")]
    pub body: String,
    /// A point on the face, which must lie on an untrimmed polynomial B-spline surface.
    pub face: Point3,
    /// Where the chine runs, as the face's girth parameter (u, or v with `girth: v`), in the
    /// face's own parameters.
    #[serde(deserialize_with = "girth_at")]
    pub at: f64,
    /// Default: u.
    #[serde(default)]
    pub girth: Option<ChineGirthParam>,
    /// Default: x.
    #[serde(default)]
    pub axis: Option<ChineAxisParam>,
    /// Where the sharp range starts along `axis`. Default: the start of the run.
    #[serde(default)]
    pub sharp_from: Option<LengthExpr>,
    /// Where the sharp range ends along `axis`. Default: the end of the run.
    #[serde(default)]
    pub sharp_to: Option<LengthExpr>,
    /// The setback at the ends of the run outside the sharp range, 0 or more. Default: 0 (the
    /// whole run sharp).
    #[serde(default)]
    pub setback: Option<LengthExpr>,
    /// Default: power.
    #[serde(default)]
    pub law: Option<ChineLawParam>,
    /// The power law's exponent, above 1 and at most 8. Default: 2.
    #[serde(default, deserialize_with = "power")]
    pub power: Option<f64>,
    /// A section already made along `axis` that the result must still meet in position and
    /// tangent. Needs `match_length`.
    #[serde(default)]
    pub match_at: Option<LengthExpr>,
    /// How far from `match_at` the new shape blends in; its sign says which way. Not 0.
    #[serde(default)]
    pub match_length: Option<LengthExpr>,
    #[serde(flatten, deserialize_with = "feature_common")]
    pub common: FeatureCommon,
}

/// What `surface.chine` says about a `face` it cannot read.
pub(crate) const FACE: &str = "`face` must be a point [x, y, z] of numbers";
/// What `surface.chine` says about an `at` it cannot read.
pub(crate) const AT: &str = "`at` must be the face's girth parameter, a number";
/// The largest power the setback law takes (as the feature checks it).
pub(crate) const MAX_POWER: f64 = 8.0;
/// What `surface.chine` says about a `power` out of range.
pub(crate) const POWER: &str = "`power` must be a number above 1 and at most 8";

fn girth_at<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Value::deserialize(d)?.as_f64().filter(|v| v.is_finite()).ok_or_else(|| D::Error::custom(whole(AT)))
}

fn power<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    match Value::deserialize(d)? {
        Value::Null => Ok(None),
        v => v.as_f64().filter(|v| v.is_finite() && *v > 1.0 && *v <= MAX_POWER).map(Some).ok_or_else(|| D::Error::custom(whole(POWER))),
    }
}

fn req_body<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match Value::deserialize(d)? {
        Value::String(s) => Ok(s),
        _ => Err(D::Error::custom(whole("`body` is required"))),
    }
}

/// What the rebuilt chine is like.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct ChineReportOut {
    /// The faces of the result.
    pub faces: usize,
    /// The result's edges on one face only: its outline.
    pub open_edges: usize,
    /// How far the result leaves the original face at most (mm), sampled.
    pub max_deviation: f64,
    /// The largest gap between neighbouring faces along an edge they share (mm).
    pub joint_gap: f64,
    /// The smallest and largest angle between the faces across the sharp chine (deg); absent
    /// with no sharp range.
    pub crease_angle: Option<[f64; 2]>,
    /// The largest angle between the blend face and a neighbour across their edge (deg); 0 with
    /// no blend.
    pub blend_kink: f64,
    /// How far the result is from the face at the matched section (mm); absent with none.
    pub match_error: Option<f64>,
    /// The largest angle between their normals there (deg); absent with no matched section.
    pub match_angle: Option<f64>,
    /// How far apart the tangent lines of the rows beside the chine pass at most (mm): 0 when
    /// they meet.
    pub corner_skew: f64,
}

/// What `surface.chine` returns: a feature command's reply, with the chine's report.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChineResult {
    #[serde(flatten)]
    pub feature: FeatureResult,
    /// What the rebuilt chine is like; absent when the feature did not build.
    pub report: Option<ChineReportOut>,
}

#[cfg(test)]
#[path = "surface_chine_tests.rs"]
mod tests;
