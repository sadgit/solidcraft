//! SolidCraft chines: the crease of a B-spline face made a real one from a stated intent.
//!
//! A designer draws a hard chine that softens along its length. By hand it ends up as two nearly
//! coincident rows of the control net, which make a crease that is neither sharp nor smooth: the
//! surface turns through a tiny space, and thickening or printing fails on it. [`chine`] takes the
//! intent instead (where the chine runs across the face, where along its run it is sharp, how its
//! setback grows outside that range, and optionally a section it must still meet exactly) and
//! builds untrimmed B-spline faces that share their edges exactly: two faces meeting on a real
//! crease where it is sharp, a blend between them where it fades.
//!
//! The chine's own maths (the corner, the setback and match laws, the sections, the fold check)
//! is here, on plain values. Every surface operation (evaluating, refining, splitting and fitting
//! a net, measuring a distance to it, making faces of nets) is the kernel's, reached through
//! `kernel-api`'s [`ControlNets`](solidcraft_kernel_api::ControlNets) only.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod build;
pub mod law;
pub mod spec;

pub use build::{ChineReport, chine};
pub use law::{Fade, Law, MatchBlend, smootherstep};
pub use spec::{Axis, ChineError, ChineSpec, Girth, MatchSection};

#[cfg(test)]
mod tests;
