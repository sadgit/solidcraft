//! The contract of `offset_solid`, checked over generated convex solids.
//!
//! **Requires.** A valid solid facing out, and a distance `d` finite, not zero, at most 1e6 across.
//!
//! **Ensures**, for a convex solid K and `|d|` clear of the largest ball K holds (radius ρ):
//! 1. *Built*: `d > 0` always has an answer, and `-ρ < d < 0` has one; below `-ρ` nothing is left,
//!    so it is refused.
//! 2. *Valid*: the result passes the level-2 check and is one solid facing out.
//! 3. *Volume and area*: rounded, those of K ⊕ dB by Steiner's formula,
//!    `V(d) = V + A d + M d² + 4/3 π d³` and `A(d) = V'(d)`, M the integral of the mean curvature
//!    (½ Σ length · turn over K's edges, and its curved faces' share). Sharp or inward, those of
//!    the moved faces' own solid.
//! 4. *Distance*: rounded or inward, every point of the result's boundary is `|d|` from K's.
//! 5. *Record*: the result can be written as a record, as an application keeps it.
//! 6. *Refusal*: a refused call leaves the body as it was, byte for byte.
//!
//! The expected values are closed forms of the drawn sizes: none comes from the kernel. Every face
//! drawn is a plane, cylinder, cone or sphere, whose offset is exact (docs/offset-and-shell.md §8,
//! invariant 2), and so are the rounds between them (cylinders, tori, spheres). The volume and
//! area are therefore allowed only the accuracy the measurement is asked for, not the body's
//! tolerance.
//!
//! The draws are fixed by their case number, so a run is the same every time.
//! `SOLIDCORE_CONTRACT_CASES=from..to` picks others.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::disallowed_methods // the closed forms' oracle, not ops geometry
)]

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use solidcore_ops::offset::offset_solid;
use solidcore_ops::sweep::{extrude, Curve, DraftCorner};
use solidcore_ops::{
    make_box, make_cone, make_cylinder, make_sphere, make_tetrahedron, session, Body, CheckLevel,
};

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// A stream of numbers fixed by its seed (splitmix64).
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn within(&mut self, low: f64, high: f64) -> f64 {
        let unit = f64::from(u32::try_from(self.next() >> 32).unwrap()) / f64::from(u32::MAX);
        low + (high - low) * unit
    }
    fn below(&mut self, n: u32) -> u32 {
        u32::try_from(self.next() >> 32).unwrap() % n
    }
    /// A length from 1 to 50, on the half-millimetre in half the cases.
    fn size(&mut self) -> f64 {
        let s = 50.0_f64.powf(self.within(0.0, 1.0));
        if self.below(2) == 0 {
            (s * 2.0).round().max(1.0) / 2.0
        } else {
            s
        }
    }
}

/// A convex solid by its drawn sizes, on its base plane at the origin.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Block(V3),
    Cylinder {
        r: f64,
        h: f64,
    },
    Ball {
        r: f64,
    },
    /// A cone from `r` to `top` (0: pointed).
    Cone {
        r: f64,
        top: f64,
        h: f64,
    },
    Tetrahedron([V3; 4]),
    /// A convex polygon, its corners at these angles (rising) on an ellipse, extruded.
    Prism {
        a: f64,
        b: f64,
        at: Vec<f64>,
        h: f64,
    },
}

/// What a closed form says of a solid.
#[derive(Clone, Copy, Debug)]
struct Measure {
    volume: f64,
    area: f64,
}

fn frustum(r: f64, top: f64, h: f64) -> Measure {
    let slant = ((r - top).powi(2) + h * h).sqrt();
    Measure {
        volume: PI * h * (r * r + r * top + top * top) / 3.0,
        area: PI * (r * r + top * top + (r + top) * slant),
    }
}

/// A convex polygon's area and perimeter.
fn polygon(p: &[[f64; 2]]) -> (f64, f64) {
    let next = p.iter().cycle().skip(1);
    p.iter().zip(next).fold((0.0, 0.0), |(s, l), (a, b)| {
        (
            s + (a[0] * b[1] - a[1] * b[0]) / 2.0,
            l + (b[0] - a[0]).hypot(b[1] - a[1]),
        )
    })
}

/// The convex polygon `p` (counter-clockwise) with every side moved out by `d`: the common part
/// of the moved half-planes, cut from a square around them all.
fn moved(p: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    // wider than any corner the drawn sizes and distances can reach
    let far = 1e6;
    let mut left = vec![[-far, -far], [far, -far], [far, far], [-far, far]];
    for (i, a) in p.iter().enumerate() {
        let b = p[(i + 1) % p.len()];
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let l = x.hypot(y);
        let n = [y / l, -x / l];
        let out = |q: [f64; 2]| (q[0] - a[0]) * n[0] + (q[1] - a[1]) * n[1] - d;
        let mut cut = Vec::new();
        for (j, &q) in left.iter().enumerate() {
            let r = left[(j + 1) % left.len()];
            let (s, t) = (out(q), out(r));
            if s <= 0.0 {
                cut.push(q);
            }
            if (s < 0.0 && t > 0.0) || (s > 0.0 && t < 0.0) {
                let k = s / (s - t);
                cut.push([q[0] + k * (r[0] - q[0]), q[1] + k * (r[1] - q[1])]);
            }
        }
        left = cut;
    }
    left
}

impl Shape {
    fn drawn(r: &mut Draw) -> Shape {
        match r.below(6) {
            0 => Shape::Block([r.size(), r.size(), r.size()]),
            1 => Shape::Cylinder {
                r: r.size(),
                h: r.size(),
            },
            2 => Shape::Ball { r: r.size() },
            3 => {
                let base = r.size();
                let top = if r.below(2) == 0 {
                    0.0
                } else {
                    base * r.within(0.05, 0.95)
                };
                Shape::Cone {
                    r: base,
                    top,
                    h: r.size(),
                }
            }
            4 => loop {
                let s = r.size();
                let c = [0; 4].map(|_| [0; 3].map(|_| s * r.within(-1.0, 1.0)));
                let t = Shape::Tetrahedron(c);
                // no needle or flake: the ball inside is at least a twentieth of the size
                if t.inradius() > s / 20.0 {
                    return t;
                }
            },
            _ => {
                let n = 3 + r.below(6);
                // a corner in the middle three quarters of its own share of the turn
                let share = TAU / f64::from(n);
                let at = (0..n)
                    .map(|i| share * (f64::from(i) + r.within(0.0, 0.75)))
                    .collect();
                let a = r.size();
                Shape::Prism {
                    a,
                    b: a * r.within(0.3, 1.0),
                    at,
                    h: r.size(),
                }
            }
        }
    }

    fn outline(a: f64, b: f64, at: &[f64]) -> Vec<[f64; 2]> {
        at.iter().map(|t| [a * t.cos(), b * t.sin()]).collect()
    }

    fn body(&self) -> Body {
        match self {
            Shape::Block(s) => make_box([0.0; 3], *s),
            Shape::Cylinder { r, h } => make_cylinder([0.0; 3], *r, *h),
            Shape::Ball { r } => make_sphere([0.0; 3], *r),
            Shape::Cone { r, top, h } => make_cone([0.0; 3], *r, *top, *h),
            Shape::Tetrahedron(c) => make_tetrahedron(*c),
            Shape::Prism { a, b, at, h } => {
                let p = Self::outline(*a, *b, at);
                let sides: Vec<Curve> = (0..p.len())
                    .map(|i| {
                        let (s, e) = (p[i], p[(i + 1) % p.len()]);
                        Curve::Line {
                            start: [s[0], s[1], 0.0],
                            end: [e[0], e[1], 0.0],
                        }
                    })
                    .collect();
                extrude(
                    &sides,
                    [0.0, 0.0, 1.0],
                    *h,
                    0.0,
                    DraftCorner::default(),
                    true,
                )
            }
        }
        .unwrap_or_else(|e| panic!("{self:?} did not build: {e}"))
    }

    fn measure(&self) -> Measure {
        match self {
            Shape::Block([x, y, z]) => Measure {
                volume: x * y * z,
                area: 2.0 * (x * y + y * z + z * x),
            },
            Shape::Cylinder { r, h } => frustum(*r, *r, *h),
            Shape::Ball { r } => Measure {
                volume: 4.0 / 3.0 * PI * r.powi(3),
                area: 4.0 * PI * r * r,
            },
            Shape::Cone { r, top, h } => frustum(*r, *top, *h),
            Shape::Tetrahedron([p, q, r, s]) => {
                let tri = |a: V3, b: V3, c: V3| norm(cross(sub(b, a), sub(c, a))) / 2.0;
                Measure {
                    volume: dot(sub(*q, *p), cross(sub(*r, *p), sub(*s, *p))).abs() / 6.0,
                    area: tri(*p, *q, *r) + tri(*p, *q, *s) + tri(*p, *r, *s) + tri(*q, *r, *s),
                }
            }
            Shape::Prism { a, b, at, h } => {
                let (s, l) = polygon(&Self::outline(*a, *b, at));
                Measure {
                    volume: s * h,
                    area: 2.0 * s + l * h,
                }
            }
        }
    }

    /// Steiner's M: the integral of the mean curvature over the boundary.
    fn curvature(&self) -> f64 {
        match self {
            Shape::Block([x, y, z]) => PI * (x + y + z),
            Shape::Cylinder { r, h } => PI * h + PI * PI * r,
            Shape::Ball { r } => 4.0 * PI * r,
            Shape::Cone { r, top, h } => {
                let lean = ((r - top) / h).atan();
                PI * (h + r * (FRAC_PI_2 + lean) + top * (FRAC_PI_2 - lean))
            }
            Shape::Tetrahedron(c) => {
                let mut m = 0.0;
                for i in 0..4 {
                    for j in i + 1..4 {
                        let [k, l] = {
                            let mut o = (0..4).filter(|x| *x != i && *x != j);
                            [o.next().unwrap(), o.next().unwrap()]
                        };
                        // the angle inside, between the two other corners seen along the edge
                        let e = sub(c[j], c[i]);
                        let (u, v) = (cross(e, sub(c[k], c[i])), cross(e, sub(c[l], c[i])));
                        let inside = norm(cross(u, v)).atan2(dot(u, v));
                        m += norm(e) * (PI - inside) / 2.0;
                    }
                }
                m
            }
            Shape::Prism { a, b, at, h } => {
                let (_, l) = polygon(&Self::outline(*a, *b, at));
                PI * h + FRAC_PI_2 * l
            }
        }
    }

    /// The radius of the largest ball inside.
    fn inradius(&self) -> f64 {
        match self {
            Shape::Block(s) => s.iter().fold(f64::INFINITY, |a, b| a.min(*b)) / 2.0,
            Shape::Cylinder { r, h } => r.min(h / 2.0),
            Shape::Ball { r } => *r,
            // the ball on the base and the side; between base and top where that is less
            Shape::Cone { r, top, h } => {
                let side = ((r - top).powi(2) + h * h).sqrt();
                (r * h / (side + (r - top))).min(h / 2.0)
            }
            Shape::Tetrahedron(_) => {
                let m = self.measure();
                3.0 * m.volume / m.area
            }
            Shape::Prism { a, b, at, h } => {
                let p = Self::outline(*a, *b, at);
                let (mut low, mut high) = (0.0, *a);
                for _ in 0..60 {
                    let middle = f64::midpoint(low, high);
                    if moved(&p, -middle).len() > 2 {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                low.min(h / 2.0)
            }
        }
    }

    /// The solid offset by `d`, in closed form.
    fn offset(&self, d: f64, round: bool) -> Measure {
        let k = self.measure();
        if d > 0.0 && round {
            let m = self.curvature();
            return Measure {
                volume: k.volume + d * (k.area + d * (m + d * 4.0 / 3.0 * PI)),
                area: k.area + d * (2.0 * m + d * 4.0 * PI),
            };
        }
        match self {
            Shape::Block(s) => Shape::Block(s.map(|x| x + 2.0 * d)).measure(),
            Shape::Cylinder { r, h } => frustum(r + d, r + d, h + 2.0 * d),
            Shape::Ball { r } => Shape::Ball { r: r + d }.measure(),
            Shape::Cone { r, top, h } => {
                let side = ((r - top).powi(2) + h * h).sqrt();
                let slope = (r - top) / h;
                let wide = |z: f64| r - slope * z + d * side / h;
                let (low, high) = (-d, h + d);
                if *top > 0.0 && wide(high) > 0.0 {
                    return frustum(wide(low), wide(high), high - low);
                }
                let base = wide(low);
                if d < 0.0 {
                    return frustum(base, 0.0, base / slope);
                }
                // grown from a point: rounded about it by the ball the side touches
                let (sin, cos) = (r / side, h / side);
                let ring = d * cos;
                let to_ring = (base - ring) / slope;
                let cap = d * (1.0 - sin);
                let below = frustum(base, ring, to_ring);
                Measure {
                    volume: below.volume + PI * cap * cap * (3.0 * d - cap) / 3.0,
                    area: below.area - PI * ring * ring + TAU * d * cap,
                }
            }
            Shape::Tetrahedron(_) => {
                let f = 1.0 + d / self.inradius();
                Measure {
                    volume: k.volume * f.powi(3),
                    area: k.area * f * f,
                }
            }
            Shape::Prism { a, b, at, h } => {
                let (s, l) = polygon(&moved(&Self::outline(*a, *b, at), d));
                let h = h + 2.0 * d;
                Measure {
                    volume: s * h,
                    area: 2.0 * s + l * h,
                }
            }
        }
    }
}

/// One call: the solid, turned by `turn` radians about `axis` and moved by `by`, offset by `d`.
#[derive(Clone, Debug, PartialEq)]
struct Case {
    shape: Shape,
    axis: V3,
    turn: f64,
    by: V3,
    d: f64,
    round: bool,
}

impl Case {
    fn drawn(number: u64) -> Case {
        let mut r = Draw(number.wrapping_mul(0x1234_5678_9abc_def1));
        let shape = Shape::drawn(&mut r);
        let rho = shape.inradius();
        // outward from a hundredth of the ball inside to three times it; inward to 1.3 times it,
        // past where nothing is left
        let d = if r.below(2) == 0 {
            rho * 300.0_f64.powf(r.within(0.0, 1.0)) / 100.0
        } else {
            -rho * r.within(0.01, 1.3)
        };
        let placed = r.below(2) == 0;
        let axis = [0; 3].map(|_| r.within(-1.0, 1.0));
        let far = [0.0, 10.0, 1000.0][r.below(3) as usize];
        Case {
            shape,
            axis,
            turn: if placed { r.within(-PI, PI) } else { 0.0 },
            by: axis.map(|a| if placed { a * far } else { 0.0 }),
            d,
            round: r.below(2) == 0,
        }
    }

    /// The kind of solid and the way it moves, for the tally.
    fn family(&self) -> String {
        let kind = match &self.shape {
            Shape::Block(_) => "block",
            Shape::Cylinder { .. } => "cylinder",
            Shape::Ball { .. } => "ball",
            Shape::Cone { .. } => "cone",
            Shape::Tetrahedron(_) => "tetrahedron",
            Shape::Prism { .. } => "prism",
        };
        let way = if self.d > 0.0 { "outward" } else { "inward" };
        let edges = if self.round { "rounded" } else { "sharp" };
        format!("{kind} {way} {edges}")
    }

    fn body(&self) -> Body {
        let b = self.shape.body();
        if self.turn != 0.0 {
            let l = norm(self.axis);
            let [x, y, z] = self.axis.map(|a| a / l);
            let (s, c) = self.turn.sin_cos();
            let t = 1.0 - c;
            // rows: the images of the axes, then the move
            let m = [
                [t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.0],
                [t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.0],
                [t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.0],
                [self.by[0], self.by[1], self.by[2], 1.0],
            ];
            b.transform(&m).unwrap();
        }
        b
    }
}

/// The clause a call broke, and how.
#[derive(Debug)]
struct Breach {
    clause: &'static str,
    how: String,
}

fn breach<T>(clause: &'static str, how: String) -> Result<T, Breach> {
    Err(Breach { clause, how })
}

/// `offset_solid` called for `case` and held to its contract. `Ok(true)` for a result, `Ok(false)`
/// for a refusal the contract asks for.
fn held(case: &Case) -> Result<bool, Breach> {
    session::set_thread_fixes(solidcore::kernel::UpstreamFixes::NAMES.iter().copied()).unwrap();
    let k = case.body();
    k.check_solid()
        .unwrap_or_else(|e| panic!("the drawn solid is not one: {e} {case:?}"));
    let b = k.copy().unwrap();
    let before = b.to_smb(false).unwrap();
    let left = 1.0 + case.d / case.shape.inradius();
    if let Err(e) = offset_solid(&b, case.d, case.round) {
        if b.to_smb(false).unwrap() != before {
            return breach("refusal", format!("the refused body changed ({e})"));
        }
        if left > 1e-3 {
            return breach("built", format!("refused: {e}"));
        }
        return Ok(false);
    }
    if left < -1e-3 {
        return breach("built", "a body where nothing is left".into());
    }
    if left < 1e-3 {
        return Ok(true);
    }
    let report = b.check(CheckLevel::All).map_err(|e| Breach {
        clause: "valid",
        how: format!("the check failed: {e}"),
    })?;
    if !report.is_valid() {
        return breach("valid", report.text);
    }
    if let Err(e) = b.check_solid() {
        return breach("valid", format!("no solid: {e}"));
    }
    let want = case.shape.offset(case.d, case.round);
    let accuracy = 1e-8;
    let (volume, area) = (b.volume(accuracy).unwrap(), b.area(accuracy).unwrap());
    let off = (volume - want.volume).abs() / want.volume;
    if off > 10.0 * accuracy {
        return breach(
            "volume",
            format!("{volume} for {}, off by {off:e}", want.volume),
        );
    }
    let off = (area - want.area).abs() / want.area;
    if off > 10.0 * accuracy {
        return breach("area", format!("{area} for {}, off by {off:e}", want.area));
    }
    if case.round || case.d < 0.0 {
        let order = k.to_record().unwrap().1;
        let own = match b.to_record() {
            Ok((_, order)) => order,
            Err(e) => return breach("record", format!("the result has no record: {e}")),
        };
        let mut points = b.face_internal_points(&own).unwrap();
        for e in 0..own.edges.len() {
            points.push(b.edge_middle(&own, e).unwrap());
        }
        let faces: Vec<usize> = (0..order.faces.len()).collect();
        for (p, c) in points
            .iter()
            .zip(k.closest_to_points(&order, &faces, &points).unwrap())
        {
            let Some(c) = c else {
                return breach("distance", format!("no closest point to {p:?}"));
            };
            let off = (c.distance - case.d.abs()).abs();
            if off > 1e-6 {
                return breach("distance", format!("{p:?} is {} from K", c.distance));
            }
        }
    }
    Ok(true)
}

/// A simpler case that breaks the same clause: unplaced, then each number rounded.
fn shrunk(case: &Case, clause: &str) -> Case {
    let breaks = |c: &Case| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| held(c)))
            .is_ok_and(|r| r.is_err_and(|b| b.clause == clause))
    };
    let mut best = case.clone();
    let mut keep = |c: Case| {
        if c != best && breaks(&c) {
            best = c;
        }
        best.clone()
    };
    let mut c = keep(Case {
        turn: 0.0,
        by: [0.0; 3],
        ..case.clone()
    });
    for digits in [1.0, 10.0] {
        let round = |x: f64| (x * digits).round() / digits;
        let mut s = c.clone();
        match &mut s.shape {
            Shape::Block(s) => *s = s.map(round),
            Shape::Ball { r } => *r = round(*r),
            Shape::Cylinder { r, h } => (*r, *h) = (round(*r), round(*h)),
            Shape::Cone { r, top, h } => (*r, *top, *h) = (round(*r), round(*top), round(*h)),
            Shape::Tetrahedron(p) => *p = p.map(|q| q.map(round)),
            Shape::Prism { a, b, at, h } => {
                (*a, *b, *h) = (round(*a), round(*b), round(*h));
                for t in at.iter_mut() {
                    *t = round(*t);
                }
            }
        }
        c = keep(s.clone());
        s = c.clone();
        s.d = round(s.d);
        c = keep(s);
    }
    c
}

/// The cases below 250 that break the contract today, and the clause each breaks. A case that
/// stops breaking it leaves this list; none joins it.
///
/// - "built": a rounded offset inward by more than the solid's largest inner ball. The faces pass
///   through each other and come out as a solid, where nothing is left.
/// - "valid" (tetrahedra): a rounded corner's edges miss each other by more than the tolerance
///   (tangency-labs/solidcraft#13705).
///   Case 225 is refused with a bare status instead, though a grown solid always exists.
/// - "record": a turned block grown and rounded by 0.1 or less.
const KNOWN: &[(u64, &str)] = &[
    (6, "record"),
    (24, "valid"),
    (77, "valid"),
    (110, "valid"),
    (123, "built"),
    (132, "record"),
    (140, "valid"),
    (169, "built"),
    (173, "valid"),
    (176, "built"),
    (196, "valid"),
    (203, "built"),
    (208, "built"),
    (209, "built"),
    (225, "built"),
    (226, "built"),
    (227, "built"),
];

#[test]
fn offset_solid_holds_its_contract_over_generated_convex_solids() {
    let asked = std::env::var("SOLIDCORE_CONTRACT_CASES").ok();
    let (from, to) = asked
        .as_deref()
        .unwrap_or("0..250")
        .split_once("..")
        .unwrap();
    let (from, to): (u64, u64) = (from.parse().unwrap(), to.parse().unwrap());
    let next = std::sync::atomic::AtomicU64::new(from);
    // by kind of solid and direction: built, rightly refused, broken
    let tally = std::sync::Mutex::new(std::collections::BTreeMap::<String, [u32; 3]>::new());
    let broken = std::sync::Mutex::new(std::collections::BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            std::thread::Builder::new()
                .stack_size(8 << 20)
                .spawn_scoped(s, || loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= to {
                        break;
                    }
                    let case = Case::drawn(n);
                    let r = std::panic::catch_unwind(|| held(&case))
                        .unwrap_or_else(|_| breach("harness", "a query panicked".into()));
                    let slot = match &r {
                        Ok(true) => 0,
                        Ok(false) => 1,
                        Err(_) => 2,
                    };
                    tally.lock().unwrap().entry(case.family()).or_default()[slot] += 1;
                    if let Err(b) = r {
                        let known = asked.is_none() && KNOWN.contains(&(n, b.clause));
                        let smaller = if known {
                            "known".into()
                        } else {
                            format!("{:?}", shrunk(&case, b.clause))
                        };
                        let line = format!(
                            "case {n}: {}: {}\n    {case:?}\n    smaller: {smaller}",
                            b.clause, b.how
                        );
                        broken.lock().unwrap().insert(n, (b.clause, line));
                    }
                })
                .unwrap();
        }
    });
    for (family, [built, refused, broke]) in tally.into_inner().unwrap() {
        println!("{family}: {built} built, {refused} rightly refused, {broke} broke it");
    }
    let broken = broken.into_inner().unwrap();
    let known: &[_] = if asked.is_none() { KNOWN } else { &[] };
    let new: Vec<&str> = broken
        .iter()
        .filter(|(n, (clause, _))| !known.contains(&(**n, *clause)))
        .map(|(_, (_, line))| line.as_str())
        .collect();
    assert!(
        new.is_empty(),
        "{} broke it:\n{}",
        new.len(),
        new.join("\n")
    );
    let mended: Vec<_> = known
        .iter()
        .filter(|(n, clause)| broken.get(n).is_none_or(|(c, _)| c != clause))
        .collect();
    assert!(mended.is_empty(), "take these out of KNOWN: {mended:?}");
}

/// The oracle checked against itself: a face moved out sweeps its own area, so the closed forms'
/// volume and area must satisfy dV/dd = A at every distance, and pass through the solid at 0.
#[test]
fn the_closed_forms_volume_grows_by_their_area() {
    for n in 0..2000 {
        let case = Case::drawn(n);
        let rho = case.shape.inradius();
        if case.d < -0.99 * rho {
            continue;
        }
        let step = 1e-5 * rho;
        let at = |d: f64| case.shape.offset(d, case.round);
        let grown = (at(case.d + step).volume - at(case.d - step).volume) / (2.0 * step);
        let area = at(case.d).area;
        assert!(
            (grown - area).abs() < 1e-4 * area,
            "case {n}: dV/dd {grown}, A {area}: {case:?}"
        );
        let (k, near) = (case.shape.measure(), at(1e-9 * rho));
        assert!((near.volume - k.volume).abs() < 1e-7 * k.volume, "case {n}");
        assert!((near.area - k.area).abs() < 1e-6 * k.area, "case {n}");
    }
}
