//! A face's control net, read for a client to show ([`ControlNets::face_net`]): the control points
//! of the B-spline surface a face lies on, their weights, the knots and degrees that place the
//! surface on them, which points are one point (a closed surface's seam, a pole), whether the face
//! is trimmed on its surface, and whether an edit of the net would take it. General to any kernel
//! that holds B-spline surfaces; what is drawn of it is the application's.
//!
//! The net is `count[0]` points along u by `count[1]` along v. `points[i * count[1] + j]` is the
//! point of the i-th u index and the j-th v index: row `i` holds the points of u index `i`.

use crate::Backend;

/// The most control points [`ControlNets::face_net`] reads of one face: a net larger than this is
/// refused ([`NetRefused::TooLarge`]) rather than sent to a client to draw.
pub const MAX_NET_POINTS: usize = 1 << 16;

/// The control net of the B-spline surface a face lies on ([`ControlNets::face_net`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FaceNet {
    /// Whether the surface is rational: then `weights` holds each point's weight.
    pub rational: bool,
    /// Whether the face is less than its surface's whole natural box. The net is the whole
    /// surface's all the same.
    pub trimmed: bool,
    /// Whether the face's normal in its shell is its surface's natural normal (`∂S/∂u × ∂S/∂v`);
    /// `None` for a face no shell uses.
    pub same_sense: Option<bool>,
    /// The degrees along u and v.
    pub degree: [usize; 2],
    /// The number of control points along u and v.
    pub count: [usize; 2],
    /// The knot vectors along u and v, each `count + degree + 1` long.
    pub knots: [Vec<f64>; 2],
    /// Whether each knot vector is clamped (its first and last `degree + 1` knots each one value).
    pub clamped: [bool; 2],
    /// Whether each knot vector is periodic (unclamped, its knots one period apart at both ends).
    pub periodic: [bool; 2],
    /// The surface's natural parameter box, `[[u0, u1], [v0, v1]]`.
    pub domain: [[f64; 2]; 2],
    /// The control points, Euclidean, row by row (u index major), in the body's frame.
    pub points: Vec<[f64; 3]>,
    /// Each point's weight, in the order of `points`, for a rational surface; `None` otherwise.
    pub weights: Option<Vec<f64>>,
    /// The groups of points that are one point, each `[u index, v index]`: a closed surface's
    /// seam twins, a pole's row. A point in no group stands alone.
    pub ties: Vec<Vec<[usize; 2]>>,
    /// `Ok` when a control-net edit takes this face as it is; else why it does not
    /// ([`NetRefused::Trimmed`], [`NetRefused::Periodic`], [`NetRefused::Unclamped`]).
    pub editable: Result<(), NetRefused>,
}

impl FaceNet {
    /// The point of u index `i` and v index `j`; `None` past the net.
    pub fn point(&self, i: usize, j: usize) -> Option<[f64; 3]> {
        let [rows, cols] = self.count;
        if i >= rows || j >= cols {
            return None;
        }
        i.checked_mul(cols).and_then(|row| row.checked_add(j)).and_then(|n| self.points.get(n)).copied()
    }
}

/// Why a kernel does not read a face's control net, or why an edit of it would not take the face
/// ([`FaceNet::editable`]).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NetRefused {
    /// The body has no face of that index.
    #[error("the body has no face {face} (it has {faces})")]
    NoFace {
        /// The face asked for.
        face: usize,
        /// How many faces the body has.
        faces: usize,
    },
    /// The face is not on a B-spline surface of its own: a plane, an analytic surface, a blend or
    /// a sweep by its definition. `kind` names the surface (`plane`, `cylinder`, `blend`, ...).
    #[error("the face is a {kind} surface, not a B-spline surface, so it has no control net")]
    NotSpline {
        /// The kind of surface the face is on.
        kind: &'static str,
    },
    /// The face is trimmed on its surface: its net reads, but an edit of it takes untrimmed faces
    /// only.
    #[error("the face is trimmed on its surface")]
    Trimmed,
    /// The surface's knots are periodic (unclamped, wrapping round): its net reads, but an edit of
    /// it takes clamped nets only.
    #[error("the surface's knots are periodic")]
    Periodic,
    /// The surface's knots are not clamped at both ends, so the net's outer lines are not the
    /// surface's boundary curves: its net reads, but an edit of it takes clamped nets only.
    #[error("the surface's knots are not clamped")]
    Unclamped,
    /// The net has more control points than a client is sent.
    #[error("the control net has {count} control points, more than the {max} shown")]
    TooLarge {
        /// The net's control points.
        count: usize,
        /// The most that are read.
        max: usize,
    },
    /// The body has no exact faces (a mesh body).
    #[error("the body has no exact faces")]
    NoRecord,
    /// The surface's knots or points are not a surface the kernel reads.
    #[error("the face's surface could not be read")]
    Unreadable,
    /// A net handed to the kernel ([`SplineNet`]) whose numbers do not describe a surface: counts,
    /// knots or points that do not fit, a number not finite, a parameter outside its range.
    #[error("the control net's numbers do not describe a surface")]
    BadNet,
    /// The kernel refused a net operation, in its words.
    #[error("the kernel refused the control net: {0}")]
    Kernel(String),
}

impl NetRefused {
    /// The refusal's stable code, for a reply a client reads (`not_spline`, `trimmed`, ...).
    pub const fn code(&self) -> &'static str {
        match self {
            NetRefused::NoFace { .. } => "no_face",
            NetRefused::NotSpline { .. } => "not_spline",
            NetRefused::Trimmed => "trimmed",
            NetRefused::Periodic => "periodic",
            NetRefused::Unclamped => "unclamped",
            NetRefused::TooLarge { .. } => "too_large",
            NetRefused::NoRecord => "no_record",
            NetRefused::Unreadable => "unreadable",
            NetRefused::BadNet => "bad_net",
            NetRefused::Kernel(_) => "kernel",
        }
    }
}

/// Two control points that nearly coincide ([`NetCheck::near`]).
#[derive(Clone, Debug, PartialEq)]
pub struct NearPair {
    /// The first point, `[u index, v index]` (the lower).
    pub a: [usize; 2],
    /// The second point.
    pub b: [usize; 2],
    /// How far apart they are.
    pub distance: f64,
    /// Their midpoint, in the body's frame.
    pub midpoint: [f64; 3],
    /// How far the surface moves at most when the two are joined at their midpoint (half their
    /// distance, for a polynomial surface); `None` for a rational surface.
    pub join_bound: Option<f64>,
}

/// Which way a crease run's gaps (slips left out) go along it ([`GapLaw`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapTrend {
    /// No step that counts: an even crease.
    Steady,
    /// Never shrinking: the crease softens along the run.
    Rising,
    /// Never growing: the crease sharpens along the run.
    Falling,
    /// Shrinking and growing again: the crease comes and goes.
    Turning,
}

/// The monotonic law a crease run's gaps keep, slips left out (no fitted curve: a hard stretch
/// and then any smooth fade is a design).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapLaw {
    pub trend: GapTrend,
    /// The first gap kept.
    pub start: f64,
    /// The last gap kept.
    pub end: f64,
    /// The first and last index along the run of the hard stretch (gaps about 0) at its start or
    /// end, if any.
    pub hard: Option<[usize; 2]>,
}

/// One gap of a crease run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunGap {
    /// The index along the run.
    pub index: usize,
    /// The distance along the run from its start.
    pub position: f64,
    /// The distance between the two lines' points there.
    pub gap: f64,
}

/// A gap off its run's law.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapOutlier {
    /// The index along the run.
    pub index: usize,
    /// The point of the two that is off its line's course, `[u index, v index]`.
    pub point: [usize; 2],
    pub gap: f64,
    /// The gap the law expects there (between its kept neighbours' gaps).
    pub law_gap: f64,
    /// `|gap - law_gap|`.
    pub off: f64,
    /// The part along the run of the gap's difference from its neighbours'.
    pub along: f64,
    /// The part across the run.
    pub across: f64,
    /// Whether the point slipped along the run rather than across it.
    pub along_run: bool,
}

/// Which index two neighbouring lines of a net differ in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetDirection {
    /// Two u indices: the run goes along v.
    U,
    /// Two v indices: the run goes along u.
    V,
}

/// A stretch where two neighbouring lines of the net nearly meet, but unevenly ([`NetCheck::creases`]).
#[derive(Clone, Debug, PartialEq)]
pub struct CreaseRun {
    pub direction: NetDirection,
    /// The two lines' indices, `[k, k + 1]`.
    pub lines: [usize; 2],
    /// The first and last index along the run.
    pub run: [usize; 2],
    pub gaps: Vec<RunGap>,
    /// The monotonic law of the gaps that are not outliers.
    pub law: GapLaw,
    pub outliers: Vec<GapOutlier>,
    /// How often the gaps (outliers left out) turn from shrinking to growing or back.
    pub turns: usize,
    /// The knot value a crease would take there.
    pub parameter: f64,
    /// The multiplicity of a sharp crease there (the degree that way).
    pub multiplicity: usize,
    /// The midpoint of the run's middle gap, in the body's frame.
    pub midpoint: [f64; 3],
}

/// A knot value removed from a knot vector, and how many times.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemovedKnot {
    pub value: f64,
    pub times: usize,
}

/// Why a net's knots were not checked for removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnotSkip {
    /// A rational surface: the kernel's certified bound takes polynomial surfaces only.
    Rational,
    /// A knot vector not clamped.
    Unclamped,
    /// The tolerance is not a positive number.
    Tolerance,
    /// The kernel's certified bound of the removal is past the tolerance.
    PastTolerance,
    /// The kernel refused the removal or its bound.
    Failed,
}

impl KnotSkip {
    /// The reason's stable code, for a reply a client reads.
    pub const fn code(self) -> &'static str {
        match self {
            KnotSkip::Rational => "rational",
            KnotSkip::Unclamped => "unclamped",
            KnotSkip::Tolerance => "tolerance",
            KnotSkip::PastTolerance => "past_tolerance",
            KnotSkip::Failed => "failed",
        }
    }
}

/// Which knots of a net can be removed within a tolerance ([`NetCheck::knots`]).
#[derive(Clone, Debug, PartialEq)]
pub enum KnotCheck {
    /// These knots (u, then v) can be removed together; the surface stays within `bound` of
    /// itself, the kernel's certified bound, within the tolerance.
    Removable {
        removed: [Vec<RemovedKnot>; 2],
        /// The control points along u and v after the removal.
        count: [usize; 2],
        bound: f64,
    },
    /// No knot can be removed within the tolerance.
    NoneRemovable,
    /// The knots were not checked.
    Skipped(KnotSkip),
}

/// The findings on a face's control net ([`ControlNets::check_net`]): what a client turns into
/// hints. Every number is from the control points and knots themselves (no mesh).
#[derive(Clone, Debug, PartialEq)]
pub struct NetCheck {
    /// The net checked.
    pub net: FaceNet,
    /// The net's typical spacing: the median distance between neighbouring points.
    pub spacing: f64,
    /// The largest distance of a nearly coincident pair.
    pub near_limit: f64,
    /// The largest gap of a crease run.
    pub crease_limit: f64,
    /// The nearly coincident pairs, by index (not those of a crease run, nor points that are one
    /// point).
    pub near: Vec<NearPair>,
    /// Whether more pairs nearly coincide than are listed.
    pub near_truncated: bool,
    /// The uneven crease runs.
    pub creases: Vec<CreaseRun>,
    pub knots: KnotCheck,
}

/// A polynomial B-spline surface as plain numbers, for a client that builds faces from nets
/// ([`ControlNets::net_eval`], [`ControlNets::sheet_of_nets`]): `count[0]` points along u by
/// `count[1]` along v, `points[i * count[1] + j]` the point of u index `i` and v index `j`.
#[derive(Clone, Debug, PartialEq)]
pub struct SplineNet {
    /// The degrees along u and v.
    pub degree: [usize; 2],
    /// The number of control points along u and v.
    pub count: [usize; 2],
    /// The knot vectors along u and v, each `count + degree + 1` long.
    pub knots: [Vec<f64>; 2],
    /// The control points, row by row (u index major).
    pub points: Vec<[f64; 3]>,
}

impl SplineNet {
    /// The point of u index `i` and v index `j`; `None` past the net.
    pub fn point(&self, i: usize, j: usize) -> Option<[f64; 3]> {
        let [rows, cols] = self.count;
        if i >= rows || j >= cols {
            return None;
        }
        i.checked_mul(cols).and_then(|row| row.checked_add(j)).and_then(|n| self.points.get(n)).copied()
    }

    /// The natural parameter box `[[u0, u1], [v0, v1]]` (`knots[degree]` to `knots[count]` each
    /// way); `None` when the knots do not fit the counts.
    pub fn domain(&self) -> Option<[[f64; 2]; 2]> {
        let side = |d: usize| -> Option<[f64; 2]> {
            let k = self.knots.get(d)?;
            Some([*k.get(*self.degree.get(d)?)?, *k.get(*self.count.get(d)?)?])
        };
        Some([side(0)?, side(1)?])
    }
}

impl FaceNet {
    /// The face's surface as a [`SplineNet`]; `None` for a rational surface.
    pub fn spline(&self) -> Option<SplineNet> {
        (!self.rational).then(|| SplineNet { degree: self.degree, count: self.count, knots: self.knots.clone(), points: self.points.clone() })
    }
}

/// The samples a net is fitted to ([`ControlNets::net_fit`]): `samples[a][b]` the point the
/// surface should pass near at `(params[0][a], params[1][b])`; `held[0][i]` holds the net's row
/// of u index `i` where the guide has it, `held[1][j]` its column of v index `j`. A point in a
/// held row or column is kept bit for bit; the others are fitted by least squares.
#[derive(Clone, Copy, Debug)]
pub struct NetFit<'a> {
    pub samples: &'a [Vec<[f64; 3]>],
    pub params: [&'a [f64]; 2],
    pub held: [&'a [bool]; 2],
}

/// A kernel's control nets ([`crate::OpKind::ControlNets`]).
pub trait ControlNets: Backend {
    /// The control net of the B-spline surface face `face` of `body` lies on (its index in the
    /// body's record), at most `max_points` points.
    ///
    /// # Errors
    /// [`NetRefused`]: no such face, a face not on a B-spline surface of its own, a net of more
    /// than `max_points` points, a body with no exact faces, a surface the kernel does not read.
    fn face_net(&self, body: &Self::Form, face: usize, max_points: usize) -> Result<FaceNet, NetRefused>;

    /// The findings on the control net of the B-spline surface face `face` of `body` lies on:
    /// nearly coincident control points, uneven crease runs, and the knots that can be removed
    /// within `tolerance` (in the body's units) with the kernel's certified bound. Read-only.
    ///
    /// # Errors
    /// As [`ControlNets::face_net`].
    fn check_net(&self, body: &Self::Form, face: usize, max_points: usize, tolerance: f64) -> Result<NetCheck, NetRefused>;

    /// The point and first derivatives `[S, ∂S/∂u, ∂S/∂v]` of `net` at each `(u, v)` of `at`.
    ///
    /// # Errors
    /// [`NetRefused::BadNet`] for a net or parameter the kernel does not take;
    /// [`NetRefused::Kernel`] for its refusal.
    fn net_eval(&self, net: &SplineNet, at: &[[f64; 2]]) -> Result<Vec<[[f64; 3]; 3]>, NetRefused>;

    /// `net` with `knots` inserted along `along` ([`NetDirection::U`]: u knots): the same
    /// surface on more control points.
    ///
    /// # Errors
    /// As [`ControlNets::net_eval`]; a knot at or outside an end, or past the degree in
    /// multiplicity, is the kernel's refusal.
    fn net_refine(&self, net: &SplineNet, along: NetDirection, knots: &[f64]) -> Result<SplineNet, NetRefused>;

    /// `net` split at the parameter `at` along `along`: the part before and the part after, each
    /// clamped, together the same surface.
    ///
    /// # Errors
    /// As [`ControlNets::net_refine`].
    fn net_split(&self, net: &SplineNet, along: NetDirection, at: f64) -> Result<(SplineNet, SplineNet), NetRefused>;

    /// `guide` with its points in no held row or column fitted to `fit`'s samples by least
    /// squares, on the guide's degrees and knots; the held points kept bit for bit.
    ///
    /// # Errors
    /// As [`ControlNets::net_eval`]; samples that do not fix the free points are the kernel's
    /// refusal.
    fn net_fit(&self, guide: &SplineNet, fit: &NetFit<'_>) -> Result<SplineNet, NetRefused>;

    /// How far each of `points` is from the surface of `net` (its closest point on the natural
    /// box).
    ///
    /// # Errors
    /// As [`ControlNets::net_eval`].
    fn net_distances(&self, net: &SplineNet, points: &[[f64; 3]]) -> Result<Vec<f64>, NetRefused>;

    /// One surface body of the untrimmed faces of `nets`, each face its net's whole box, sewn at
    /// `tolerance` where faces share an edge; with the number of its edges left open.
    ///
    /// # Errors
    /// As [`ControlNets::net_eval`] for each net; the kernel's refusal of a face or the sewing.
    fn sheet_of_nets(&self, nets: &[SplineNet], tolerance: f64) -> Result<(Self::Form, usize), NetRefused>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_found_by_its_u_and_v_index_and_none_past_the_net() {
        let net = FaceNet {
            rational: false,
            trimmed: false,
            same_sense: Some(true),
            degree: [1, 1],
            count: [2, 3],
            knots: [vec![0.0, 0.0, 1.0, 1.0], vec![0.0, 0.0, 0.5, 1.0, 1.0]],
            clamped: [true, true],
            periodic: [false, false],
            domain: [[0.0, 1.0], [0.0, 1.0]],
            points: (0..6).map(|n| [f64::from(n), 0.0, 0.0]).collect(),
            weights: None,
            ties: Vec::new(),
            editable: Ok(()),
        };
        assert_eq!(net.point(1, 2), Some([5.0, 0.0, 0.0]), "row 1 holds u index 1");
        assert_eq!(net.point(0, 1), Some([1.0, 0.0, 0.0]));
        assert_eq!(net.point(2, 0), None);
        assert_eq!(net.point(0, 3), None);
        assert_eq!(net.point(usize::MAX, usize::MAX), None);
    }

    #[test]
    fn refusals_have_their_own_codes_and_say_control_net() {
        let all = [
            NetRefused::NoFace { face: 3, faces: 2 },
            NetRefused::NotSpline { kind: "plane" },
            NetRefused::Trimmed,
            NetRefused::Periodic,
            NetRefused::Unclamped,
            NetRefused::TooLarge { count: 10, max: 5 },
            NetRefused::NoRecord,
            NetRefused::Unreadable,
            NetRefused::BadNet,
            NetRefused::Kernel("no".into()),
        ];
        let mut codes: Vec<&str> = all.iter().map(NetRefused::code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(NetRefused::NotSpline { kind: "plane" }.to_string().contains("control net"));
        assert!(all.iter().all(|r| !r.to_string().contains("pole")), "the glossary's words");
    }
}
