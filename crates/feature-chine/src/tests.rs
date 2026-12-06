//! A synthetic V-section hull, built here from its own numbers: the run along X from 0 to 100,
//! each section a straight bottom from the keel to the chine and a straight topside from the
//! chine to the sheer, the chine drawn by hand as two nearly coincident rows of the net.

use solidcraft_kernel::backend::Solidcore;
use solidcraft_kernel_api::nets::SplineNet;
use solidcraft_kernel_api::{ControlNets, NetRefused};
use solidcraft_math::Vec3;
use solidcraft_math::prelude::*;

use crate::law::{Fade, Law, MatchBlend, smootherstep};
use crate::spec::{Axis, ChineError, ChineSpec, Girth, MatchSection};
use crate::{ChineReport, chine};

/// The gap between the two nearly coincident rows, each half of it from the corner.
const GAP: f64 = 0.05;

/// The section's keel, chine and sheer at `x`: a beam and a deadrise that change along the run.
fn section(x: f64) -> (Vec3, Vec3, Vec3) {
    let keel = Vec3::new(x, 0.0, -6.0 + 0.02 * x);
    let chine = Vec3::new(x, 10.0 + 0.05 * x, 2.0 + 0.01 * x);
    let sheer = Vec3::new(x, 12.0 + 0.06 * x, 14.0);
    (keel, chine, sheer)
}

/// The hull's net: 10 rows across (cubic), 6 columns along X (cubic). Rows 0 to 4 lie on the
/// bottom line, row 4 half the gap before the chine; rows 5 to 9 on the topside line, row 5 half
/// the gap past it. The tangent lines of rows 3–4 and 6–5 meet at the chine exactly.
fn hull() -> SplineNet {
    let (rows, cols) = (10, 6);
    let mut points = vec![[0.0; 3]; rows * cols];
    for j in 0..cols {
        let x = 20.0 * j as f64;
        let (keel, chine, sheer) = section(x);
        let tb = (chine - keel).normalized().unwrap();
        let tt = (sheer - chine).normalized().unwrap();
        let near_b = chine - tb * (GAP / 2.0);
        let near_t = chine + tt * (GAP / 2.0);
        for i in 0..5 {
            points[i * cols + j] = keel.lerp(near_b, i as f64 / 4.0).into();
        }
        for i in 5..10 {
            points[i * cols + j] = near_t.lerp(sheer, (i - 5) as f64 / 4.0).into();
        }
    }
    let uniform = |count: usize| -> Vec<f64> {
        let spans = count - 3;
        let mut k = vec![0.0; 4];
        k.extend((1..spans).map(|s| s as f64 / spans as f64));
        k.extend([1.0; 4]);
        k
    };
    SplineNet { degree: [3, 3], count: [rows, cols], knots: [uniform(rows), uniform(cols)], points }
}

/// The hull as a surface body of one face.
fn hull_body() -> solidcraft_kernel::Body {
    Solidcore.sheet_of_nets(&[hull()], 1e-6).unwrap().0
}

/// The chine runs between the Greville abscissae of rows 4 (3/7) and 5 (4/7).
fn spec() -> ChineSpec {
    ChineSpec { girth: Girth::U, at: 0.5, axis: Axis::X, sharp_from: None, sharp_to: None, setback: 0.0, law: Law::Power(2.0), matching: None }
}

/// The farthest the original face is from the corner (the virtual sharp) at the stations: how
/// far any sharp result must be from the face near its chine.
fn rounding() -> f64 {
    let net = hull();
    let corners: Vec<[f64; 3]> = (0..=10).map(|s| section(10.0 * s as f64).1.into()).collect();
    Solidcore.net_distances(&net, &corners).unwrap().into_iter().fold(0.0, f64::max)
}

fn build(spec: &ChineSpec) -> Result<(solidcraft_kernel::Body, ChineReport), ChineError> {
    chine(&Solidcore, &hull_body(), 0, spec)
}

/// The whole run sharp: the near-coincident rows become two faces meeting on one edge, the
/// virtual sharp, with a real crease along it. The result leaves the face only near the chine,
/// by no more than the face's own rounding there (the corner's distance from it).
#[test]
fn a_hull_of_near_coincident_rows_becomes_a_real_chine() {
    let (body, report) = build(&spec()).unwrap();
    assert_eq!(report.faces, 2, "{report:?}");
    assert_eq!(body.face_count(), 2);
    assert_eq!(report.open_edges, 6, "the chine edge is shared: {report:?}");
    assert!(report.joint_gap < 1e-9, "{report:?}");
    assert!(report.corner_skew < 1e-9, "the tangent lines meet at the chine: {report:?}");
    let [lo, hi] = report.crease_angle.unwrap();
    // the bottom and topside lines turn by 50 to 70 degrees at the chine along this run
    assert!(lo > 30.0 && hi < 90.0, "{report:?}");
    let round = rounding();
    assert!(round > 0.05, "the hand-made chine is rounded: {round}");
    assert!(report.max_deviation > 0.0 && report.max_deviation <= 1.05 * round + 1e-6, "{report:?} against {round}");
}

/// The fade law: no setback over the sharp range, and from its end the setback leaves 0 with
/// slope 0 (C1) for the power law with p > 1 and for smootherstep, reaching the stated setback
/// at the end of the run.
#[test]
fn the_fade_has_no_setback_over_the_sharp_range_and_starts_with_zero_slope() {
    for law in [Law::Power(2.0), Law::Power(1.5), Law::Smootherstep] {
        let fade = Fade { sharp: [40.0, 100.0], run: [0.0, 100.0], end: 3.0, law };
        for s in [40.0, 55.5, 99.0, 100.0] {
            assert_eq!(fade.setback(s), 0.0, "{law:?} at {s}");
        }
        assert!((fade.setback(0.0) - 3.0).abs() < 1e-12);
        // slope at the junction from the fade side
        let h = 1e-6;
        let slope = (fade.setback(40.0 - h) - fade.setback(40.0)) / h;
        assert!(slope.abs() < 1e-2, "{law:?}: slope {slope}");
        assert!(fade.setback(20.0) > 0.0 && fade.setback(20.0) < 3.0);
    }
    assert_eq!(smootherstep(-1.0), 0.0);
    assert_eq!(smootherstep(2.0), 1.0);
    assert!((smootherstep(0.5) - 0.5).abs() < 1e-15);
    let m = MatchBlend { at: 30.0, length: -10.0 };
    assert_eq!(m.weight(31.0), 0.0, "the made side is past the section, away from the blend");
    assert_eq!(m.weight(15.0), 1.0);
}

/// Sharp from X = 40 to the end, fading to a 1.5 setback at X = 0: the sharp stretch is two
/// faces sharing the chine edge exactly (no setback there), the fade three faces with the blend
/// collapsing to the corner at the junction; every shared edge is closed.
#[test]
fn a_fade_adds_a_blend_that_collapses_at_the_junction() {
    let s = ChineSpec { sharp_from: Some(40.0), setback: 1.5, ..spec() };
    let (body, report) = build(&s).unwrap();
    assert_eq!(report.faces, 5, "{report:?}");
    assert_eq!(body.face_count(), 5);
    assert!(report.joint_gap < 1e-9, "{report:?}");
    assert!(report.crease_angle.is_some());
    assert!(report.blend_kink < 25.0, "the blend roughly follows its neighbours: {report:?}");
    // the smootherstep law builds too
    let s = ChineSpec { sharp_from: Some(40.0), setback: 1.5, law: Law::Smootherstep, ..spec() };
    assert_eq!(build(&s).unwrap().1.faces, 5);
}

/// A section already made at X = 20: the result meets the face there in position and normal,
/// and the new shape blends in over the next 50, up to the sharp range. (A blend shorter than the
/// net's knot spans allow, such as 30 to 60 on this coarse net, is refused as too short.)
#[test]
fn a_matched_section_meets_the_face_in_position_and_normal() {
    let s = ChineSpec { sharp_from: Some(70.0), setback: 1.0, matching: Some(MatchSection { at: 20.0, length: 50.0 }), ..spec() };
    let (_, report) = build(&s).unwrap();
    let err = report.match_error.unwrap();
    let ang = report.match_angle.unwrap();
    assert!(err < 1e-6, "{report:?}");
    assert!(ang.to_radians() < 1e-6, "{report:?}");
    assert!(report.joint_gap < 1e-9, "{report:?}");
    let short = ChineSpec { sharp_from: Some(60.0), setback: 1.0, matching: Some(MatchSection { at: 30.0, length: 30.0 }), ..spec() };
    assert!(matches!(build(&short), Err(ChineError::MatchTooShort)));
}

/// Refusals: a sharp range that starts after it ends or misses the run, a setback so large the
/// bottom would fold back past the keel, a chine at the face's edge, and a face that is no
/// B-spline face.
#[test]
fn bad_ranges_folds_and_planes_are_refused() {
    let backwards = ChineSpec { sharp_from: Some(60.0), sharp_to: Some(40.0), ..spec() };
    assert!(matches!(build(&backwards), Err(ChineError::Spec(_))));
    let missing = ChineSpec { sharp_from: Some(150.0), ..spec() };
    assert!(matches!(build(&missing), Err(ChineError::Spec(_))));
    let short_match = ChineSpec { matching: Some(MatchSection { at: 30.0, length: 200.0 }), ..spec() };
    assert!(matches!(build(&short_match), Err(ChineError::Spec(_))));
    let fold = ChineSpec { sharp_from: Some(50.0), setback: 40.0, ..spec() };
    assert!(matches!(build(&fold), Err(ChineError::Fold { .. })), "{:?}", build(&fold).map(|r| r.1));
    let edge = ChineSpec { at: 0.02, ..spec() };
    assert!(matches!(build(&edge), Err(ChineError::NearEdge(_))));
    let flat = ChineSpec { law: Law::Power(1.0), ..spec() };
    assert!(matches!(build(&flat), Err(ChineError::Spec(_))), "a power of 1 starts with a kink");
    let block = solidcraft_kernel::box_solid(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 3.0)).unwrap();
    assert!(matches!(chine(&Solidcore, &block, 0, &spec()), Err(ChineError::Face(NetRefused::NotSpline { .. }))));
}

/// The girth along v: the same hull turned builds the same chine.
#[test]
fn a_face_whose_girth_is_v_builds_the_same_chine() {
    let net = hull();
    let [rows, cols] = net.count;
    let mut points = Vec::new();
    for j in 0..cols {
        for i in 0..rows {
            points.push(net.point(i, j).unwrap());
        }
    }
    let turned = SplineNet { degree: [3, 3], count: [cols, rows], knots: [net.knots[1].clone(), net.knots[0].clone()], points };
    let body = Solidcore.sheet_of_nets(&[turned], 1e-6).unwrap().0;
    let (_, a) = chine(&Solidcore, &body, 0, &ChineSpec { girth: Girth::V, ..spec() }).unwrap();
    let (_, b) = build(&spec()).unwrap();
    assert_eq!(a.faces, b.faces);
    assert!((a.max_deviation - b.max_deviation).abs() < 1e-9);
}
