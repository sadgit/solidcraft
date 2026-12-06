//! solidcore's control nets ([`ControlNets`]): `solidcore_ops::surface_cvs::face_surface_net` on
//! the body's record, its answer copied into the interface's types.

use solidcore_ops::spline_nets::{self as plain_nets, Direction as OpsDirection, PlainNet};
use solidcore_ops::surface_cvs::{
    CreaseRun as OpsRun, Direction, FaceNet as OpsNet, GapTrend as OpsTrend, KnotCheck as OpsKnots, KnotSkip as OpsSkip, NetCheck as OpsCheck,
    NetRefusal, RemovedKnot as OpsRemoved, face_net_check, face_surface_net,
};
use solidcraft_kernel_api::nets::{
    CreaseRun, GapLaw, GapOutlier, GapTrend, KnotCheck, KnotSkip, NearPair, NetCheck, NetDirection, RemovedKnot, RunGap,
};
use solidcraft_kernel_api::nets::{NetFit, SplineNet};
use solidcraft_kernel_api::{ControlNets, FaceNet, NetRefused};

use super::Solidcore;
use crate::body::Body;

/// The interface's words for solidcore's refusal.
fn refused(r: NetRefusal) -> NetRefused {
    match r {
        NetRefusal::NoFace { face, faces } => NetRefused::NoFace { face, faces },
        NetRefusal::NotSpline { kind } => NetRefused::NotSpline { kind },
        NetRefusal::TooLarge { count, max } => NetRefused::TooLarge { count, max },
        NetRefusal::Trimmed => NetRefused::Trimmed,
        NetRefusal::Periodic => NetRefused::Periodic,
        NetRefusal::Unclamped => NetRefused::Unclamped,
        NetRefusal::Unreadable => NetRefused::Unreadable,
    }
}

/// solidcore's net as the interface's.
fn face_net(read: OpsNet) -> FaceNet {
    let editable = read.edit_refusal().map_or(Ok(()), |r| Err(refused(r)));
    let net = read.net;
    FaceNet {
        rational: read.rational,
        trimmed: read.trimmed,
        same_sense: read.same_sense,
        degree: net.degree,
        count: [net.rows, net.cols],
        knots: net.knots,
        clamped: net.clamped,
        periodic: net.periodic,
        domain: net.domain,
        points: net.points,
        weights: read.rational.then_some(net.weights),
        ties: net.ties.into_iter().map(|g| g.into_iter().map(|(i, j)| [i, j]).collect()).collect(),
        editable,
    }
}

/// solidcore's crease run as the interface's.
fn crease(r: OpsRun) -> CreaseRun {
    CreaseRun {
        direction: if r.direction == Direction::V { NetDirection::V } else { NetDirection::U },
        lines: r.lines,
        run: r.run,
        gaps: r.gaps.into_iter().map(|g| RunGap { index: g.index, position: g.position, gap: g.gap }).collect(),
        law: GapLaw {
            trend: match r.law.trend {
                OpsTrend::Steady => GapTrend::Steady,
                OpsTrend::Rising => GapTrend::Rising,
                OpsTrend::Falling => GapTrend::Falling,
                OpsTrend::Turning => GapTrend::Turning,
            },
            start: r.law.start,
            end: r.law.end,
            hard: r.law.hard,
        },
        outliers: r
            .outliers
            .into_iter()
            .map(|o| GapOutlier {
                index: o.index,
                point: [o.point.0, o.point.1],
                gap: o.gap,
                law_gap: o.law_gap,
                off: o.off,
                along: o.along,
                across: o.across,
                along_run: o.along_run,
            })
            .collect(),
        turns: r.turns,
        parameter: r.parameter,
        multiplicity: r.multiplicity,
        midpoint: [r.midpoint.x, r.midpoint.y, r.midpoint.z],
    }
}

/// solidcore's knot check as the interface's.
fn knots(k: OpsKnots) -> KnotCheck {
    let removed = |v: Vec<OpsRemoved>| -> Vec<RemovedKnot> { v.into_iter().map(|r| RemovedKnot { value: r.value, times: r.times }).collect() };
    match k {
        OpsKnots::Removable { removed: [u, v], count, bound } => KnotCheck::Removable { removed: [removed(u), removed(v)], count, bound },
        OpsKnots::NoneRemovable => KnotCheck::NoneRemovable,
        OpsKnots::Skipped(why) => KnotCheck::Skipped(match why {
            OpsSkip::Rational => KnotSkip::Rational,
            OpsSkip::Unclamped => KnotSkip::Unclamped,
            OpsSkip::Tolerance => KnotSkip::Tolerance,
            OpsSkip::PastTolerance => KnotSkip::PastTolerance,
            OpsSkip::Failed => KnotSkip::Failed,
        }),
    }
}

/// solidcore's net check as the interface's.
fn net_check(c: OpsCheck) -> NetCheck {
    let f = c.findings;
    NetCheck {
        net: face_net(c.net),
        spacing: f.spacing,
        near_limit: f.near_limit,
        crease_limit: f.crease_limit,
        near: f
            .near
            .into_iter()
            .map(|p| NearPair {
                a: [p.a.0, p.a.1],
                b: [p.b.0, p.b.1],
                distance: p.distance,
                midpoint: [p.midpoint.x, p.midpoint.y, p.midpoint.z],
                join_bound: p.join_bound,
            })
            .collect(),
        near_truncated: f.near_truncated,
        creases: f.creases.into_iter().map(crease).collect(),
        knots: knots(c.knots),
    }
}

/// The interface's net as solidcore's plain net.
fn ops_net(n: &SplineNet) -> PlainNet {
    PlainNet { degree: n.degree, knots: n.knots.clone(), rows: n.count[0], cols: n.count[1], points: n.points.clone() }
}

/// solidcore's plain net as the interface's.
fn api_net(n: PlainNet) -> SplineNet {
    SplineNet { degree: n.degree, count: [n.rows, n.cols], knots: n.knots, points: n.points }
}

fn ops_direction(d: NetDirection) -> OpsDirection {
    match d {
        NetDirection::U => OpsDirection::U,
        NetDirection::V => OpsDirection::V,
    }
}

/// solidcore-ops' refusal of a net operation: an argument it checked first is a bad net, the
/// rest the kernel's words.
fn net_refused(e: solidcore_ops::Error) -> NetRefused {
    match e {
        solidcore_ops::Error::Argument => NetRefused::BadNet,
        other => NetRefused::Kernel(other.to_string()),
    }
}

/// `f` under the kernel guard: a panic in it is the kernel's internal error, logged by the guard.
fn guarded<T>(what: &'static str, f: impl FnOnce() -> solidcore_ops::Result<T>) -> Result<T, NetRefused> {
    crate::guard(what, || Ok(f())).map_err(|e| NetRefused::Kernel(e.to_string()))?.map_err(net_refused)
}

impl ControlNets for Solidcore {
    fn net_eval(&self, net: &SplineNet, at: &[[f64; 2]]) -> Result<Vec<[[f64; 3]; 3]>, NetRefused> {
        guarded("control net evaluation", || plain_nets::eval(&ops_net(net), at))
    }

    fn net_refine(&self, net: &SplineNet, along: NetDirection, knots: &[f64]) -> Result<SplineNet, NetRefused> {
        guarded("control net refinement", || plain_nets::refine(&ops_net(net), ops_direction(along), knots)).map(api_net)
    }

    fn net_split(&self, net: &SplineNet, along: NetDirection, at: f64) -> Result<(SplineNet, SplineNet), NetRefused> {
        guarded("control net split", || plain_nets::split(&ops_net(net), ops_direction(along), at)).map(|(a, b)| (api_net(a), api_net(b)))
    }

    fn net_fit(&self, guide: &SplineNet, fit: &NetFit<'_>) -> Result<SplineNet, NetRefused> {
        guarded("control net fit", || plain_nets::fit_held(&ops_net(guide), fit.samples, fit.params[0], fit.params[1], fit.held[0], fit.held[1]))
            .map(api_net)
    }

    fn net_distances(&self, net: &SplineNet, points: &[[f64; 3]]) -> Result<Vec<f64>, NetRefused> {
        guarded("control net distances", || plain_nets::distances(&ops_net(net), points))
    }

    fn sheet_of_nets(&self, nets: &[SplineNet], tolerance: f64) -> Result<(Body, usize), NetRefused> {
        let plain: Vec<PlainNet> = nets.iter().map(ops_net).collect();
        let (record, open) = guarded("sheet of control nets", || plain_nets::sheet(&plain, tolerance))?;
        let body = Body::from_record(record).map_err(|e| NetRefused::Kernel(e.to_string()))?;
        Ok((body, open.len()))
    }

    fn face_net(&self, body: &Body, face: usize, max_points: usize) -> Result<FaceNet, NetRefused> {
        if body.is_mesh() {
            return Err(NetRefused::NoRecord);
        }
        // A panic in the kernel's reading is its internal error, logged by the guard: the face
        // reads as unreadable.
        let read = crate::guard("control net", || Ok(face_surface_net(body.record(), face, max_points))).map_err(|_| NetRefused::Unreadable)?;
        read.map(face_net).map_err(refused)
    }

    fn check_net(&self, body: &Body, face: usize, max_points: usize, tolerance: f64) -> Result<NetCheck, NetRefused> {
        if body.is_mesh() {
            return Err(NetRefused::NoRecord);
        }
        let read = crate::guard("control net check", || Ok(face_net_check(body.record(), face, max_points, tolerance)))
            .map_err(|_| NetRefused::Unreadable)?;
        read.map(net_check).map_err(refused)
    }
}

#[cfg(test)]
mod tests {
    use solidcore_record::Vec3;
    use solidcraft_kernel_api::nets::MAX_NET_POINTS;
    use solidcraft_kernel_api::{ControlNets, NetRefused};

    use crate::backend::Solidcore;

    /// A box's faces are planes: each is refused by its kind, and a face past the six by its
    /// index; a mesh body has no exact face to read.
    #[test]
    fn a_box_face_is_no_spline_and_a_mesh_has_no_record() {
        let b = crate::box_solid(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(Solidcore.face_net(&b, 0, MAX_NET_POINTS), Err(NetRefused::NotSpline { kind: "plane" }));
        assert_eq!(Solidcore.face_net(&b, 6, MAX_NET_POINTS), Err(NetRefused::NoFace { face: 6, faces: 6 }));
        let points = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)];
        let mesh = crate::mesh_body(&points, &[[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]]).unwrap();
        assert_eq!(Solidcore.face_net(&mesh, 0, MAX_NET_POINTS), Err(NetRefused::NoRecord));
        // the check refuses as the read does
        assert_eq!(Solidcore.check_net(&b, 0, MAX_NET_POINTS, 0.2), Err(NetRefused::NotSpline { kind: "plane" }));
        assert_eq!(Solidcore.check_net(&b, 9, MAX_NET_POINTS, f64::NAN), Err(NetRefused::NoFace { face: 9, faces: 6 }));
        assert_eq!(Solidcore.check_net(&mesh, 0, MAX_NET_POINTS, 0.2), Err(NetRefused::NoRecord));
    }
}
