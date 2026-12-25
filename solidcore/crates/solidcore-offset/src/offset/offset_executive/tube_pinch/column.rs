//! Whether a face stays clear of the round column over a rim, decided without the world's
//! axes (not upstream, #39664).
//!
//! The clearance tests of [`super::clear`] and of the corners' own compare boxes along x, y
//! and z. A box is sound, but it swells when the body turns: the side of a block turned 30
//! degrees about a hole's axis has a box that reaches the hole, and an outset that succeeds
//! on the block as drawn was refused. The tests here read directions of the body itself, so
//! their answer turns with it. They only add proofs: a face neither they nor the boxes part
//! from the column still blocks.
//!
//! Upstream: none (solidcore-native).

use super::super::consumed;
use crate::geom::extent1d::Extent1d;
use crate::kernel::Kernel;
use crate::math::{Point3, Vec3};
use crate::nurbs::math::gamma;
use crate::topology::face::{p2 as face2, p4 as face4};
use crate::topology::{edge, Brep, FaceId};
use crate::Result;

/// The solid cylinder of radius `r` about the axis through `c` along the unit `a`, between the
/// heights `h0 <= h1` along it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Column {
    pub(super) c: Point3,
    pub(super) a: Vec3,
    pub(super) r: f64,
    pub(super) h0: f64,
    pub(super) h1: f64,
}

/// Points whose convex hull holds a face, each with the error bound of its coordinates, and
/// the directions of the face to part it along.
#[derive(Debug, Clone, Default)]
pub(super) struct FaceHull {
    points: Vec<(Point3, f64)>,
    /// A plane's normal, and the chords of a plane's edges.
    normal: Option<Vec3>,
    chords: Vec<Vec3>,
}

/// The [`FaceHull`] of `f`: a planar face's from its edges (it lies in the hull of its
/// boundary), any other's from the control points of its surface over the face's domain.
/// `None` where those points are not known.
pub(super) fn face_hull(k: &Kernel, b: &Brep, f: FaceId) -> Result<Option<FaceHull>> {
    let mut hull = FaceHull::default();
    let Some(plane) = consumed::plane(b, f)? else {
        let Some(surface) = face2::surface(b, f)? else {
            return Ok(None);
        };
        let Some((rows, error)) = surface.certified_hull(k, &b.face(f)?.uv_domain)? else {
            return Ok(None);
        };
        hull.points = rows.into_iter().flatten().map(|p| (p, error)).collect();
        return Ok((!hull.points.is_empty()).then_some(hull));
    };
    hull.normal = Some(plane.normal);
    for e in face4::edges(b, f, None, false, None)? {
        let over: Extent1d = edge::interval(b, e)?;
        let Some(points) = edge::curve(b, e)?.and_then(|c| c.piece_hull_points(&over)) else {
            return Ok(None);
        };
        if let (Some((p, _)), Some((q, _))) = (points.first(), points.last()) {
            hull.chords.push(*q - *p);
        }
        hull.points.extend(points);
    }
    Ok((!hull.points.is_empty()).then_some(hull))
}

impl FaceHull {
    /// The least of `(p - from) . n` over the hull, its rounding taken off; NaN where a point
    /// is not finite.
    fn least(&self, from: Point3, n: Vec3) -> f64 {
        let size = n.x.abs() + n.y.abs() + n.z.abs();
        self.points
            .iter()
            .map(|&(p, error)| {
                let rounding = gamma(16) * (p.length() + from.length());
                (p - from).dot(n) - (error + rounding) * size
            })
            .fold(f64::INFINITY, |least, x| {
                if x < least || x.is_nan() {
                    x
                } else {
                    least
                }
            })
    }

    /// Whether the whole face lies behind the plane through `c` square to the unit `a`, or
    /// within `tol` past it.
    pub(super) fn behind(&self, c: Point3, a: Vec3, tol: f64) -> bool {
        self.least(c, -a) >= -tol
    }

    /// Whether a plane parts the face from `column`: one square to the face's normal, to the
    /// column's axis, to the way from the axis out to one of the hull's points, or one along
    /// the axis and an edge of the face. `false` proves nothing.
    pub(super) fn apart(&self, column: &Column) -> bool {
        let Column { c, a, r, h0, h1 } = *column;
        let from_axis = self.points.iter().map(|&(p, _)| {
            let off = p - c;
            off - a * off.dot(a)
        });
        self.normal
            .into_iter()
            .chain([a])
            .chain(from_axis)
            .chain(self.chords.iter().map(|chord| a.cross(*chord)))
            .filter_map(|n| n.unitize().ok())
            .any(|n| {
                [n, -n].into_iter().any(|n| {
                    // the farthest the column reaches from `c` along `n`
                    let along = n.dot(a);
                    let reach = (h0 * along).max(h1 * along) + r * a.cross(n).length();
                    let rounding = gamma(16) * (h0.abs() + h1.abs() + r);
                    self.least(c, n) > reach + rounding
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 40 x 30 face in the plane `x = off` of a frame turned by `deg` about z.
    fn side(off: f64, deg: f64) -> FaceHull {
        let (s, c) = (
            crate::math::det::sin(deg.to_radians()),
            crate::math::det::cos(deg.to_radians()),
        );
        let at = |x: f64, y: f64, z: f64| Point3::new(c * x - s * y, s * x + c * y, z);
        let corners = [
            at(off, -20.0, -30.0),
            at(off, 20.0, -30.0),
            at(off, 20.0, 0.0),
            at(off, -20.0, 0.0),
        ];
        let next = corners.iter().cycle().skip(1);
        FaceHull {
            points: corners.iter().map(|&p| (p, 0.0)).collect(),
            normal: Some(at(1.0, 0.0, 0.0)),
            chords: corners.iter().zip(next).map(|(p, q)| *q - *p).collect(),
        }
    }

    fn column(r: f64) -> Column {
        Column {
            c: Point3::ZERO,
            a: Vec3::Z,
            r,
            h0: -5.0,
            h1: 5.0,
        }
    }

    /// The answer is the distance's, however the body is turned: a side 10 from the axis is
    /// apart from a column of 9.999 and not from one of 10.001 or one it runs through.
    #[test]
    fn a_side_parts_from_a_column_by_its_distance_at_every_turn() {
        for deg in [0.0, 17.0, 30.0, 45.0, 90.0, 211.0] {
            let face = side(10.0, deg);
            assert!(face.apart(&column(9.999)), "{deg}");
            assert!(!face.apart(&column(10.001)), "{deg}");
            assert!(!side(0.0, deg).apart(&column(1.0)), "{deg}");
        }
    }

    /// A face parted only by its edge's direction (level with the column, square to its axis),
    /// or only along the axis.
    #[test]
    fn a_face_square_to_the_axis_parts_by_its_edge_or_its_height() {
        let shelf = |x0: f64, z: f64| {
            let corners = [
                Point3::new(x0, -20.0, z),
                Point3::new(40.0, -20.0, z),
                Point3::new(40.0, 20.0, z),
                Point3::new(x0, 20.0, z),
            ];
            let next = corners.iter().cycle().skip(1);
            FaceHull {
                points: corners.iter().map(|&p| (p, 0.0)).collect(),
                normal: Some(Vec3::Z),
                chords: corners.iter().zip(next).map(|(p, q)| *q - *p).collect(),
            }
        };
        assert!(shelf(3.0, 0.0).apart(&column(2.9)));
        assert!(!shelf(3.0, 0.0).apart(&column(3.1)));
        assert!(shelf(-40.0, 5.1).apart(&column(2.9)));
        assert!(!shelf(-40.0, 4.9).apart(&column(2.9)));
    }

    #[test]
    fn behind_is_read_along_the_axis() {
        let face = side(10.0, 30.0);
        assert!(face.behind(Point3::ZERO, Vec3::Z, 1e-9));
        assert!(!face.behind(Point3::new(0.0, 0.0, -1.0), Vec3::Z, 1e-9));
    }

    #[test]
    fn a_point_that_is_not_finite_proves_nothing() {
        let mut face = side(10.0, 0.0);
        face.points.push((Point3::new(f64::NAN, 0.0, 0.0), 0.0));
        assert!(!face.apart(&column(1.0)));
        assert!(!face.behind(Point3::ZERO, Vec3::Z, 1.0));
    }
}
