//! The contract of `blend`, equal rounds and chamfers, checked over generated convex solids.
//!
//! **Requires.** A valid convex solid, some of its edges, and one size that leaves every face a
//! part of each of its sides (nothing runs over or meets another blend but at a shared corner).
//!
//! **Ensures**:
//! 1. *Built*: there is an answer, and no edge is dropped.
//! 2. *Valid*: the result passes the level-2 check and is one solid facing out.
//! 3. *Volume*: a chamfer is the solid cut by the plane through both setbacks; a round takes off
//!    the wedge outside its ball, two that meet are mitred, and where all of a corner's edges are
//!    rounded a ball fills it. All edges rounded give Steiner's volume of the inset solid.
//! 4. *Faces*: one more for each edge, and one or three for each corner a ball fills.
//! 5. *Record*: the result can be written as a record.
//! 6. *Refusal*: a refused call leaves the body as it was, byte for byte.
//!
//! The expected values are closed forms of the drawn sizes: none comes from the kernel.
//!
//! Run by hand (`--ignored`): main breaks it at some cases today (issue 40116, and faces
//! narrower than about 11 degrees).
//!
//! The draws are fixed by their case number. `SOLIDCORE_BLEND_CASES=from..to` picks others.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::disallowed_methods // the closed forms' oracle, not ops geometry
)]

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use solidcore_ops::blend::{blend, Blend, Corners};
use solidcore_ops::sweep::{extrude, Curve, DraftCorner};
use solidcore_ops::{
    make_box, make_cone, make_cylinder, make_tetrahedron, session, Body, CheckLevel,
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

fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}
fn unit(a: V3) -> V3 {
    a.map(|x| x / norm(a))
}

/// The half-space `n . x <= o`.
#[derive(Clone, Copy, Debug)]
struct Plane {
    n: V3,
    o: f64,
}

/// The faces of the common part of `planes`: each a loop of corners, with the plane beyond the
/// side that starts there.
fn faces(planes: &[Plane]) -> Vec<Vec<(V3, usize)>> {
    let far = 1e4;
    planes
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let least = (0..3).min_by(|&a, &b| p.n[a].abs().total_cmp(&p.n[b].abs()));
            let mut e = [0.0; 3];
            e[least.unwrap()] = 1.0;
            let u = unit(cross(p.n, e));
            let v = cross(p.n, u);
            let at = |x: f64, y: f64| add(add(p.n.map(|c| c * p.o), u, x * far), v, y * far);
            let mut left: Vec<(V3, usize)> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| (at(x, y), usize::MAX))
                .to_vec();
            for (j, q) in planes.iter().enumerate() {
                if j == i {
                    continue;
                }
                let out = |x: V3| dot(q.n, x) - q.o;
                let mut kept = Vec::new();
                for (k, &(a, side)) in left.iter().enumerate() {
                    let b = left[(k + 1) % left.len()].0;
                    let (s, t) = (out(a), out(b));
                    if s <= 0.0 {
                        kept.push((a, side));
                        if t > 0.0 {
                            kept.push((add(a, sub(b, a), s / (s - t)), j));
                        }
                    } else if t <= 0.0 {
                        kept.push((add(a, sub(b, a), s / (s - t)), side));
                    }
                }
                left = kept;
            }
            left
        })
        .collect()
}

/// The volume and area of the common part of `planes`.
fn measure(planes: &[Plane]) -> (f64, f64) {
    planes
        .iter()
        .zip(faces(planes))
        .fold((0.0, 0.0), |(v, a), (p, f)| {
            let mut sum = [0.0; 3];
            for (k, &(b, _)) in f.iter().enumerate() {
                let c = f[(k + 1) % f.len()].0;
                sum = add(sum, cross(sub(b, f[0].0), sub(c, f[0].0)), 0.5);
            }
            let area = dot(sum, p.n);
            (v + area * p.o / 3.0, a + area)
        })
}

/// An edge of a solid of planes: its two planes, its ends, and how far its faces' normals turn.
#[derive(Clone, Copy, Debug)]
struct Edge {
    planes: [usize; 2],
    ends: [V3; 2],
    turn: f64,
}

fn edges(planes: &[Plane]) -> Vec<Edge> {
    let mut all = Vec::new();
    for (i, f) in faces(planes).iter().enumerate() {
        for (k, &(a, j)) in f.iter().enumerate() {
            let b = f[(k + 1) % f.len()].0;
            if j > i && norm(sub(a, b)) > 1e-9 {
                let (m, n) = (planes[i].n, planes[j].n);
                all.push(Edge {
                    planes: [i, j],
                    ends: [a, b],
                    turn: norm(cross(m, n)).atan2(dot(m, n)),
                });
            }
        }
    }
    all
}

impl Edge {
    fn length(&self) -> f64 {
        norm(sub(self.ends[0], self.ends[1]))
    }
    /// The plane through both faces at `d` from the edge.
    fn chamfer(&self, planes: &[Plane], d: f64) -> Plane {
        let n = unit(add(planes[self.planes[0]].n, planes[self.planes[1]].n, 1.0));
        Plane {
            n,
            o: dot(n, self.ends[0]) - d * (self.turn / 2.0).sin(),
        }
    }
    fn shares_corner(&self, other: &Edge) -> bool {
        self.ends
            .iter()
            .any(|a| other.ends.iter().any(|b| norm(sub(*a, *b)) < 1e-7))
    }
}

/// What a blend of `size` takes from the wedge at an edge where the normals turn by `turn`: the
/// area of its section, and how far that area's centroid is from the edge.
fn section(round: bool, turn: f64, size: f64) -> (f64, f64) {
    let (s, c) = (turn / 2.0).sin_cos();
    if !round {
        // the triangle of two setbacks at an angle of pi - turn
        return (size * size * s * c, 2.0 / 3.0 * size * s);
    }
    // the kite of the edge, the two contacts and the centre, less the ball's sector
    let t = size * s / c;
    let (kite, sector) = (size * t, size * size * turn / 2.0);
    let at_kite = (size / c + t * s) / 3.0;
    let at_sector = size / c - 2.0 * size * s / (1.5 * turn);
    let area = kite - sector;
    (area, (kite * at_kite - sector * at_sector) / area)
}

/// How far along the faces a blend of `size` reaches.
fn setback(round: bool, turn: f64, size: f64) -> f64 {
    if round {
        size * (turn / 2.0).tan()
    } else {
        size
    }
}

/// A convex solid by its drawn sizes, on its base plane at the origin.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Block(V3),
    /// A cone from `r` to `top` (0: pointed; `r`: a cylinder).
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

impl Shape {
    fn drawn(r: &mut Draw) -> Shape {
        match r.below(5) {
            0 => Shape::Block([r.size(), r.size(), r.size()]),
            1 => {
                let (base, h) = (r.size(), r.size());
                let top = match r.below(3) {
                    0 => 0.0,
                    1 => base,
                    _ => base * r.within(0.05, 0.95),
                };
                Shape::Cone { r: base, top, h }
            }
            2 => loop {
                let s = r.size();
                let c = [0; 4].map(|_| [0; 3].map(|_| s * r.within(-1.0, 1.0)));
                let t = Shape::Tetrahedron(c);
                // no needle or flake: the ball inside is at least a twentieth of the size
                let (v, a) = measure(&t.planes());
                if 3.0 * v / a > s / 20.0 {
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

    /// The planes round it, the base and the top last; none for a cone.
    fn planes(&self) -> Vec<Plane> {
        let caps = |h: f64| {
            [
                Plane {
                    n: [0.0, 0.0, -1.0],
                    o: 0.0,
                },
                Plane {
                    n: [0.0, 0.0, 1.0],
                    o: h,
                },
            ]
        };
        let walls = |p: &[[f64; 2]]| -> Vec<Plane> {
            (0..p.len())
                .map(|i| {
                    let (s, e) = (p[i], p[(i + 1) % p.len()]);
                    let n = unit([e[1] - s[1], s[0] - e[0], 0.0]);
                    Plane {
                        n,
                        o: n[0] * s[0] + n[1] * s[1],
                    }
                })
                .collect()
        };
        match self {
            Shape::Block([x, y, z]) => {
                let mut p = walls(&[[0.0, 0.0], [*x, 0.0], [*x, *y], [0.0, *y]]);
                p.extend(caps(*z));
                p
            }
            Shape::Prism { a, b, at, h } => {
                let mut p = walls(&Self::outline(*a, *b, at));
                p.extend(caps(*h));
                p
            }
            Shape::Tetrahedron(c) => (0..4)
                .map(|i| {
                    let [p, q, s] = [1, 2, 3].map(|k| c[(i + k) % 4]);
                    let n = unit(cross(sub(q, p), sub(s, p)));
                    let n = if dot(n, sub(c[i], p)) > 0.0 {
                        n.map(|x| -x)
                    } else {
                        n
                    };
                    Plane { n, o: dot(n, p) }
                })
                .collect(),
            Shape::Cone { .. } => Vec::new(),
        }
    }

    fn body(&self) -> Body {
        match self {
            Shape::Block(s) => make_box([0.0; 3], *s),
            Shape::Cone { r, top, h } if r == top => make_cylinder([0.0; 3], *r, *h),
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
}

/// A cone's rims as `[height, radius, turn, how the bisector into the solid runs outward]`.
fn rims(r: f64, top: f64, h: f64) -> Vec<[f64; 4]> {
    let lean = (r - top).atan2(h); // the side's normal rises by this
    let mut all = vec![[0.0, r, FRAC_PI_2 + lean]];
    if top > 0.0 {
        all.push([h, top, FRAC_PI_2 - lean]);
    }
    all.into_iter()
        // the bisector leans from the disc's normal (the axis) by half the turn
        .map(|[z, r, turn]| [z, r, turn, -(turn / 2.0).sin()])
        .collect()
}

#[derive(Clone, Debug)]
struct Case {
    shape: Shape,
    /// The edges blended, by the solid's planes' [`edges`] or a cone's [`rims`].
    picked: Vec<usize>,
    round: bool,
    size: f64,
    axis: V3,
    turn: f64,
    by: V3,
}

/// Whether a blend of `size` leaves each face a part of each of its sides.
fn has_room(planes: &[Plane], all: &[Edge], picked: &[usize], round: bool, size: f64) -> bool {
    let mut cut = planes.to_vec();
    for &e in picked {
        cut.push(all[e].chamfer(planes, setback(round, all[e].turn, size)));
    }
    let after = faces(&cut);
    all.iter().enumerate().all(|(n, e)| {
        let beyond = picked.iter().position(|&p| p == n);
        [0, 1].into_iter().all(|s| {
            let (own, other) = (e.planes[s], e.planes[1 - s]);
            let want = beyond.map_or(other, |p| planes.len() + p);
            let f = &after[own];
            f.iter().enumerate().any(|(k, &(a, side))| {
                side == want && norm(sub(a, f[(k + 1) % f.len()].0)) > 1e-6 * e.length()
            })
        })
    })
}

impl Case {
    fn drawn(n: u64) -> Case {
        let mut r = Draw(n.wrapping_mul(0x1234_5678_9abc_def1));
        let shape = Shape::drawn(&mut r);
        let round = r.below(2) == 0;
        let planes = shape.planes();
        let all = edges(&planes);
        let count = if let Shape::Cone { r, top, h } = shape {
            rims(r, top, h).len()
        } else {
            all.len()
        };
        let mut picked: Vec<usize> = match r.below(3) {
            0 => (0..count).collect(),
            1 => vec![r.below(u32::try_from(count).unwrap()) as usize],
            _ => (0..count).filter(|_| r.below(2) == 0).collect(),
        };
        if picked.is_empty() {
            picked.push(0);
        }
        let plain = !matches!(shape, Shape::Block(_) | Shape::Cone { .. });
        if round && plain && picked.len() < count {
            // no closed form for a corner of any angle with two rounds: keep rounds apart
            let mut apart: Vec<usize> = Vec::new();
            for e in picked {
                if apart.iter().all(|&o| !all[o].shares_corner(&all[e])) {
                    apart.push(e);
                }
            }
            picked = apart;
        }
        let limit = if let Shape::Cone { r, top, h } = shape {
            let rims = rims(r, top, h);
            let side = (r - top).hypot(h);
            let reach = |e: usize| setback(round, rims[e][2], 1.0);
            let along: f64 = picked.iter().map(|&e| reach(e)).sum();
            picked
                .iter()
                .map(|&e| rims[e][1] / reach(e))
                .fold(side / along, f64::min)
        } else {
            let (mut low, mut high) = (0.0, 100.0);
            for _ in 0..40 {
                let mid = 0.5 * (low + high);
                if has_room(&planes, &all, &picked, round, mid) {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            low
        };
        let size = limit * r.within(0.02, 0.9);
        let placed = r.below(2) == 0;
        let axis = [0; 3].map(|_| r.within(-1.0, 1.0));
        let far = [0.0, 10.0, 1000.0][r.below(3) as usize];
        Case {
            shape,
            picked,
            round,
            size,
            axis,
            turn: if placed { r.within(-PI, PI) } else { 0.0 },
            by: axis.map(|a| if placed { a * far } else { 0.0 }),
        }
    }

    fn family(&self) -> String {
        let kind = match &self.shape {
            Shape::Block(_) => "block",
            Shape::Cone { r, top, .. } if r == top => "cylinder",
            Shape::Cone { .. } => "cone",
            Shape::Tetrahedron(_) => "tetrahedron",
            Shape::Prism { .. } => "prism",
        };
        let way = if self.round { "round" } else { "chamfer" };
        format!("{kind} {way}")
    }

    /// The blended solid's volume, its faces, and the middles of the edges picked.
    fn wanted(&self) -> (f64, usize, Vec<V3>) {
        let size = self.size;
        if let Shape::Cone { r, top, h } = self.shape {
            let rims = rims(r, top, h);
            let whole = PI * h * (r * r + r * top + top * top) / 3.0;
            let off: f64 = self
                .picked
                .iter()
                .map(|&e| {
                    let [_, r, turn, out] = rims[e];
                    let (area, at) = section(self.round, turn, size);
                    TAU * (r + at * out) * area
                })
                .sum();
            // (a rim's middle depends on where its seam is: matched by height instead)
            let heights = self.picked.iter().map(|&e| [0.0, 0.0, rims[e][0]]);
            return (
                whole - off,
                1 + rims.len() + self.picked.len(),
                heights.collect(),
            );
        }
        let planes = self.shape.planes();
        let all = edges(&planes);
        let picked: Vec<Edge> = self.picked.iter().map(|&e| all[e]).collect();
        let middles = picked
            .iter()
            .map(|e| add(e.ends[0], sub(e.ends[1], e.ends[0]), 0.5))
            .collect();
        // how many picked edges end at each corner
        let mut corners: Vec<(V3, usize)> = Vec::new();
        for p in picked.iter().flat_map(|e| e.ends) {
            match corners.iter_mut().find(|c| norm(sub(c.0, p)) < 1e-7) {
                Some(c) => c.1 += 1,
                None => corners.push((p, 1)),
            }
        }
        let balls = corners.iter().filter(|c| c.1 == 3).count();
        let count = planes.len() + picked.len();
        if !self.round {
            let mut cut = planes.clone();
            cut.extend(picked.iter().map(|e| e.chamfer(&planes, size)));
            return (measure(&cut).0, count, middles);
        }
        let count = count + balls;
        let whole = measure(&planes).0;
        if let Shape::Block(_) = self.shape {
            let square = size * size * (1.0 - FRAC_PI_4);
            let mut off: f64 = picked.iter().map(|e| square * e.length()).sum();
            for &(_, k) in &corners {
                let cube = size.powi(3);
                off += match k {
                    // the two wedges' common part, taken off once
                    2 => -(5.0 / 3.0 - FRAC_PI_2) * cube,
                    // the three wedges end at the ball's cube, and the ball leaves an eighth of it
                    3 => (1.0 - PI / 6.0) * cube - 3.0 * size * square,
                    _ => 0.0,
                };
            }
            return (whole - off, count, middles);
        }
        if picked.len() == all.len() {
            let inset: Vec<Plane> = planes
                .iter()
                .map(|p| Plane {
                    n: p.n,
                    o: p.o - size,
                })
                .collect();
            let (v, a) = measure(&inset);
            let bend: f64 = edges(&inset)
                .iter()
                .map(|e| e.length() * e.turn / 2.0)
                .sum();
            let volume = v + a * size + bend * size * size + 4.0 / 3.0 * PI * size.powi(3);
            return (volume, count, middles);
        }
        let off: f64 = picked
            .iter()
            .map(|e| {
                let (area, at) = section(true, e.turn, size);
                let [m, n] = e.planes.map(|p| planes[p].n);
                let through = add(e.ends[0], unit(add(m, n, 1.0)), -at);
                let along = unit(sub(e.ends[1], e.ends[0]));
                // the length of the solid along the line through the section's centroid
                let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
                for (i, p) in planes.iter().enumerate() {
                    if e.planes.contains(&i) {
                        continue;
                    }
                    let (rate, room) = (dot(p.n, along), p.o - dot(p.n, through));
                    if rate > 1e-12 {
                        high = high.min(room / rate);
                    } else if rate < -1e-12 {
                        low = low.max(room / rate);
                    }
                }
                area * (high - low)
            })
            .sum();
        (whole - off, count, middles)
    }

    fn place(&self, b: &Body) {
        if self.turn == 0.0 {
            return;
        }
        let [x, y, z] = unit(self.axis);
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

/// `blend` called for `case` and held to its contract.
fn held(case: &Case) -> Result<(), Breach> {
    session::set_thread_fixes(solidcore::kernel::UpstreamFixes::NAMES.iter().copied()).unwrap();
    let (volume, count, middles) = case.wanted();
    let b = case.shape.body();
    let order = b.own_order();
    let turned = matches!(case.shape, Shape::Cone { .. });
    let picked: Vec<usize> = middles
        .iter()
        .map(|m| {
            (0..order.edges.len())
                .find(|&e| {
                    let at = b.edge_middle(&order, e).unwrap();
                    if turned {
                        // a rim, not the seam
                        (at[2] - m[2]).abs() < 1e-7
                    } else {
                        norm(sub(at, *m)) < 1e-6
                    }
                })
                .unwrap_or_else(|| panic!("no edge at {m:?} {case:?}"))
        })
        .collect();
    case.place(&b);
    b.check_solid()
        .unwrap_or_else(|e| panic!("the drawn solid is not one: {e} {case:?}"));
    let before = b.to_smb(false).unwrap();
    let kind = if case.round {
        Blend::Round
    } else {
        Blend::Chamfer
    };
    let sizes = vec![case.size; picked.len()];
    match blend(&b, kind, &picked, &sizes, &[], Corners::Filled) {
        Err(e) => {
            if b.to_smb(false).unwrap() != before {
                return breach("refusal", format!("the refused body changed ({e})"));
            }
            return breach("built", format!("refused: {e}"));
        }
        Ok(done) if done.dropped.contains(&true) => {
            return breach("built", format!("dropped {:?}", done.dropped));
        }
        Ok(_) => {}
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
    let accuracy = 1e-8;
    let got = b.volume(accuracy).unwrap();
    let off = (got - volume).abs() / volume;
    if off > 10.0 * accuracy {
        return breach("volume", format!("{got} for {volume}, off by {off:e}"));
    }
    let faces = b.counts().unwrap()[0];
    // a corner's ball may come as one face or, where it holds a pole, as three
    let split = faces.saturating_sub(count);
    let balls_split = case.round && split % 2 == 0 && split <= 2 * middles.len();
    if faces < count || (split > 0 && !balls_split) {
        return breach("faces", format!("{faces} for {count}"));
    }
    match b.to_record() {
        Ok(_) => Ok(()),
        Err(e) => breach("record", format!("the result has no record: {e}")),
    }
}

/// Cases below 250 that may break the contract, and the clause each breaks: none listed.
const KNOWN: &[(u64, &str)] = &[];

#[test]
#[ignore = "run by hand: main breaks it on known faults (issue 40116 and narrow faces)"]
fn blend_holds_its_contract_over_generated_convex_solids() {
    let asked = std::env::var("SOLIDCORE_BLEND_CASES").ok();
    let (from, to) = asked
        .as_deref()
        .unwrap_or("0..250")
        .split_once("..")
        .unwrap();
    let (from, to): (u64, u64) = (from.parse().unwrap(), to.parse().unwrap());
    let next = std::sync::atomic::AtomicU64::new(from);
    // by kind of solid and direction: held, broken
    let tally = std::sync::Mutex::new(std::collections::BTreeMap::<String, [u32; 2]>::new());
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
                        Ok(()) => 0,
                        Err(_) => 1,
                    };
                    tally.lock().unwrap().entry(case.family()).or_default()[slot] += 1;
                    if let Err(b) = r {
                        let line = format!("case {n}: {}: {}\n    {case:?}", b.clause, b.how);
                        broken.lock().unwrap().insert(n, (b.clause, line));
                    }
                })
                .unwrap();
        }
    });
    for (family, [held, broke]) in tally.into_inner().unwrap() {
        println!("{family}: {held} held, {broke} broke it");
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
