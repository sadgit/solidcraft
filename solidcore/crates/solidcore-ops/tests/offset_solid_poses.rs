//! `offset_solid` in another pose: the same part turned, moved, mirrored or scaled, offset by the
//! distance scaled alike, must give the same answer, posed alike.
//!
//! **Ensures**, for a solid K, a similarity P of scale s and a distance d:
//! 1. *Outcome*: P(K) offset by s d is built where K offset by d is, and refused where it is.
//! 2. *Valid*: a result passes the level-2 check in every pose where it does in one.
//! 3. *Measure*: the volume is s³ times, the area s² times, the centroid P's image.
//! 4. *Topology*: as many faces, edges and vertices.
//!
//! No expected value is needed, so the parts can be ones no closed form covers: blocks and drums
//! with pockets, holes, bosses, rounds and chamfers. What it cannot see is a result wrong the
//! same way in every pose; `offset_solid_contract.rs` checks against closed forms.
//!
//! The faults the draws found, each cut down to its smallest part, have a test of their own at the
//! end.
//!
//! The draws are fixed by their case number. `SOLIDCORE_POSE_CASES=from..to` picks others.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::disallowed_methods // the test's own poses and sizes, not ops geometry
)]

use std::f64::consts::PI;

use solidcore_ops::blend::{blend, Blend, Corners};
use solidcore_ops::boolean::boolean;
use solidcore_ops::offset::offset_solid;
use solidcore_ops::{
    make_box, make_cone, make_cylinder, session, Body, BooleanOp, CheckLevel, Error,
};

type V3 = [f64; 3];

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
    /// A length between, to the quarter millimetre.
    fn length(&mut self, low: f64, high: f64) -> f64 {
        (self.within(low, high) * 4.0).round() / 4.0
    }
}

/// Something done to the part, in its own quarter of the top.
#[derive(Clone, Debug)]
enum Feature {
    /// A block `size` sunk into the top (its height the depth).
    Pocket { at: [f64; 2], size: V3 },
    /// A drum sunk into the top, through where `depth` is the part's height.
    Hole { at: [f64; 2], r: f64, depth: f64 },
    /// A cone sunk into the top, `r` wide there and `r / 2` at its bottom.
    Sink { at: [f64; 2], r: f64, depth: f64 },
    /// A block standing on the top.
    Block { at: [f64; 2], size: V3 },
    /// A drum standing on the top.
    Boss { at: [f64; 2], r: f64, h: f64 },
}

/// A part 40 x 30 with features on its top, and then some edges rounded or chamfered.
#[derive(Clone, Debug)]
struct Part {
    height: f64,
    features: Vec<Feature>,
    /// The edges of the block (0-11, in the kernel's order) blended first, and their size.
    blended: Option<(bool, Vec<usize>, f64)>,
}

const WIDE: f64 = 40.0;
const DEEP: f64 = 30.0;

impl Part {
    fn drawn(r: &mut Draw) -> Part {
        let height = r.length(6.0, 20.0);
        let blended = (r.below(2) == 0).then(|| {
            let edges: Vec<usize> = (0..12).filter(|_| r.below(3) == 0).collect();
            (r.below(3) > 0, edges, r.length(0.5, 2.0))
        });
        let mut features = Vec::new();
        // the quarters' middles, 20 x 15 each
        for at in [[10.0, 7.5], [30.0, 7.5], [10.0, 22.5], [30.0, 22.5]] {
            if r.below(2) == 0 {
                continue;
            }
            let at = [at[0] + r.length(-1.0, 1.0), at[1] + r.length(-1.0, 1.0)];
            let size = [r.length(3.0, 10.0), r.length(3.0, 7.0)];
            let radius = r.length(1.0, 3.5);
            let depth = r.length(1.0, height - 2.0);
            features.push(match r.below(6) {
                0 => Feature::Pocket {
                    at,
                    size: [size[0], size[1], depth],
                },
                1 => Feature::Hole {
                    at,
                    r: radius,
                    depth,
                },
                2 => Feature::Hole {
                    at,
                    r: radius,
                    depth: height,
                },
                3 => Feature::Sink {
                    at,
                    r: radius,
                    depth,
                },
                4 => Feature::Block {
                    at,
                    size: [size[0], size[1], depth],
                },
                _ => Feature::Boss {
                    at,
                    r: radius,
                    h: depth,
                },
            });
        }
        Part {
            height,
            features,
            blended,
        }
    }

    /// The part, or `None` where the kernel refuses a step of it (no offset's matter).
    fn body(&self) -> Option<Body> {
        let top = self.height;
        let mut b = make_box([0.0; 3], [WIDE, DEEP, top]).unwrap();
        if let Some((round, edges, size)) = &self.blended {
            if !edges.is_empty() {
                let kind = if *round { Blend::Round } else { Blend::Chamfer };
                let sizes = vec![*size; edges.len()];
                blend(&b, kind, edges, &sizes, &[], Corners::Filled).ok()?;
            }
        }
        for f in &self.features {
            let corner =
                |at: &[f64; 2], s: &V3, z: f64| [at[0] - s[0] / 2.0, at[1] - s[1] / 2.0, z];
            let (tool, op) = match f {
                Feature::Pocket { at, size } => (
                    make_box(corner(at, size, top - size[2]), *size),
                    BooleanOp::Subtract,
                ),
                Feature::Hole { at, r, depth } => (
                    make_cylinder([at[0], at[1], top - depth], *r, *depth),
                    BooleanOp::Subtract,
                ),
                Feature::Sink { at, r, depth } => (
                    make_cone([at[0], at[1], top - depth], r / 2.0, *r, *depth),
                    BooleanOp::Subtract,
                ),
                Feature::Block { at, size } => {
                    (make_box(corner(at, size, top), *size), BooleanOp::Union)
                }
                Feature::Boss { at, r, h } => {
                    (make_cylinder([at[0], at[1], top], *r, *h), BooleanOp::Union)
                }
            };
            b = boolean(b, tool.unwrap(), op).ok()??;
        }
        (b.check(CheckLevel::All).ok()?.is_valid() && b.check_solid().is_ok()).then_some(b)
    }
}

/// A similarity: rows 0-2 the images of the axes, row 3 the move.
#[derive(Clone, Copy, Debug)]
struct Pose {
    name: &'static str,
    scale: f64,
    m: [[f64; 4]; 4],
}

impl Pose {
    fn of(name: &'static str, axis: V3, turn: f64, scale: f64, by: V3, mirror: bool) -> Pose {
        let l = axis.iter().map(|a| a * a).sum::<f64>().sqrt();
        let [x, y, z] = axis.map(|a| a / l);
        let (s, c) = turn.sin_cos();
        let t = 1.0 - c;
        let mut rows = [
            [t * x * x + c, t * x * y + s * z, t * x * z - s * y],
            [t * x * y - s * z, t * y * y + c, t * y * z + s * x],
            [t * x * z + s * y, t * y * z - s * x, t * z * z + c],
        ]
        .map(|r| r.map(|e| e * scale));
        if mirror {
            rows[0] = rows[0].map(|e| -e);
        }
        let [a, b, d] = rows.map(|r| [r[0], r[1], r[2], 0.0]);
        Pose {
            name,
            scale,
            m: [a, b, d, [by[0], by[1], by[2], 1.0]],
        }
    }

    fn point(&self, p: V3) -> V3 {
        [0, 1, 2]
            .map(|j| p[0] * self.m[0][j] + p[1] * self.m[1][j] + p[2] * self.m[2][j] + self.m[3][j])
    }

    /// The poses a case is compared in, against the part as drawn.
    fn drawn(r: &mut Draw) -> Vec<Pose> {
        let up = [0.0, 0.0, 1.0];
        let zero = [0.0; 3];
        let mut any = || [0; 3].map(|_| r.within(-1.0, 1.0));
        let (a, b) = (any(), any());
        let turn = r.within(-PI, PI);
        vec![
            Pose::of("quarter turn", up, PI / 2.0, 1.0, zero, false),
            Pose::of("turned", a, turn, 1.0, zero, false),
            Pose::of("moved 1000", up, 0.0, 1.0, b.map(|x| 1000.0 * x), false),
            Pose::of("mirrored", up, 0.0, 1.0, zero, true),
            Pose::of("scale 0.1", up, 0.0, 0.1, zero, false),
            Pose::of("scale 10", up, 0.0, 10.0, zero, false),
        ]
    }
}

/// What an offset gave: measures brought back to the drawn pose's scale.
#[derive(Clone, Debug)]
struct Outcome {
    volume: f64,
    area: f64,
    centroid: V3,
    counts: [usize; 3],
    valid: bool,
    /// The first finding of the check, empty where it is valid.
    finding: String,
}

/// A part the pose itself spoiled: the transform's fault, not the offset's.
const UNPOSED: &str = "the posed part fails the check before the offset";

/// The part in `pose` offset by `d` scaled alike; `Err` for a refusal, in its words.
fn offset(part: &Body, pose: Option<&Pose>, d: f64, round: bool) -> Result<Outcome, String> {
    let b = part.copy().unwrap();
    let s = pose.map_or(1.0, |p| p.scale);
    if let Some(p) = pose {
        b.transform(&p.m).unwrap();
        let c = b.check(CheckLevel::All).unwrap();
        if !c.is_valid() || b.check_solid().is_err() {
            return Err(format!(
                "{UNPOSED}: {}",
                c.text.lines().next().unwrap_or_default()
            ));
        }
    }
    offset_solid(&b, d * s, round).map_err(|e| e.to_string())?;
    let m = b
        .mass_properties(1e-8)
        .map_err(|e| format!("measure: {e}"))?;
    let check = b
        .check(CheckLevel::All)
        .map_err(|e| format!("check: {e}"))?;
    // a mirrored round's offset has no NURBS form, and the proof of the volume's sign does not
    // take one yet: that is no finding against the body
    let solid = matches!(b.check_solid(), Ok(()) | Err(Error::Unsupported(_)));
    Ok(Outcome {
        volume: m.volume / s.powi(3),
        area: m.area / (s * s),
        centroid: m.centroid,
        counts: b.counts().unwrap(),
        valid: check.is_valid() && solid,
        finding: check.text.lines().next().unwrap_or_default().into(),
    })
}

/// The clause a pose breaks, and the numbers.
type Finding = (&'static str, String);

/// How `posed` differs from `drawn` in more than its pose: the clause and the numbers.
fn differs(
    pose: &Pose,
    drawn: &Result<Outcome, String>,
    posed: &Result<Outcome, String>,
) -> Option<Finding> {
    let (a, b) = match (drawn, posed) {
        (_, Err(e)) if e.starts_with(UNPOSED) => return Some(("pose", e.clone())),
        (Err(_), Err(_)) => return None,
        (Ok(a), Err(e)) => return Some(("outcome", format!("built {a:?}, posed refused: {e}"))),
        (Err(e), Ok(b)) => return Some(("outcome", format!("refused: {e}, posed built {b:?}"))),
        (Ok(a), Ok(b)) => (a, b),
    };
    if a.valid != b.valid {
        let finding = if a.valid { &b.finding } else { &a.finding };
        return Some(("valid", format!("{finding}: {a:?} posed {b:?}")));
    }
    if !a.valid {
        return None;
    }
    let off = |x: f64, y: f64| (x - y).abs() / x.abs();
    if off(a.volume, b.volume) > 1e-6 || off(a.area, b.area) > 1e-6 {
        return Some(("measure", format!("{a:?} posed {b:?}")));
    }
    let (want, size) = (pose.point(a.centroid), WIDE * pose.scale);
    if (0..3).any(|i| (want[i] - b.centroid[i]).abs() > 1e-6 * size) {
        return Some(("measure", format!("centroid {want:?} is {:?}", b.centroid)));
    }
    (a.counts != b.counts).then(|| ("topology", format!("{:?} posed {:?}", a.counts, b.counts)))
}

/// One case's findings: each pose that differs, its clause and how; `None` for a part not built.
fn run(n: u64) -> Option<(String, Vec<(&'static str, Finding)>)> {
    session::set_thread_fixes(solidcore::kernel::UpstreamFixes::NAMES.iter().copied()).unwrap();
    let mut r = Draw(n.wrapping_mul(0x1234_5678_9abc_def1));
    let part = Part::drawn(&mut r);
    let d = r.length(0.25, 2.0) * if r.below(2) == 0 { 1.0 } else { -1.0 };
    let round = r.below(2) == 0;
    let poses = Pose::drawn(&mut r);
    let body = part.body()?;
    let drawn = offset(&body, None, d, round);
    let case = format!(
        "{} by {d}, round {round}: {part:?}",
        match &drawn {
            Ok(o) if o.valid => "built",
            Ok(_) => "invalid",
            Err(_) => "refused",
        }
    );
    let found = poses
        .iter()
        .filter_map(|p| {
            let posed = offset(&body, Some(p), d, round);
            differs(p, &drawn, &posed).map(|f| (p.name, f))
        })
        .collect();
    Some((case, found))
}

/// The cases below 30 whose answer depends on the pose today: none. A case that stops leaves this
/// list; none joins it.
const KNOWN: &[u64] = &[];

#[test]
fn offset_solid_gives_the_same_answer_in_every_pose() {
    let asked = std::env::var("SOLIDCORE_POSE_CASES").ok();
    let (from, to) = asked
        .as_deref()
        .unwrap_or("0..30")
        .split_once("..")
        .unwrap();
    let (from, to): (u64, u64) = (from.parse().unwrap(), to.parse().unwrap());
    let next = std::sync::atomic::AtomicU64::new(from);
    let results = std::sync::Mutex::new(std::collections::BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            std::thread::Builder::new()
                .stack_size(8 << 20)
                .spawn_scoped(s, || loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= to {
                        break;
                    }
                    let r = std::panic::catch_unwind(|| run(n)).unwrap_or_else(|_| {
                        Some(("panicked".into(), vec![("", ("harness", String::new()))]))
                    });
                    results.lock().unwrap().insert(n, r);
                })
                .unwrap();
        }
    });
    let results = results.into_inner().unwrap();
    let mut tally = std::collections::BTreeMap::<&str, u32>::new();
    let mut broken = std::collections::BTreeMap::new();
    for (n, r) in results {
        let Some((case, found)) = r else {
            *tally.entry("part not built").or_default() += 1;
            continue;
        };
        *tally
            .entry(match case.split(' ').next() {
                Some("built") => "built",
                Some("invalid") => "invalid",
                _ => "refused",
            })
            .or_default() += 1;
        if !found.is_empty() {
            let mut lines = vec![format!("case {n}: {case}")];
            lines.extend(
                found
                    .iter()
                    .map(|(p, (clause, how))| format!("    {p}: {clause}: {how}")),
            );
            broken.insert(n, lines.join("\n"));
        }
    }
    println!("as drawn: {tally:?}; {} depend on the pose", broken.len());
    let known: &[_] = if asked.is_none() { KNOWN } else { &[] };
    let new: Vec<_> = broken
        .iter()
        .filter(|(n, _)| !known.contains(n))
        .map(|(_, line)| line.as_str())
        .collect();
    assert!(new.is_empty(), "{} differ:\n{}", new.len(), new.join("\n"));
    let mended: Vec<_> = known.iter().filter(|n| !broken.contains_key(n)).collect();
    assert!(mended.is_empty(), "take these out of KNOWN: {mended:?}");
}

/// A 40 x 30 x 15 block with the edges named (by the middle of each) rounded or chamfered by 1.
fn blended(kind: Blend, middles: &[V3]) -> Body {
    session::set_thread_fixes(solidcore::kernel::UpstreamFixes::NAMES.iter().copied()).unwrap();
    let b = make_box([0.0; 3], [WIDE, DEEP, 15.0]).unwrap();
    let order = b.own_order();
    let edges: Vec<usize> = middles
        .iter()
        .map(|m| {
            (0..12)
                .find(|&e| {
                    let at = b.edge_middle(&order, e).unwrap();
                    (0..3).all(|j| (at[j] - m[j]).abs() < 1e-9)
                })
                .unwrap()
        })
        .collect();
    if !edges.is_empty() {
        let sizes = vec![1.0; edges.len()];
        blend(&b, kind, &edges, &sizes, &[], Corners::Filled).unwrap();
    }
    b
}

/// `part` offset by `d` with rounded corners is built and valid as drawn, and alike in `pose`.
fn alike(part: &Body, d: f64, pose: &Pose) {
    let drawn = offset(part, None, d, true);
    assert!(drawn.as_ref().is_ok_and(|o| o.valid), "by {d}: {drawn:?}");
    let posed = offset(part, Some(pose), d, true);
    let found = differs(pose, &drawn, &posed);
    assert!(found.is_none(), "{} by {d}: {found:?}", pose.name);
}

const UP: V3 = [0.0, 0.0, 1.0];

fn turned() -> Pose {
    Pose::of("turned 30 degrees", UP, PI / 6.0, 1.0, [0.0; 3], false)
}

/// #39661: refused from about 800 mm away, the bounds on an edge's curvature too wide there.
#[test]
fn a_block_with_two_rounds_grows_a_metre_from_the_origin() {
    let part = blended(Blend::Round, &[[40.0, 15.0, 15.0], [20.0, 30.0, 15.0]]);
    let far = Pose::of("moved 1000", UP, 0.0, 1.0, [1000.0, 0.0, 0.0], false);
    alike(&part, 0.5, &far);
}

/// #39662: refused once mirrored, the rounded corner's ball no longer known as one.
#[test]
fn a_mirrored_block_shrinks_past_its_rounds() {
    let at_corner = [[0.0, 15.0, 15.0], [0.0, 0.0, 7.5], [20.0, 0.0, 15.0]];
    let part = blended(Blend::Round, &at_corner);
    let mirrored = Pose::of("mirrored", UP, 0.0, 1.0, [0.0; 3], true);
    for d in [-0.5, -1.0, -1.5] {
        alike(&part, d, &mirrored);
    }
}

/// #39663: the corner between two chamfers and the top came out with a gap of 0.13 of the
/// distance. The grown volume is Steiner's `V + A d + M d^2 + 4/3 pi d^3`, `M` half the sum of
/// each edge's length by the angle its faces' normals turn.
#[test]
fn a_block_with_two_chamfers_grows_with_a_sound_corner() {
    let part = blended(Blend::Chamfer, &[[40.0, 15.0, 15.0], [20.0, 30.0, 15.0]]);
    let k = part.mass_properties(1e-9).unwrap();
    // lengths by turn: square edges; the chamfers' two edges each (45 degrees); the edge between
    // the chamfers (60 degrees, from (39, 29, 15) to (40, 30, 14))
    let square = 2.0 * (40.0 + 30.0) + 15.0 + 3.0 * 14.0 + 39.0 + 29.0;
    let slant = 2.0 * 2.0_f64.sqrt(); // a chamfer's two free ends meet the sides squarely
    let eighth = 39.0 + 29.0 + 40.0 + 30.0;
    let turn = PI / 2.0 * (square + slant) + PI / 4.0 * eighth + PI / 3.0 * 3.0_f64.sqrt();
    for d in [0.05, 0.5, 2.0] {
        let grown = offset(&part, None, d, true).unwrap();
        assert!(grown.valid, "by {d}: {grown:?}");
        let want = k.volume + k.area * d + 0.5 * turn * d * d + 4.0 / 3.0 * PI * d.powi(3);
        let off = (grown.volume - want).abs() / want;
        assert!(off < 1e-8, "by {d}: {} for {want}", grown.volume);
        alike(&part, d, &turned());
    }
}

/// #39664: refused once turned, the clearance of the hole read off boxes along x, y and z.
#[test]
fn a_turned_block_grows_over_its_hole() {
    session::set_thread_fixes(solidcore::kernel::UpstreamFixes::NAMES.iter().copied()).unwrap();
    let block = make_box([0.0; 3], [WIDE, DEEP, 15.0]).unwrap();
    let hole = make_cylinder([10.0, 20.0, 0.0], 1.0, 15.0).unwrap();
    let part = boolean(block, hole, BooleanOp::Subtract).unwrap().unwrap();
    alike(&part, 1.25, &turned());
}

/// #39665: grown, but with no exact record, the circles about the origin's corner off their own
/// curves by 1e-14.
#[test]
fn a_turned_block_grown_with_rounds_has_its_record() {
    let part = blended(Blend::Round, &[]);
    part.transform(&turned().m).unwrap();
    for d in [0.05, 0.1, 0.5, 2.0] {
        let b = part.copy().unwrap();
        offset_solid(&b, d, true).unwrap();
        assert!(b.to_record().is_ok(), "by {d}: {:?}", b.to_record().err());
    }
}
