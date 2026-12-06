//! Polynomial B-spline surfaces as plain nets for an application that builds faces from them: a
//! net evaluated with its first derivatives, refined and split by knot insertion (exactly, the
//! shape unchanged), fitted by least squares with whole rows and columns of it held
//! ([`solidcore::nurbs::srf_fit_held::fit_held_lines`]), a point's distance to it, and several
//! nets made one sheet of untrimmed faces sewn where they share edges. Every computation is the
//! kernel's; ops checks the plain numbers and converts.

use solidcore::geom::vector3d::Point3;
use solidcore::nurbs::b_spline_surface::BSplineSurface;
use solidcore::nurbs::knots::Side;
use solidcore::nurbs::math::{CPoint, NOW};
pub use solidcore::nurbs::srf_basic::Direction;
use solidcore::nurbs::srf_basic::Surface as NurbSurface;
use solidcore::nurbs::srf_fit_held::fit_held_lines;
use solidcore::nurbs::srf_tool::p1::{insert_knots, split as kernel_split};
use solidcore::query::api_queries::surface_closest_point;
use solidcore::surface::surface::Surface;
use solidcore::Vec3;
use solidcore_record::brep::{Brep as Record, MAX_SPLINE_DEGREE};

use crate::body::Body;
use crate::session::run;
use crate::stitch::sew;
use crate::surface::sheet_starting;
use crate::{Error, Result};

/// The most control points a net may have either way.
pub const MAX_NET_COUNT: usize = 4096;

/// The most points one call evaluates or measures.
pub const MAX_QUERIES: usize = 1 << 20;

/// The most nets one sheet is made of.
pub const MAX_SHEET_NETS: usize = 256;

/// A polynomial B-spline surface: `rows` control points along u by `cols` along v,
/// `points[i * cols + j]` the point of u index `i` and v index `j`, on the knots and degrees
/// given.
#[derive(Clone, Debug, PartialEq)]
pub struct PlainNet {
    /// The degrees along u and v.
    pub degree: [usize; 2],
    /// The knot vectors along u and v, each `count + degree + 1` long.
    pub knots: [Vec<f64>; 2],
    /// Control points along u.
    pub rows: usize,
    /// Control points along v.
    pub cols: usize,
    /// The points, row by row (u index major).
    pub points: Vec<[f64; 3]>,
}

/// `net` as the kernel's surface, its numbers checked: degrees in `1..=MAX_SPLINE_DEGREE`,
/// counts in `2..=MAX_NET_COUNT` and at least the degree plus one, knot vectors of the right
/// length that do not decrease, every number finite.
fn surface(net: &PlainNet) -> Result<NurbSurface> {
    let [p, q] = net.degree;
    let degree_ok = |d: usize| (1..=MAX_SPLINE_DEGREE).contains(&d);
    let count_ok = |c: usize, d: usize| (2..=MAX_NET_COUNT).contains(&c) && c > d;
    if !(degree_ok(p) && degree_ok(q) && count_ok(net.rows, p) && count_ok(net.cols, q)) {
        return Err(Error::Argument);
    }
    let fits = |k: &[f64], c: usize, d: usize| {
        c.checked_add(d).and_then(|n| n.checked_add(1)) == Some(k.len())
            && k.iter().all(|t| t.is_finite())
            && k.windows(2).all(|w| matches!(w, [a, b] if a <= b))
            && k.first() < k.last()
    };
    let [u, v] = &net.knots;
    if !(fits(u, net.rows, p) && fits(v, net.cols, q)) {
        return Err(Error::Argument);
    }
    if net.rows.checked_mul(net.cols) != Some(net.points.len())
        || !net.points.iter().flatten().all(|c| c.is_finite())
    {
        return Err(Error::Argument);
    }
    let cpts: Vec<Vec<CPoint>> = (0..net.rows)
        .map(|i| {
            (0..net.cols)
                .map(|j| {
                    let [x, y, z] = net
                        .points
                        .get(i * net.cols + j)
                        .copied()
                        .unwrap_or_default();
                    CPoint::new(x, y, z, NOW)
                })
                .collect()
        })
        .collect();
    NurbSurface::new(cpts, p, q, u.clone(), v.clone()).map_err(|_| Error::Argument)
}

/// The kernel's polynomial surface as a plain net.
fn plain(s: &NurbSurface) -> Result<PlainNet> {
    let cpts = s.cpts();
    let rows = cpts.len();
    let cols = cpts.first().map_or(0, Vec::len);
    if cpts.iter().flatten().any(|c| c.w != NOW) {
        return Err(Error::Unsupported("a rational surface"));
    }
    Ok(PlainNet {
        degree: [s.p(), s.q()],
        knots: [s.u_knots().to_vec(), s.v_knots().to_vec()],
        rows,
        cols,
        points: cpts.iter().flatten().map(|c| [c.x, c.y, c.z]).collect(),
    })
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// The point and first derivatives `[S, ∂S/∂u, ∂S/∂v]` of `net` at each `(u, v)` of `at`
/// (outside the domain, the end spans' polynomials continued).
///
/// # Errors
/// [`Error::Argument`] for a net [`PlainNet`] does not describe, more than [`MAX_QUERIES`]
/// parameters or one not finite; the kernel's status otherwise.
pub fn eval(net: &PlainNet, at: &[[f64; 2]]) -> Result<Vec<[[f64; 3]; 3]>> {
    let s = surface(net)?;
    if at.len() > MAX_QUERIES || !at.iter().flatten().all(|t| t.is_finite()) {
        return Err(Error::Argument);
    }
    run("spline_nets::eval", |_| {
        let values = at
            .iter()
            .map(|&[u, v]| {
                let d = s.derivs(u, v, Side::Left, Side::Left, false, 1, 1)?;
                let get = |k: usize, l: usize| {
                    d.get(k)
                        .and_then(|r| r.get(l))
                        .copied()
                        .unwrap_or(Vec3::ZERO)
                };
                Ok([arr(get(0, 0)), arr(get(1, 0)), arr(get(0, 1))])
            })
            .collect::<solidcore::Result<Vec<_>>>()?;
        Ok(Ok(values))
    })?
}

/// `net` with the knots `knots` (not decreasing, each strictly inside the domain) inserted
/// along `dir` (`U` or `V`): the same surface on more control points.
///
/// # Errors
/// As [`eval`]; [`Error::Argument`] for [`Direction::UV`] or an empty `knots`; the kernel's
/// refusal of a knot at or past an end, or one past the degree in multiplicity.
pub fn refine(net: &PlainNet, dir: Direction, knots: &[f64]) -> Result<PlainNet> {
    let s = surface(net)?;
    if matches!(dir, Direction::UV) || knots.is_empty() || knots.len() > MAX_NET_COUNT {
        return Err(Error::Argument);
    }
    let refined = run("spline_nets::refine", |_| {
        Ok(Ok(insert_knots(&s, knots, dir)?))
    })??;
    plain(&refined)
}

/// `net` split at the parameter `at` along `dir`: the part before `at` and the part after, each
/// its own clamped surface, together the same surface.
///
/// # Errors
/// As [`refine`].
pub fn split(net: &PlainNet, dir: Direction, at: f64) -> Result<(PlainNet, PlainNet)> {
    let s = surface(net)?;
    if matches!(dir, Direction::UV) || !at.is_finite() {
        return Err(Error::Argument);
    }
    let (a, b) = run("spline_nets::split", |_| Ok(Ok(kernel_split(&s, at, dir)?)))??;
    Ok((plain(&a)?, plain(&b)?))
}

/// `guide` with the control points in no held row and no held column fitted by least squares to
/// the samples (`samples[a][b]` at `(pu[a], pv[b])`), the held points kept bit for bit
/// ([`fit_held_lines`]).
///
/// # Errors
/// As [`eval`]; [`Error::Argument`] for samples that do not match their parameters; the
/// kernel's refusal otherwise (lists that do not match the net, samples that do not determine
/// the free points).
pub fn fit_held(
    guide: &PlainNet,
    samples: &[Vec<[f64; 3]>],
    pu: &[f64],
    pv: &[f64],
    held_rows: &[bool],
    held_cols: &[bool],
) -> Result<PlainNet> {
    let s = surface(guide)?;
    if samples.len() != pu.len() || samples.iter().any(|r| r.len() != pv.len()) {
        return Err(Error::Argument);
    }
    let q: Vec<Vec<Vec3>> = samples
        .iter()
        .map(|r| r.iter().map(|&[x, y, z]| Vec3::new(x, y, z)).collect())
        .collect();
    let fit = run("spline_nets::fit_held", |_| {
        Ok(Ok(fit_held_lines(&s, &q, pu, pv, held_rows, held_cols)?))
    })??;
    plain(&fit)
}

/// How far each of `points` is from `net`: the distance to its closest point on the surface's
/// natural box (the kernel's `surface_closest_point`).
///
/// # Errors
/// As [`eval`]; the kernel's status when it finds no closest point.
pub fn distances(net: &PlainNet, points: &[[f64; 3]]) -> Result<Vec<f64>> {
    let s = surface(net)?;
    if points.len() > MAX_QUERIES || !points.iter().flatten().all(|t| t.is_finite()) {
        return Err(Error::Argument);
    }
    let surface = Surface::from(BSplineSurface::from_gw_nurb(&s));
    run("spline_nets::distances", |k| {
        points
            .iter()
            .map(|&[x, y, z]| {
                surface_closest_point(k, &surface, Point3::new(x, y, z)).map(|c| c.closest.distance)
            })
            .collect::<solidcore::Result<Vec<f64>>>()
    })
}

/// One sheet of the untrimmed faces of `nets` (each face its net's whole box), sewn at
/// `tolerance` where faces share an edge, and the record edges left open.
///
/// # Errors
/// As [`eval`] for each net; [`Error::Argument`] for no nets, more than [`MAX_SHEET_NETS`] or a
/// tolerance not positive; the kernel's refusal of a face or of the sewing.
pub fn sheet(nets: &[PlainNet], tolerance: f64) -> Result<(Record, Vec<usize>)> {
    if nets.is_empty() || nets.len() > MAX_SHEET_NETS || !(tolerance.is_finite() && tolerance > 0.0)
    {
        return Err(Error::Argument);
    }
    let mut bodies = Vec::new();
    for net in nets {
        let s = surface(net)?;
        let made = run("spline_nets::sheet", |k| {
            sheet_starting(k, BSplineSurface::from_gw_nurb(&s), None)
        })??;
        bodies.push(Body::new(made));
    }
    let refs: Vec<&Body> = bodies.iter().collect();
    let sewn = sew(&refs, tolerance)?;
    let (record, _) = sewn.body.to_record()?;
    Ok((record, sewn.open_edges))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bilinear-by-quadratic patch over `[0, 2] x [0, 1]` lying in z = x·y / 4.
    fn patch(x0: f64) -> PlainNet {
        let rows = 3;
        let cols = 3;
        let mut points = Vec::new();
        for i in 0..rows {
            for j in 0..cols {
                let (x, y) = (x0 + i as f64, j as f64 * 0.5);
                points.push([x, y, x * y / 4.0]);
            }
        }
        PlainNet {
            degree: [2, 2],
            knots: [
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            ],
            rows,
            cols,
            points,
        }
    }

    /// Refining and splitting keep the surface: the parts evaluate where the whole does.
    #[test]
    fn a_split_net_evaluates_as_the_whole_did() {
        let net = patch(0.0);
        let whole = eval(&net, &[[0.25, 0.7], [0.75, 0.2]]).unwrap();
        let refined = refine(&net, Direction::V, &[0.3, 0.6]).unwrap();
        assert_eq!(refined.cols, 5);
        let again = eval(&refined, &[[0.25, 0.7], [0.75, 0.2]]).unwrap();
        for (a, b) in whole.iter().zip(&again) {
            for k in 0..3 {
                assert!(a[0][k].sub_abs(b[0][k]) < 1e-12);
            }
        }
        let (left, right) = split(&net, Direction::U, 0.5).unwrap();
        let l = eval(&left, &[[0.25, 0.7]]).unwrap();
        let r = eval(&right, &[[0.75, 0.2]]).unwrap();
        for k in 0..3 {
            assert!(l[0][0][k].sub_abs(whole[0][0][k]) < 1e-12);
            assert!(r[0][0][k].sub_abs(whole[1][0][k]) < 1e-12);
        }
        assert!(
            split(&net, Direction::U, 1.0).is_err(),
            "an end is no split"
        );
        assert!(split(&net, Direction::UV, 0.5).is_err());
    }

    trait SubAbs {
        fn sub_abs(self, o: f64) -> f64;
    }
    impl SubAbs for f64 {
        fn sub_abs(self, o: f64) -> f64 {
            (self - o).abs()
        }
    }

    /// Two patches side by side share their boundary row: the sheet has two faces sewn on one
    /// edge, six edges open; a point on the surface is at distance 0, one above it at its height.
    #[test]
    fn two_nets_that_share_a_row_sew_into_one_sheet() {
        let mut a = patch(0.0);
        let b = patch(2.0);
        // a's last row is b's first row, bit for bit
        for j in 0..3 {
            a.points[2 * 3 + j] = b.points[j];
        }
        let (record, open) = sheet(&[a.clone(), b], 1e-7).unwrap();
        assert_eq!(record.faces.len(), 2);
        assert_eq!(open.len(), 6, "the shared edge is not open");
        let on = eval(&a, &[[0.5, 0.5]]).unwrap()[0][0];
        let d = distances(&a, &[on, [on[0], on[1], on[2] + 0.5]]).unwrap();
        assert!(d[0] < 1e-7, "{d:?}");
        assert!((d[1] - 0.5).abs() < 0.05, "{d:?}");
    }

    /// Bad nets and arguments are refused before the kernel sees them.
    #[test]
    fn bad_nets_are_refused() {
        let mut net = patch(0.0);
        net.points.pop();
        assert!(eval(&net, &[[0.5, 0.5]]).is_err());
        let mut net = patch(0.0);
        net.knots[0] = vec![0.0, 0.0, 1.0, 0.5, 1.0, 1.0];
        assert!(eval(&net, &[[0.5, 0.5]]).is_err(), "decreasing knots");
        let mut net = patch(0.0);
        net.points[4][1] = f64::NAN;
        assert!(eval(&net, &[[0.5, 0.5]]).is_err());
        assert!(eval(&patch(0.0), &[[f64::INFINITY, 0.5]]).is_err());
        assert!(sheet(&[], 1e-6).is_err());
        assert!(sheet(&[patch(0.0)], 0.0).is_err());
        let samples = vec![vec![[0.0; 3]; 2]; 2];
        assert!(fit_held(
            &patch(0.0),
            &samples,
            &[0.0, 1.0],
            &[0.0],
            &[true; 3],
            &[true; 3]
        )
        .is_err());
    }
}
