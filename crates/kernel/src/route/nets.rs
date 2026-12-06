//! The router's control nets ([`solidcraft_kernel_api::ControlNets`]), as
//! `solidcraft_kernel::nets`: the control net of the B-spline surface a face lies on, for a client
//! to show, and the findings on it for a client's hints.

use solidcraft_kernel_api::{ControlNets, OpKind};

pub use solidcraft_kernel_api::nets::{
    CreaseRun, FaceNet, GapLaw, GapOutlier, GapTrend, KnotCheck, KnotSkip, MAX_NET_POINTS, NearPair, NetCheck, NetDirection, NetFit, NetRefused,
    RemovedKnot, RunGap, SplineNet,
};

use super::{Which, which};
use crate::backend::Solidcore;

/// The control net of the B-spline surface face `face` of `body` lies on (its index in the body's
/// record), at most `max_points` points ([`MAX_NET_POINTS`] for a client to draw).
///
/// # Errors
/// [`NetRefused`]: no such face, a face not on a B-spline surface of its own, a net of more than
/// `max_points` points, a mesh body, a surface the kernel does not read.
pub fn face_net(body: &crate::Body, face: usize, max_points: usize) -> Result<FaceNet, NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.face_net(body, face, max_points),
    }
}

/// The findings on the control net of the B-spline surface face `face` of `body` lies on: nearly
/// coincident control points, uneven crease runs, and the knots that can be removed within
/// `tolerance` with the kernel's certified bound.
///
/// # Errors
/// As [`face_net`].
pub fn check_net(body: &crate::Body, face: usize, max_points: usize, tolerance: f64) -> Result<NetCheck, NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.check_net(body, face, max_points, tolerance),
    }
}

/// The point and first derivatives of `net` at each `(u, v)` of `at` ([`ControlNets::net_eval`]).
///
/// # Errors
/// [`NetRefused::BadNet`] for a net the kernel does not take; its refusal otherwise.
pub fn net_eval(net: &SplineNet, at: &[[f64; 2]]) -> Result<Vec<[[f64; 3]; 3]>, NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.net_eval(net, at),
    }
}

/// `net` with `knots` inserted along `along` ([`ControlNets::net_refine`]).
///
/// # Errors
/// As [`net_eval`].
pub fn net_refine(net: &SplineNet, along: NetDirection, knots: &[f64]) -> Result<SplineNet, NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.net_refine(net, along, knots),
    }
}

/// `net` split at `at` along `along` ([`ControlNets::net_split`]).
///
/// # Errors
/// As [`net_eval`].
pub fn net_split(net: &SplineNet, along: NetDirection, at: f64) -> Result<(SplineNet, SplineNet), NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.net_split(net, along, at),
    }
}

/// `guide` fitted to `fit` with its held rows and columns kept ([`ControlNets::net_fit`]).
///
/// # Errors
/// As [`net_eval`].
pub fn net_fit(guide: &SplineNet, fit: &NetFit<'_>) -> Result<SplineNet, NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.net_fit(guide, fit),
    }
}

/// How far each of `points` is from `net` ([`ControlNets::net_distances`]).
///
/// # Errors
/// As [`net_eval`].
pub fn net_distances(net: &SplineNet, points: &[[f64; 3]]) -> Result<Vec<f64>, NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.net_distances(net, points),
    }
}

/// One surface body of the faces of `nets`, sewn at `tolerance` ([`ControlNets::sheet_of_nets`]).
///
/// # Errors
/// As [`net_eval`].
pub fn sheet_of_nets(nets: &[SplineNet], tolerance: f64) -> Result<(crate::Body, usize), NetRefused> {
    match which(OpKind::ControlNets) {
        Which::Solidcore => Solidcore.sheet_of_nets(nets, tolerance),
    }
}
