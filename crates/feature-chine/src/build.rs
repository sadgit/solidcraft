//! The chine built ([`chine`]): from a face's control net and a [`ChineSpec`], the untrimmed
//! faces of the result and what they measure ([`ChineReport`]).
//!
//! The face is taken with the girth along u and the run along v (a face whose girth is v is
//! turned first, and its faces turned back at the end).
//!
//! 1. **The chine's rows.** The rows `k` and `k + 1` are the two whose Greville abscissae bracket
//!    the chine's girth parameter: the nearly coincident pair of a hand-made chine. The face
//!    between the knots `u_a = U[k + 1]` and `u_b = U[k + p + 1]` is the chine zone: below `u_a`
//!    the face depends on rows up to `k` only (the bottom), above `u_b` on rows from `k + 1` only
//!    (the topside).
//! 2. **The virtual sharp.** In each column of the net, the line through rows `k − 1` and `k` and
//!    the line through rows `k + 2` and `k + 1` (the tangent lines the rows beside the chine give)
//!    meet, or pass closest, at the corner `V`. The corners' row is the chine's sharp edge.
//! 3. **Stations.** A position along the axis is where the chine line (the face at the girth
//!    parameter) crosses it. The ends of the sharp range, the matched section and the end of its
//!    blend are inserted once as knots along the run, so no column's basis function straddles
//!    one without the net saying so.
//! 4. **The laws, column by column.** A column whose basis function reaches into the sharp range
//!    has no setback; the others take the setback law at their corner's position. A column that
//!    reaches the made side of a matched section has weight 0, one that reaches past the end of
//!    its blend weight 1, the others the smootherstep at their corner. Because a single knot sits
//!    at each station, the setback and the weight leave their stations with their first `q − 1`
//!    derivatives 0 (`q` the run's degree): the fade starts smoothly, and the result meets the
//!    made section in position and tangent exactly.
//! 5. **The band edges.** The bottom ends at `E1 = V − d·t1`, the topside starts at
//!    `E2 = V − d·t2` (`t1`, `t2` the tangent lines' directions into the corner); past a matched
//!    section they blend from the face's own edges at `u_a` and `u_b` by the weight, control point
//!    by control point. Where the setback is 0 and the weight 1, both edges are the corner row
//!    itself, bit for bit, so the bottom and the topside meet on one edge.
//! 6. **The faces.** The face is split at `u_a` and `u_b` into bottom, blend and topside, each
//!    keeping the face's own knots. Each is fitted by least squares to its target sections (the
//!    bottom and topside stretched to their new edges, the blend a quadratic between the edges
//!    through the corner, every target blended with the face by the weight), holding its edge rows
//!    and every column of the made side, through the kernel. Each band is then split at the
//!    stations: a blend piece is kept where its edges differ, and it collapses to the corner at a
//!    station where they start to coincide.
//! 7. **Checks.** A face whose normal turns against its reference (the face's own for the bottom
//!    and topside, the two edge normals' sum for the blend) folds: refused. The report measures
//!    the largest distance from the face, the gaps on every shared edge, the crease angle along
//!    the sharp edge, the kink between the blend and its neighbours, and the error at a matched
//!    section.

use solidcraft_kernel_api::nets::{MAX_NET_POINTS, NetDirection, NetFit, SplineNet};
use solidcraft_kernel_api::{ControlNets, NetRefused};
use solidcraft_math::Vec3;
use solidcraft_math::prelude::*;

use crate::law::{Fade, MatchBlend, smootherstep};
use crate::spec::{ChineError, ChineSpec, Girth};

/// The tolerance the result's faces are sewn at, in model units: they share their edges bit for
/// bit, so this only has to be above rounding.
pub const SEW_TOLERANCE: f64 = 1e-6;

/// Samples per knot span each way, for the fits, the checks and the report.
const SAMPLES_PER_SPAN: usize = 4;

/// Samples per knot span of the chine line, for finding stations.
const STATION_TABLE_PER_SPAN: usize = 8;

/// Bisection steps for a station.
const STATION_STEPS: usize = 80;

/// What a built chine measures.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ChineReport {
    /// The faces of the result.
    pub faces: usize,
    /// The result's edges left open (its outline).
    pub open_edges: usize,
    /// The largest distance of the result from the original face, at the samples.
    pub max_deviation: f64,
    /// The largest gap between two faces along an edge they share.
    pub joint_gap: f64,
    /// The smallest and largest angle between the faces' normals across the sharp edge, in
    /// degrees; `None` when no stretch of the chine is sharp.
    pub crease_angle: Option<[f64; 2]>,
    /// The largest angle between the blend's normal and its neighbours' along their shared
    /// edges, in degrees (0 for a blend tangent to both).
    pub blend_kink: f64,
    /// The largest distance at the matched section between the result and the original face;
    /// `None` without a matched section.
    pub match_error: Option<f64>,
    /// The largest angle between their normals there, in degrees.
    pub match_angle: Option<f64>,
    /// The largest distance between the two tangent lines where they pass closest (0 where they
    /// meet).
    pub corner_skew: f64,
}

fn kernel(e: NetRefused) -> ChineError {
    ChineError::Kernel(e)
}

fn v3(p: [f64; 3]) -> Vec3 {
    Vec3::from(p)
}

fn a3(v: Vec3) -> [f64; 3] {
    v.into()
}

/// `n` with u and v swapped.
fn transpose(n: &SplineNet) -> SplineNet {
    let [rows, cols] = n.count;
    let mut points = Vec::new();
    for j in 0..cols {
        for i in 0..rows {
            points.push(n.point(i, j).unwrap_or([0.0; 3]));
        }
    }
    let [ku, kv] = &n.knots;
    SplineNet { degree: [n.degree[1], n.degree[0]], count: [cols, rows], knots: [kv.clone(), ku.clone()], points }
}

/// `n` with the point of u index `i`, v index `j` set to `p` (nothing past the net).
fn set(n: &mut SplineNet, i: usize, j: usize, p: [f64; 3]) {
    let cols = n.count[1];
    if let Some(slot) = i.checked_mul(cols).and_then(|r| r.checked_add(j)).and_then(|k| n.points.get_mut(k)) {
        *slot = p;
    }
}

/// `per` even steps in each knot span of `knots` within `[knots[degree], knots[count]]`, and the
/// end.
fn span_samples(knots: &[f64], degree: usize, count: usize, per: usize) -> Vec<f64> {
    let (Some(&lo), Some(&hi)) = (knots.get(degree), knots.get(count)) else { return Vec::new() };
    let mut breaks: Vec<f64> = knots.iter().copied().filter(|t| *t >= lo && *t <= hi).collect();
    breaks.dedup();
    let mut out = Vec::new();
    for w in breaks.windows(2) {
        if let [a, b] = *w {
            for s in 0..per {
                out.push(a + (b - a) * s as f64 / per as f64);
            }
        }
    }
    out.push(hi);
    out
}

/// The parameter interval `[min, max]` of two values.
fn sorted(a: f64, b: f64) -> [f64; 2] {
    if a <= b { [a, b] } else { [b, a] }
}

/// Whether the open intervals `iv` and `(s.0, s.1)` meet.
fn overlaps(iv: [f64; 2], s: (f64, f64)) -> bool {
    s.0 < iv[1] && s.1 > iv[0]
}

/// The angle between two vectors in degrees; `None` when either has no direction.
fn angle(a: Vec3, b: Vec3) -> Option<f64> {
    let (la, lb) = (a.len(), b.len());
    if !(la > 1e-300 && lb > 1e-300) {
        return None;
    }
    Some((a.dot(b) / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees())
}

/// A column of the net with what the chine does in it.
#[derive(Clone, Copy, Debug)]
struct Column {
    corner: Vec3,
    t1: Vec3,
    t2: Vec3,
    setback: f64,
    weight: f64,
}

impl Column {
    /// The bottom's and topside's ideal edge points `E1`, `E2`: the corner itself, bit for bit,
    /// with no setback.
    fn edges(&self) -> (Vec3, Vec3) {
        if self.setback == 0.0 { (self.corner, self.corner) } else { (self.corner - self.t1 * self.setback, self.corner - self.t2 * self.setback) }
    }

    /// Whether the blend has no width in this column: no setback and the whole new shape.
    fn absent(&self) -> bool {
        self.setback == 0.0 && self.weight == 1.0
    }
}

/// `w` of the way from `from` to `to`, exactly `from` at 0 and `to` at 1.
fn mix(from: Vec3, to: Vec3, w: f64) -> Vec3 {
    if w == 0.0 {
        from
    } else if w == 1.0 {
        to
    } else {
        from + (to - from) * w
    }
}

/// Which band of the result a face is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Band {
    Bottom,
    Blend,
    Top,
}

impl Band {
    const fn name(self) -> &'static str {
        match self {
            Band::Bottom => "bottom",
            Band::Blend => "blend",
            Band::Top => "topside",
        }
    }
}

/// A face of the result: its net, its band and the stretch of the run it covers.
struct Face {
    net: SplineNet,
    band: Band,
    run: [f64; 2],
}

/// The curve of control points `row` along the run, as a net of two equal rows (degree 1
/// across), to evaluate at u = 0.
fn curve_net(row: &[Vec3], degree: usize, knots: &[f64]) -> SplineNet {
    let mut points: Vec<[f64; 3]> = row.iter().map(|&p| a3(p)).collect();
    points.extend(row.iter().map(|&p| a3(p)));
    SplineNet { degree: [1, degree], count: [2, row.len()], knots: [vec![0.0, 0.0, 1.0, 1.0], knots.to_vec()], points }
}

/// The points of `curve` (a [`curve_net`]) at each `v`.
fn curve_at<K: ControlNets>(k: &K, curve: &SplineNet, v: &[f64]) -> Result<Vec<Vec3>, ChineError> {
    let at: Vec<[f64; 2]> = v.iter().map(|&t| [0.0, t]).collect();
    Ok(k.net_eval(curve, &at).map_err(kernel)?.into_iter().map(|d| v3(d[0])).collect())
}

/// `net` at every `(u, v)` of `pu × pv`, row by row of `pu`: the points and the normals.
fn grid<K: ControlNets>(k: &K, net: &SplineNet, pu: &[f64], pv: &[f64]) -> Result<(Vec<Vec<Vec3>>, Vec<Vec<Vec3>>), ChineError> {
    let at: Vec<[f64; 2]> = pu.iter().flat_map(|&u| pv.iter().map(move |&v| [u, v])).collect();
    let d = k.net_eval(net, &at).map_err(kernel)?;
    let mut points = Vec::new();
    let mut normals = Vec::new();
    for row in d.chunks(pv.len().max(1)) {
        points.push(row.iter().map(|x| v3(x[0])).collect());
        normals.push(row.iter().map(|x| v3(x[1]).cross(v3(x[2]))).collect());
    }
    Ok((points, normals))
}

/// The points and normals of `net` along the line `u = u0` at each `v`.
fn along<K: ControlNets>(k: &K, net: &SplineNet, u0: f64, pv: &[f64]) -> Result<(Vec<Vec3>, Vec<Vec3>), ChineError> {
    let (mut p, mut n) = grid(k, net, &[u0], pv)?;
    Ok((p.pop().unwrap_or_default(), n.pop().unwrap_or_default()))
}

/// The chine `spec` asks of face `face` of `body`: a surface body of untrimmed faces that share
/// their edges exactly, and what it measures.
///
/// # Errors
/// [`ChineError`]: a spec or range that is wrong, a face that is not a polynomial, untrimmed,
/// clamped B-spline face, a chine too near the face's edge, a chine line that turns back along the
/// axis, rows that make no corner, a face of the result that would fold, the kernel's refusal of a
/// surface operation.
pub fn chine<K: ControlNets>(k: &K, body: &K::Form, face: usize, spec: &ChineSpec) -> Result<(K::Form, ChineReport), ChineError> {
    spec.check()?;
    let read = k.face_net(body, face, MAX_NET_POINTS).map_err(ChineError::Face)?;
    if let Err(r) = &read.editable {
        return Err(ChineError::Face(r.clone()));
    }
    let original = read.spline().ok_or(ChineError::Rational)?;
    let f0 = match spec.girth {
        Girth::U => original,
        Girth::V => transpose(&original),
    };
    let [p, q] = f0.degree;
    let [n, _] = f0.count;
    if q < 2 {
        return Err(ChineError::RunDegree(q));
    }
    let dom = f0.domain().ok_or(ChineError::Kernel(NetRefused::BadNet))?;
    let [[u_lo, u_hi], [v0, v1]] = dom;
    if !(spec.at > u_lo && spec.at < u_hi) {
        return Err(ChineError::Spec(format!("the chine's girth parameter {} is outside the face's {u_lo}..{u_hi}", spec.at)));
    }

    // 1. The chine's rows and zone.
    let uk = &f0.knots[0];
    let greville = |i: usize| -> f64 { (1..=p).map(|t| uk.get(i + t).copied().unwrap_or(f64::NAN)).sum::<f64>() / p as f64 };
    let row = (0..n).rev().find(|&i| greville(i) <= spec.at).ok_or(ChineError::NearEdge(spec.at))?;
    if row < 1 || row + 2 >= n {
        return Err(ChineError::NearEdge(spec.at));
    }
    let (Some(&u_a), Some(&u_b)) = (uk.get(row + 1), uk.get(row + p + 1)) else { return Err(ChineError::NearEdge(spec.at)) };
    if !(u_lo < u_a && u_a < u_b && u_b < u_hi) {
        return Err(ChineError::NearEdge(spec.at));
    }

    // 3. The chine line and the stations on it.
    let axis = spec.axis.index();
    let table_v = span_samples(&f0.knots[1], q, f0.count[1], STATION_TABLE_PER_SPAN);
    let line = k.net_eval(&f0, &table_v.iter().map(|&v| [spec.at, v]).collect::<Vec<_>>()).map_err(kernel)?;
    let table_s: Vec<f64> = line.iter().map(|d| d[0].get(axis).copied().unwrap_or(f64::NAN)).collect();
    let (Some(&s_first), Some(&s_last)) = (table_s.first(), table_s.last()) else { return Err(ChineError::Kernel(NetRefused::BadNet)) };
    let rising = s_last > s_first;
    let steady = table_s.windows(2).all(|w| matches!(*w, [a, b] if if rising { b > a } else { b < a }));
    if !steady {
        return Err(ChineError::RunTurns(spec.axis.name()));
    }
    let (s_lo, s_hi) = if rising { (s_first, s_last) } else { (s_last, s_first) };
    let (end_lo, end_hi) = if rising { (v0, v1) } else { (v1, v0) };
    let snap_eps = 1e-9 * (v1 - v0);
    let snap = |v: f64| f0.knots[1].iter().copied().find(|t| (t - v).abs() <= snap_eps).unwrap_or(v);
    let station = |x: f64| -> Result<f64, ChineError> {
        if x <= s_lo {
            return Ok(end_lo);
        }
        if x >= s_hi {
            return Ok(end_hi);
        }
        let i = table_s.windows(2).position(|w| matches!(*w, [a, b] if (a - x) * (b - x) <= 0.0)).ok_or(ChineError::RunTurns(spec.axis.name()))?;
        let (Some(&va), Some(&vb), Some(&sa)) = (table_v.get(i), table_v.get(i + 1), table_s.get(i)) else {
            return Err(ChineError::RunTurns(spec.axis.name()));
        };
        let (mut lo, mut hi, below) = (va, vb, sa < x);
        for _ in 0..STATION_STEPS {
            let mid = 0.5 * (lo + hi);
            let s = k.net_eval(&f0, &[[spec.at, mid]]).map_err(kernel)?.first().and_then(|d| d[0].get(axis).copied()).unwrap_or(f64::NAN);
            if !s.is_finite() {
                return Err(ChineError::Kernel(NetRefused::BadNet));
            }
            if (s < x) == below {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Ok(snap(0.5 * (lo + hi)))
    };
    let run_text = format!("{s_lo:.3} to {s_hi:.3} along {}", spec.axis.name());
    let a = spec.sharp_from.unwrap_or(s_lo).max(s_lo);
    let b = spec.sharp_to.unwrap_or(s_hi).min(s_hi);
    if a >= b {
        return Err(ChineError::Spec(format!("the sharp range must overlap the chine's run, which goes from {run_text}")));
    }
    let sharp_v = sorted(station(a)?, station(b)?);
    let mut breaks = Vec::new();
    if a > s_lo {
        breaks.push(station(a)?);
    }
    if b < s_hi {
        breaks.push(station(b)?);
    }
    let fade = Fade { sharp: [a, b], run: [s_lo, s_hi], end: spec.setback, law: spec.law };
    // (blend, made side, past the blend, the section) in run parameters
    let matching = match spec.matching {
        None => None,
        Some(m) => {
            let far = m.at + m.length;
            if !(m.at > s_lo && m.at < s_hi && far >= s_lo && far <= s_hi) {
                return Err(ChineError::Spec(format!("the matched section and its blend must lie on the chine's run, which goes from {run_text}")));
            }
            let (vm, vm2) = (station(m.at)?, station(far)?);
            breaks.push(vm);
            if far > s_lo && far < s_hi {
                breaks.push(vm2);
            }
            let (made_end, past_end) = if m.length > 0.0 { (end_lo, end_hi) } else { (end_hi, end_lo) };
            Some((MatchBlend { at: m.at, length: m.length }, sorted(vm, made_end), sorted(vm2, past_end), vm))
        }
    };
    breaks.sort_by(f64::total_cmp);
    breaks.dedup();
    let fresh: Vec<f64> = breaks.iter().copied().filter(|b| !f0.knots[1].contains(b)).collect();
    let fs = if fresh.is_empty() { f0.clone() } else { k.net_refine(&f0, NetDirection::V, &fresh).map_err(kernel)? };

    // 2, 4. Each column's corner, setback and weight.
    let wk = &fs.knots[1];
    let cols = fs.count[1];
    let support = |j: usize| -> (f64, f64) { (wk.get(j).copied().unwrap_or(f64::NAN), wk.get(j + q + 1).copied().unwrap_or(f64::NAN)) };
    let mut columns = Vec::new();
    let mut corner_skew = 0.0_f64;
    for j in 0..cols {
        let at = |r: usize| fs.point(r, j).map(v3).ok_or(ChineError::Kernel(NetRefused::BadNet));
        let (qa, qb, qc, qd) = (at(row - 1)?, at(row)?, at(row + 1)?, at(row + 2)?);
        let (d1, d2, w0) = (qb - qa, qc - qd, qa - qd);
        let (aa, bb, cc, dd, ee) = (d1.dot(d1), d1.dot(d2), d2.dot(d2), d1.dot(w0), d2.dot(w0));
        let den = aa * cc - bb * bb;
        if !(den > 1e-12 * aa * cc) {
            return Err(ChineError::NoCorner(j));
        }
        let (al, be) = ((bb * ee - cc * dd) / den, (aa * ee - bb * dd) / den);
        if !(al > 0.0 && be > 0.0 && al.is_finite() && be.is_finite()) {
            return Err(ChineError::NoCorner(j));
        }
        let (p1, p2) = (qa + d1 * al, qd + d2 * be);
        corner_skew = corner_skew.max(p1.dist(p2));
        let corner = (p1 + p2) * 0.5;
        let (Some(t1), Some(t2)) = (d1.normalized(), d2.normalized()) else { return Err(ChineError::NoCorner(j)) };
        let s_j = a3(corner).get(axis).copied().unwrap_or(f64::NAN);
        let sup = support(j);
        let setback = if spec.setback == 0.0 || overlaps(sharp_v, sup) { 0.0 } else { fade.setback(s_j) };
        let weight = match &matching {
            None => 1.0,
            Some((blend, made, past, _)) => {
                if overlaps(*made, sup) {
                    0.0
                } else if overlaps(*past, sup) {
                    1.0
                } else {
                    blend.weight(s_j)
                }
            }
        };
        columns.push(Column { corner, t1, t2, setback, weight });
    }

    // 5, 6. The bands, their edges and their fits.
    let (bottom0, rest) = k.net_split(&fs, NetDirection::U, u_a).map_err(kernel)?;
    let (blend0, top0) = k.net_split(&rest, NetDirection::U, u_b).map_err(kernel)?;
    let (nb, nm) = (bottom0.count[0], blend0.count[0]);
    let mut ea = Vec::new();
    let mut eb = Vec::new();
    let mut fa = Vec::new();
    let mut fb = Vec::new();
    for (j, c) in columns.iter().enumerate() {
        let a_own = bottom0.point(nb - 1, j).map(v3).ok_or(ChineError::Kernel(NetRefused::BadNet))?;
        let b_own = top0.point(0, j).map(v3).ok_or(ChineError::Kernel(NetRefused::BadNet))?;
        let (e1, e2) = c.edges();
        ea.push(mix(a_own, e1, c.weight));
        eb.push(mix(b_own, e2, c.weight));
        fa.push(a_own);
        fb.push(b_own);
    }
    let made: Vec<bool> = columns.iter().map(|c| c.weight == 0.0).collect();
    let absent: Vec<bool> = columns.iter().map(Column::absent).collect();
    let mut bottom_guide = bottom0.clone();
    let mut top_guide = top0.clone();
    let mut blend_guide = blend0.clone();
    for j in 0..cols {
        let (Some(&ej), Some(&fj)) = (ea.get(j), eb.get(j)) else { continue };
        set(&mut bottom_guide, nb - 1, j, a3(ej));
        set(&mut top_guide, 0, j, a3(fj));
        set(&mut blend_guide, 0, j, a3(ej));
        set(&mut blend_guide, nm - 1, j, a3(fj));
        if absent.get(j).copied().unwrap_or(false) {
            for i in 1..nm.saturating_sub(1) {
                set(&mut blend_guide, i, j, a3(ej));
            }
        }
    }
    let pv = span_samples(wk, q, cols, SAMPLES_PER_SPAN);
    let curve = |row: &[Vec3]| curve_at(k, &curve_net(row, q, wk), &pv);
    let (ea_v, eb_v, fa_v, fb_v) = (curve(&ea)?, curve(&eb)?, curve(&fa)?, curve(&fb)?);
    let e1: Vec<Vec3> = columns.iter().map(|c| c.edges().0).collect();
    let e2: Vec<Vec3> = columns.iter().map(|c| c.edges().1).collect();
    let corners: Vec<Vec3> = columns.iter().map(|c| c.corner).collect();
    let weights: Vec<Vec3> = columns.iter().map(|c| Vec3::new(c.weight, 0.0, 0.0)).collect();
    let (e1_v, e2_v, v_v, w_v) = (curve(&e1)?, curve(&e2)?, curve(&corners)?, curve(&weights)?);
    let pick = |c: &[Vec3], b: usize| c.get(b).copied().unwrap_or(Vec3::ZERO);
    let (u_c, u_d) = ((u_a - 2.0 * (u_b - u_a)).max(u_lo), (u_b + 2.0 * (u_b - u_a)).min(u_hi));
    let fit = |guide: &SplineNet, band: Band| -> Result<SplineNet, ChineError> {
        let rows = guide.count[0];
        let pu = span_samples(&guide.knots[0], p, rows, SAMPLES_PER_SPAN);
        let (f, _) = grid(k, &fs, &pu, &pv)?;
        let mut samples = Vec::new();
        for (a, &u) in pu.iter().enumerate() {
            let mut line = Vec::new();
            for (b, _) in pv.iter().enumerate() {
                let here = f.get(a).and_then(|r| r.get(b)).copied().unwrap_or(Vec3::ZERO);
                let target = match band {
                    Band::Bottom => here + (pick(&ea_v, b) - pick(&fa_v, b)) * smootherstep((u - u_c) / (u_a - u_c)),
                    Band::Top => here + (pick(&eb_v, b) - pick(&fb_v, b)) * smootherstep((u_d - u) / (u_d - u_b)),
                    Band::Blend => {
                        let t = (u - u_a) / (u_b - u_a);
                        let bez = pick(&e1_v, b) * ((1.0 - t) * (1.0 - t)) + pick(&v_v, b) * (2.0 * t * (1.0 - t)) + pick(&e2_v, b) * (t * t);
                        here + (bez - here) * pick(&w_v, b).x
                    }
                };
                line.push(a3(target));
            }
            samples.push(line);
        }
        let mut held_rows = vec![false; rows];
        if let Some(h) = held_rows.first_mut() {
            *h = true;
        }
        if let Some(h) = held_rows.last_mut() {
            *h = true;
        }
        let held_cols: Vec<bool> =
            (0..cols).map(|j| made.get(j).copied().unwrap_or(false) || (band == Band::Blend && absent.get(j).copied().unwrap_or(false))).collect();
        k.net_fit(guide, &NetFit { samples: &samples, params: [&pu, &pv], held: [&held_rows, &held_cols] }).map_err(kernel)
    };
    let bottom = fit(&bottom_guide, Band::Bottom)?;
    let top = fit(&top_guide, Band::Top)?;
    let blend = fit(&blend_guide, Band::Blend)?;

    // The pieces between stations; a blend piece only where its edges differ.
    let mut bounds = vec![v0];
    bounds.extend(breaks.iter().copied());
    bounds.push(v1);
    let pieces = |net: &SplineNet| -> Result<Vec<SplineNet>, ChineError> {
        let mut out = Vec::new();
        let mut rest = net.clone();
        for &b in &breaks {
            let (l, r) = k.net_split(&rest, NetDirection::V, b).map_err(kernel)?;
            out.push(l);
            rest = r;
        }
        out.push(rest);
        Ok(out)
    };
    let (bottoms, tops, blends) = (pieces(&bottom)?, pieces(&top)?, pieces(&blend)?);
    let mut faces = Vec::new();
    for (s, w) in bounds.windows(2).enumerate() {
        let [lo, hi] = [w.first().copied().unwrap_or(v0), w.get(1).copied().unwrap_or(v1)];
        let present = (0..cols).any(|j| !absent.get(j).copied().unwrap_or(true) && overlaps([lo, hi], support(j)));
        if present {
            // every knot span of the piece keeps a column with width: the blend vanishes only at
            // the piece's ends
            for r in 0..wk.len().saturating_sub(1) {
                let (Some(&ta), Some(&tb)) = (wk.get(r), wk.get(r + 1)) else { continue };
                if ta < tb && ta >= lo && tb <= hi {
                    let wide = (r.saturating_sub(q)..=r).any(|j| j < cols && !absent.get(j).copied().unwrap_or(true));
                    if !wide {
                        return Err(ChineError::MatchTooShort);
                    }
                }
            }
        }
        let piece = |list: &[SplineNet]| list.get(s).cloned().ok_or(ChineError::Kernel(NetRefused::BadNet));
        faces.push(Face { net: piece(&bottoms)?, band: Band::Bottom, run: [lo, hi] });
        if present {
            faces.push(Face { net: piece(&blends)?, band: Band::Blend, run: [lo, hi] });
        }
        faces.push(Face { net: piece(&tops)?, band: Band::Top, run: [lo, hi] });
    }

    // 7. Checks and the report.
    let mut report = ChineReport { corner_skew, ..ChineReport::default() };
    let mut crease: Option<[f64; 2]> = None;
    for (idx, f) in faces.iter().enumerate() {
        let [rows, fcols] = f.net.count;
        let pu = span_samples(&f.net.knots[0], p, rows, SAMPLES_PER_SPAN);
        let fpv = span_samples(&f.net.knots[1], q, fcols, SAMPLES_PER_SPAN);
        let (pts, nrm) = grid(k, &f.net, &pu, &fpv)?;
        let reference = match f.band {
            Band::Blend => {
                let low = faces.get(idx.wrapping_sub(1)).filter(|g| g.band == Band::Bottom && g.run == f.run);
                let high = faces.get(idx + 1).filter(|g| g.band == Band::Top && g.run == f.run);
                let (Some(low), Some(high)) = (low, high) else { return Err(ChineError::Kernel(NetRefused::BadNet)) };
                let (_, n1) = along(k, &low.net, u_a, &fpv)?;
                let (_, n2) = along(k, &high.net, u_b, &fpv)?;
                let sum: Vec<Vec3> =
                    n1.iter().zip(&n2).map(|(&x, &y)| x.normalized().unwrap_or(Vec3::ZERO) + y.normalized().unwrap_or(Vec3::ZERO)).collect();
                pu.iter().map(|_| sum.clone()).collect::<Vec<_>>()
            }
            _ => grid(k, &fs, &pu, &fpv)?.1,
        };
        // Where the blend is narrower than the sewing tolerance (at the junction it collapses to
        // the corner exactly, #13771) its normal says nothing: it is not checked there.
        let narrow: Vec<bool> = match (f.band, pts.first(), pts.last()) {
            (Band::Blend, Some(first), Some(last)) => first.iter().zip(last).map(|(x, y)| x.dist(*y) < SEW_TOLERANCE).collect(),
            _ => Vec::new(),
        };
        let mut flat = Vec::new();
        for (a, (prow, nrow)) in pts.iter().zip(&nrm).enumerate() {
            for (b, (&pt, &nv)) in prow.iter().zip(nrow).enumerate() {
                flat.push(a3(pt));
                if narrow.get(b).copied().unwrap_or(false) {
                    continue;
                }
                let r = reference.get(a).and_then(|x| x.get(b)).copied().unwrap_or(Vec3::ZERO);
                let (ln, lr) = (nv.len(), r.len());
                if ln > 1e-12 * lr.max(1e-300) && lr > 0.0 && nv.dot(r) < 0.0 {
                    return Err(ChineError::Fold { face: f.band.name(), at: a3(pt) });
                }
            }
        }
        let d = k.net_distances(&fs, &flat).map_err(kernel)?;
        report.max_deviation = d.into_iter().fold(report.max_deviation, f64::max);
        // the edges the face shares with its neighbour across the girth
        let next = faces.get(idx + 1).filter(|g| g.run == f.run);
        if let Some(g) = next {
            let (u_here, u_there) = match (f.band, g.band) {
                (Band::Bottom, Band::Top) => (u_a, u_b),
                (Band::Bottom, Band::Blend) => (u_a, u_a),
                _ => (u_b, u_b),
            };
            let (p1, n1) = along(k, &f.net, u_here, &fpv)?;
            let (p2, n2) = along(k, &g.net, u_there, &fpv)?;
            for ((a1, b1), (a2, b2)) in p1.iter().zip(&n1).zip(p2.iter().zip(&n2)) {
                report.joint_gap = report.joint_gap.max(a1.dist(*a2));
                if let Some(ang) = angle(*b1, *b2) {
                    if (f.band, g.band) == (Band::Bottom, Band::Top) {
                        crease = Some(crease.map_or([ang, ang], |[lo, hi]| [lo.min(ang), hi.max(ang)]));
                    } else {
                        report.blend_kink = report.blend_kink.max(ang);
                    }
                }
            }
        }
        // the edge it shares with the next piece of its band along the run
        if let Some(g) = faces.iter().find(|g| g.band == f.band && g.run[0] == f.run[1]) {
            let (p1, _) = grid(k, &f.net, &pu, &[f.run[1]])?;
            let (p2, _) = grid(k, &g.net, &pu, &[f.run[1]])?;
            for (r1, r2) in p1.iter().zip(&p2) {
                for (a1, a2) in r1.iter().zip(r2) {
                    report.joint_gap = report.joint_gap.max(a1.dist(*a2));
                }
            }
        }
    }
    report.crease_angle = crease;
    if let Some((_, _, _, vm)) = matching {
        let mut err = 0.0_f64;
        let mut ang = 0.0_f64;
        for f in faces.iter().filter(|f| f.run[0] == vm || f.run[1] == vm) {
            let pu = span_samples(&f.net.knots[0], p, f.net.count[0], SAMPLES_PER_SPAN);
            let (got, gn) = grid(k, &f.net, &pu, &[vm])?;
            let (want, wn) = grid(k, &fs, &pu, &[vm])?;
            for ((g, w), (a, b)) in got.iter().flatten().zip(want.iter().flatten()).zip(gn.iter().flatten().zip(wn.iter().flatten())) {
                err = err.max(g.dist(*w));
                if let Some(x) = angle(*a, *b) {
                    ang = ang.max(x);
                }
            }
        }
        report.match_error = Some(err);
        report.match_angle = Some(ang);
    }

    let nets: Vec<SplineNet> = faces
        .iter()
        .map(|f| match spec.girth {
            Girth::U => f.net.clone(),
            Girth::V => transpose(&f.net),
        })
        .collect();
    let (made_body, open) = k.sheet_of_nets(&nets, SEW_TOLERANCE).map_err(kernel)?;
    report.faces = nets.len();
    report.open_edges = open;
    Ok((made_body, report))
}
