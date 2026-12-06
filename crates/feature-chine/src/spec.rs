//! What a chine is asked to be ([`ChineSpec`]) and why one is refused ([`ChineError`]).

use solidcraft_kernel_api::NetRefused;

use crate::law::Law;

/// Which parameter of the face crosses the chine: the chine runs along the other one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Girth {
    U,
    V,
}

/// The model axis positions along the run are measured on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// The axis's index in a point.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    /// The axis's name, for a message.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }
}

/// A section the result must still meet exactly, in position and tangent: where the chine line
/// crosses `at` along the axis. The new shape blends in over `length` from there (its sign says
/// which way); the other side keeps the face as it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchSection {
    pub at: f64,
    pub length: f64,
}

/// The most a setback law's power may be.
pub const MAX_POWER: f64 = 8.0;

/// A chine asked of a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChineSpec {
    /// Which parameter crosses the chine.
    pub girth: Girth,
    /// The girth parameter where the chine runs, in the face's own parameters.
    pub at: f64,
    /// The axis positions along the run are measured on.
    pub axis: Axis,
    /// Where the sharp range starts along the axis; `None` from the start of the run.
    pub sharp_from: Option<f64>,
    /// Where the sharp range ends along the axis; `None` to the end of the run.
    pub sharp_to: Option<f64>,
    /// The setback at the ends of the run outside the sharp range, in model units.
    pub setback: f64,
    /// How the setback grows from the sharp range to the ends.
    pub law: Law,
    /// A section the result must still meet.
    pub matching: Option<MatchSection>,
}

impl ChineSpec {
    /// The spec's own numbers checked, before any face is read.
    ///
    /// # Errors
    /// [`ChineError::Spec`] naming the number that is wrong.
    pub fn check(&self) -> Result<(), ChineError> {
        let bad = |why: &str| Err(ChineError::Spec(why.to_string()));
        if !self.at.is_finite() {
            return bad("the chine's girth parameter must be a number");
        }
        if self.sharp_from.is_some_and(|v| !v.is_finite()) || self.sharp_to.is_some_and(|v| !v.is_finite()) {
            return bad("the sharp range must be numbers");
        }
        if let (Some(a), Some(b)) = (self.sharp_from, self.sharp_to)
            && a >= b
        {
            return bad("the sharp range must start before it ends");
        }
        if !(self.setback.is_finite() && self.setback >= 0.0) {
            return bad("the setback must be 0 or more");
        }
        if let Law::Power(p) = self.law
            && !(p.is_finite() && p > 1.0 && p <= MAX_POWER)
        {
            return bad("the setback law's power must be above 1 (for a smooth start) and at most 8");
        }
        if let Some(m) = self.matching
            && !(m.at.is_finite() && m.length.is_finite() && m.length != 0.0)
        {
            return bad("the matched section needs a position and a blend length other than 0");
        }
        Ok(())
    }
}

/// Why a chine is refused.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ChineError {
    /// A number of the spec, or a range against the face, that is wrong; the words say which.
    #[error("{0}")]
    Spec(String),
    /// The face's control net was not read, or an edit of it would not take the face.
    #[error("the face is not a B-spline face Chine can rebuild: {0}")]
    Face(NetRefused),
    /// The face's surface is rational.
    #[error("the face's surface is rational: Chine rebuilds polynomial B-spline faces only")]
    Rational,
    /// The run's degree is below 2, so the setback cannot start smoothly.
    #[error("the face is of degree {0} along the chine's run: Chine needs at least 2 for the fade to start smoothly")]
    RunDegree(usize),
    /// The chine is too near the face's edge for a control row on each side of it.
    #[error("the chine at {0} is too near the face's edge: it needs two control rows on each side")]
    NearEdge(f64),
    /// The chine line does not move steadily along the axis, so a position along the axis names
    /// no single station.
    #[error("the chine line turns back along the {0} axis, so a position along it names no single station")]
    RunTurns(&'static str),
    /// The control rows on the two sides of the chine do not meet ahead of it in some column.
    #[error("the control rows beside the chine do not meet ahead of it in column {0}: there is no corner to sharpen")]
    NoCorner(usize),
    /// The match zone ends inside a knot span where the setback has not ended yet, so the blend
    /// would vanish inside a face.
    #[error("the matched section's blend ends too near the sharp range for the control net there: make the blend length longer or shorter")]
    MatchTooShort,
    /// A face of the result would fold over.
    #[error("the {face} face would fold over near ({x:.3}, {y:.3}, {z:.3}): make the setback smaller or the fade longer", x = at[0], y = at[1], z = at[2])]
    Fold { face: &'static str, at: [f64; 3] },
    /// The kernel refused a surface operation.
    #[error("the kernel refused a surface operation: {0}")]
    Kernel(NetRefused),
}
