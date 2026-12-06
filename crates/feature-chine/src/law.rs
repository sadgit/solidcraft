//! The laws along the chine's run: how far the blend sets back from the corner outside the sharp
//! range ([`Fade`]), and how much of the new shape replaces the old one past a matched section
//! ([`MatchBlend`]). Both are functions of the position along the run, in model units along the
//! chosen axis.

/// `6t⁵ − 15t⁴ + 10t³` for `t` in `[0, 1]` (0 below, 1 above): 0 and 1 at its ends with its first
/// and second derivatives 0 there.
#[must_use]
pub fn smootherstep(t: f64) -> f64 {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

/// The shape of the setback over the fade, as a function of `ξ` in `[0, 1]` (0 at the end of the
/// sharp range, 1 at the end of the run).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Law {
    /// `ξ^p`: with `p > 1` its slope is 0 at `ξ = 0`, so the setback grows from the sharp range
    /// with no kink (C1).
    Power(f64),
    /// [`smootherstep`]: its slope and its curvature are 0 at both ends (C2).
    Smootherstep,
}

impl Law {
    /// The law at `ξ`, `ξ` clamped to `[0, 1]`.
    #[must_use]
    pub fn shape(self, xi: f64) -> f64 {
        let xi = if xi.is_nan() { 0.0 } else { xi.clamp(0.0, 1.0) };
        match self {
            Law::Power(p) => xi.powf(p),
            Law::Smootherstep => smootherstep(xi),
        }
    }
}

/// The setback `d(s) = d_end · law(ξ)` along the run: 0 over the sharp range `[sharp[0],
/// sharp[1]]`, growing to `end` at each end of the run `[run[0], run[1]]` beyond it, with `ξ` the
/// distance from the sharp range over the length of the fade on that side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub sharp: [f64; 2],
    pub run: [f64; 2],
    pub end: f64,
    pub law: Law,
}

impl Fade {
    /// The setback at `s`.
    #[must_use]
    pub fn setback(&self, s: f64) -> f64 {
        let ([a, b], [lo, hi]) = (self.sharp, self.run);
        let xi = if s < a {
            let len = a - lo;
            if len > 0.0 { (a - s) / len } else { 0.0 }
        } else if s > b {
            let len = hi - b;
            if len > 0.0 { (s - b) / len } else { 0.0 }
        } else {
            return 0.0;
        };
        self.end * self.law.shape(xi)
    }
}

/// The weight of the new shape past a matched section at `at`: 0 on the made side (the side
/// `length` points away from), [`smootherstep`] over `length` from the section, 1 beyond.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchBlend {
    pub at: f64,
    pub length: f64,
}

impl MatchBlend {
    /// The weight at `s`.
    #[must_use]
    pub fn weight(&self, s: f64) -> f64 {
        if self.length == 0.0 {
            return 1.0;
        }
        smootherstep((s - self.at) / self.length)
    }
}
