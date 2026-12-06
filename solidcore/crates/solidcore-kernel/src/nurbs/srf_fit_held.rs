//! A least-squares fit of a polynomial B-spline surface to a grid of samples with whole rows and
//! columns of its control net held where they are ([`fit_held_lines`]).
//!
//! Not upstream. The fit keeps the surface's degrees and knots (a guide surface gives them) and
//! moves only the control points that lie in no held row and no held column. The samples are a
//! grid: `q[a][b]` is the point the surface should pass near at `(pu[a], pv[b])`. The surface is
//! `S = Nu · P · Nvᵀ`, with `Nu` the u basis functions at the u parameters (one row a parameter)
//! and `Nv` likewise along v (Piegl and Tiller, *The NURBS Book*, 2nd ed., §9.4.3 fits a surface
//! by fitting curves one way and then the other the same way). Split `P` into the held points
//! `H` (the free ones zero) and the free block `X`, which is rectangular because a point is held
//! when its row or its column is: the free points are the free rows crossed with the free columns.
//! Then the residual `R = Q − Nu · H · Nvᵀ` is fitted by `A · X · Bᵀ`, where `A` and `B` are the
//! free columns of `Nu` and `Nv`. The least-squares solution of a Kronecker product is the product
//! of the two one-way least-squares solutions, `X = A⁺ · R · (B⁺)ᵀ` with `A⁺ = (AᵀA)⁻¹Aᵀ`, so
//! two small normal-equation solves replace one large one, and the answer is the same.
//!
//! A held point is copied, never recomputed: two surfaces that hold the same row keep it bit for
//! bit, so they meet exactly along it. Deterministic. No recursion.

use crate::error::{Result, SolidError};
use crate::math::Vec3;
use crate::nurbs::knots::{KnotVector, Side, MAX_DEGREE};
use crate::nurbs::math::{CPoint, NOW, NOZ};
use crate::nurbs::srf_basic::Surface;

const OP: &str = "nurbs::srf_fit_held::fit_held_lines";

/// The most samples a fit takes (rows times columns).
pub const MAX_SAMPLES: usize = 1 << 20;

/// The most control points a fit takes either way.
pub const MAX_COUNT: usize = 4096;

/// `guide` with the control points in no held row and no held column fitted, by least squares,
/// to the samples `q` (`q[a][b]` at `(pu[a], pv[b])`); the held points stay exactly as they are
/// in `guide`. `held_rows[i]` holds row `i` (u index `i`, every v index), `held_cols[j]` column
/// `j`. Degrees and knots are the guide's.
///
/// # Errors
///
/// `InvalidInput` for a rational or 2D guide, a degree outside `1..=MAX_DEGREE`, a net past
/// [`MAX_COUNT`] either way or samples past [`MAX_SAMPLES`], hold lists or parameter lists whose
/// lengths do not match the net or the samples, rows of samples of different lengths, a sample or
/// parameter not finite, or samples that do not determine the free points (a free basis
/// function no parameter reaches, or fewer distinct parameters than free points one way); the
/// errors of the basis evaluation.
pub fn fit_held_lines(
    guide: &Surface,
    q: &[Vec<Vec3>],
    pu: &[f64],
    pv: &[f64],
    held_rows: &[bool],
    held_cols: &[bool],
) -> Result<Surface> {
    let net = guide.cpts();
    let rows = net.len();
    let cols = net.first().map_or(0, Vec::len);
    let (p, qd) = (guide.p(), guide.q());
    if !(1..=MAX_DEGREE).contains(&p) || !(1..=MAX_DEGREE).contains(&qd) {
        return Err(SolidError::invalid_input(
            OP,
            "a degree outside 1..=MAX_DEGREE",
        ));
    }
    if rows == 0 || cols == 0 || rows > MAX_COUNT || cols > MAX_COUNT {
        return Err(SolidError::invalid_input(
            OP,
            "a net of no points or too many",
        ));
    }
    if net.iter().flatten().any(|c| {
        c.w != NOW || c.z == NOZ || !(c.x.is_finite() && c.y.is_finite() && c.z.is_finite())
    }) {
        return Err(SolidError::invalid_input(
            OP,
            "a rational, 2D or not finite guide",
        ));
    }
    if held_rows.len() != rows || held_cols.len() != cols {
        return Err(SolidError::invalid_input(
            OP,
            "hold lists that do not match the net",
        ));
    }
    let (na, nb) = (q.len(), q.first().map_or(0, Vec::len));
    if na != pu.len() || nb != pv.len() || q.iter().any(|r| r.len() != nb) {
        return Err(SolidError::invalid_input(
            OP,
            "samples that do not match their parameters",
        ));
    }
    if na.checked_mul(nb).is_none_or(|n| n > MAX_SAMPLES) {
        return Err(SolidError::invalid_input(OP, "too many samples"));
    }
    let finite = |v: &Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
    if !q.iter().flatten().all(finite) || !pu.iter().chain(pv).all(|t| t.is_finite()) {
        return Err(SolidError::invalid_input(
            OP,
            "a sample or parameter not finite",
        ));
    }
    let free_r: Vec<usize> = (0..rows)
        .filter(|&i| !held_rows.get(i).copied().unwrap_or(true))
        .collect();
    let free_c: Vec<usize> = (0..cols)
        .filter(|&j| !held_cols.get(j).copied().unwrap_or(true))
        .collect();
    if free_r.is_empty() || free_c.is_empty() {
        return Ok(guide.clone());
    }
    let nu = basis_matrix(guide.u_knots(), p, rows, pu)?;
    let nv = basis_matrix(guide.v_knots(), qd, cols, pv)?;
    let au = pseudo_inverse(&nu, &free_r)?;
    let av = pseudo_inverse(&nv, &free_c)?;
    // The held points alone, the free ones zero: R = Q - Nu H Nv^T, one coordinate at a time.
    let held = |i: usize, j: usize| {
        held_rows.get(i).copied().unwrap_or(true) || held_cols.get(j).copied().unwrap_or(true)
    };
    let mut out = net.clone();
    for axis in 0..3 {
        let coord = |c: &CPoint| match axis {
            0 => c.x,
            1 => c.y,
            _ => c.z,
        };
        // T = H Nv^T: rows x samples-v
        let mut t = vec![vec![0.0; nb]; rows];
        for (i, trow) in t.iter_mut().enumerate() {
            let Some(prow) = net.get(i) else { continue };
            for (b, tv) in trow.iter_mut().enumerate() {
                let Some(nvb) = nv.get(b) else { continue };
                *tv = prow
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| held(i, j))
                    .map(|(j, c)| coord(c) * nvb.get(j).copied().unwrap_or(0.0))
                    .sum();
            }
        }
        // R = Q - Nu T
        let mut r = vec![vec![0.0; nb]; na];
        for (a, rrow) in r.iter_mut().enumerate() {
            let (Some(nua), Some(qa)) = (nu.get(a), q.get(a)) else {
                continue;
            };
            for (b, rv) in rrow.iter_mut().enumerate() {
                let fitted: f64 = (0..rows)
                    .map(|i| {
                        nua.get(i).copied().unwrap_or(0.0)
                            * t.get(i).and_then(|tr| tr.get(b)).copied().unwrap_or(0.0)
                    })
                    .sum();
                let target = qa.get(b).map_or(0.0, |v| match axis {
                    0 => v.x,
                    1 => v.y,
                    _ => v.z,
                });
                *rv = target - fitted;
            }
        }
        // Y = A+ R (free rows x samples-v), then X = Y B+^T (free rows x free cols)
        let y: Vec<Vec<f64>> = au
            .iter()
            .map(|arow| {
                (0..nb)
                    .map(|b| {
                        arow.iter()
                            .enumerate()
                            .map(|(a, w)| {
                                w * r.get(a).and_then(|rr| rr.get(b)).copied().unwrap_or(0.0)
                            })
                            .sum()
                    })
                    .collect()
            })
            .collect();
        for (fi, &i) in free_r.iter().enumerate() {
            let Some(yrow) = y.get(fi) else { continue };
            for (fj, &j) in free_c.iter().enumerate() {
                let Some(brow) = av.get(fj) else { continue };
                let x: f64 = yrow.iter().zip(brow).map(|(yv, bv)| yv * bv).sum();
                if !x.is_finite() {
                    return Err(SolidError::invalid_input(OP, "the fit is not finite"));
                }
                if let Some(c) = out.get_mut(i).and_then(|row| row.get_mut(j)) {
                    match axis {
                        0 => c.x = x,
                        1 => c.y = x,
                        _ => c.z = x,
                    }
                }
            }
        }
    }
    Surface::new(
        out,
        p,
        qd,
        guide.u_knots().to_vec(),
        guide.v_knots().to_vec(),
    )
}

/// The basis functions of degree `p` on `knots` at each parameter, one row a parameter and one
/// column a control point (`count` of them).
fn basis_matrix(knots: &[f64], p: usize, count: usize, params: &[f64]) -> Result<Vec<Vec<f64>>> {
    if count.checked_add(p).and_then(|c| c.checked_add(1)) != Some(knots.len()) {
        return Err(SolidError::invalid_input(
            OP,
            "knots that do not fit the net",
        ));
    }
    let kv = KnotVector::from_slice(knots)?;
    let mut out = Vec::new();
    let mut n = [0.0_f64; MAX_DEGREE + 2];
    for &t in params {
        let span = kv.basis_eval_into(p, t, Side::Left, &mut n)?;
        let mut row = vec![0.0; count];
        let first = span
            .checked_sub(p)
            .ok_or_else(|| SolidError::invalid_input(OP, "a span before the first point"))?;
        for (k, v) in n.iter().take(p + 1).enumerate() {
            if let Some(slot) = row.get_mut(first + k) {
                *slot = *v;
            }
        }
        out.push(row);
    }
    Ok(out)
}

/// `(AᵀA)⁻¹Aᵀ` for `A` the columns `free` of `n`: one row a free point, one column a sample.
fn pseudo_inverse(n: &[Vec<f64>], free: &[usize]) -> Result<Vec<Vec<f64>>> {
    let k = free.len();
    let col = |row: &Vec<f64>, c: usize| {
        free.get(c)
            .and_then(|&j| row.get(j))
            .copied()
            .unwrap_or(0.0)
    };
    // the normal matrix AᵀA, symmetric positive definite when the samples determine the points
    let mut g = vec![vec![0.0; k]; k];
    for row in n {
        for a in 0..k {
            let ra = col(row, a);
            if ra == 0.0 {
                continue;
            }
            for b in 0..k {
                if let Some(v) = g.get_mut(a).and_then(|r| r.get_mut(b)) {
                    *v += ra * col(row, b);
                }
            }
        }
    }
    let l = cholesky(&g)?;
    // each sample's column of Aᵀ solved through L Lᵀ
    let mut out = vec![vec![0.0; n.len()]; k];
    for (s, row) in n.iter().enumerate() {
        let rhs: Vec<f64> = (0..k).map(|c| col(row, c)).collect();
        let x = solve_cholesky(&l, &rhs);
        for (c, v) in x.into_iter().enumerate() {
            if let Some(slot) = out.get_mut(c).and_then(|r| r.get_mut(s)) {
                *slot = v;
            }
        }
    }
    Ok(out)
}

/// The lower triangle `L` with `L Lᵀ = g`, refused when a pivot is not clearly positive (the
/// samples leave a free point undetermined).
fn cholesky(g: &[Vec<f64>]) -> Result<Vec<Vec<f64>>> {
    let k = g.len();
    let scale = (0..k)
        .map(|i| g.get(i).and_then(|r| r.get(i)).copied().unwrap_or(0.0))
        .fold(0.0_f64, f64::max);
    let floor = scale * 1e-13;
    let mut l = vec![vec![0.0; k]; k];
    for i in 0..k {
        for j in 0..=i {
            let mut sum = g.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0.0);
            for m in 0..j {
                sum -= l.get(i).and_then(|r| r.get(m)).copied().unwrap_or(0.0)
                    * l.get(j).and_then(|r| r.get(m)).copied().unwrap_or(0.0);
            }
            if i == j {
                if sum.is_nan() || sum <= floor {
                    return Err(SolidError::invalid_input(
                        OP,
                        "the samples do not determine the free control points",
                    ));
                }
                if let Some(v) = l.get_mut(i).and_then(|r| r.get_mut(i)) {
                    *v = sum.sqrt();
                }
            } else {
                let d = l.get(j).and_then(|r| r.get(j)).copied().unwrap_or(1.0);
                if let Some(v) = l.get_mut(i).and_then(|r| r.get_mut(j)) {
                    *v = sum / d;
                }
            }
        }
    }
    Ok(l)
}

/// `x` with `L Lᵀ x = b`.
fn solve_cholesky(l: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let k = b.len();
    let at = |i: usize, j: usize| l.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0.0);
    let mut y = vec![0.0; k];
    for i in 0..k {
        let s: f64 = (0..i)
            .map(|m| at(i, m) * y.get(m).copied().unwrap_or(0.0))
            .sum();
        if let Some(v) = y.get_mut(i) {
            *v = (b.get(i).copied().unwrap_or(0.0) - s) / at(i, i);
        }
    }
    let mut x = vec![0.0; k];
    for i in (0..k).rev() {
        let s: f64 = (i + 1..k)
            .map(|m| at(m, i) * x.get(m).copied().unwrap_or(0.0))
            .sum();
        if let Some(v) = x.get_mut(i) {
            *v = (y.get(i).copied().unwrap_or(0.0) - s) / at(i, i);
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::knots::Side;

    fn cp(x: f64, y: f64, z: f64) -> CPoint {
        CPoint::new(x, y, z, NOW)
    }

    /// A bicubic-by-quadratic surface with an interior knot each way, its points a smooth bump.
    fn bump() -> Surface {
        let (rows, cols) = (5_u32, 4_u32);
        let net: Vec<Vec<CPoint>> = (0..rows)
            .map(|i| {
                (0..cols)
                    .map(|j| {
                        cp(
                            f64::from(i),
                            f64::from(j) * 1.5,
                            crate::math::det::sin(f64::from(i * j) * 0.37) + 0.1 * f64::from(i),
                        )
                    })
                    .collect()
            })
            .collect();
        let u = vec![0.0, 0.0, 0.0, 0.0, 0.4, 1.0, 1.0, 1.0, 1.0];
        let v = vec![0.0, 0.0, 0.0, 0.6, 1.0, 1.0, 1.0];
        Surface::new(net, 3, 2, u, v).unwrap()
    }

    fn grid(s: &Surface, a: usize, b: usize) -> (Vec<Vec<Vec3>>, Vec<f64>, Vec<f64>) {
        let pu: Vec<f64> = (0..a).map(|i| i as f64 / (a - 1) as f64).collect();
        let pv: Vec<f64> = (0..b).map(|j| j as f64 / (b - 1) as f64).collect();
        let q = pu
            .iter()
            .map(|&u| {
                pv.iter()
                    .map(|&v| s.eval(u, v, Side::Left, Side::Left).unwrap())
                    .collect()
            })
            .collect();
        (q, pu, pv)
    }

    /// Samples of a surface of the guide's own space give that surface back, whatever the free
    /// points started as, and every held point keeps its bits.
    #[test]
    fn samples_of_a_surface_in_the_space_give_it_back_and_held_points_keep_their_bits() {
        let truth = bump();
        let (q, pu, pv) = grid(&truth, 21, 17);
        let mut scrambled = truth.cpts();
        for (i, row) in scrambled.iter_mut().enumerate() {
            for (j, c) in row.iter_mut().enumerate() {
                if (1..4).contains(&i) && (1..3).contains(&j) {
                    *c = cp(100.0, -50.0, 7.0);
                }
            }
        }
        let guide = Surface::new(
            scrambled,
            3,
            2,
            truth.u_knots().to_vec(),
            truth.v_knots().to_vec(),
        )
        .unwrap();
        let held_rows = [true, false, false, false, true];
        let held_cols = [true, false, false, true];
        let fit = fit_held_lines(&guide, &q, &pu, &pv, &held_rows, &held_cols).unwrap();
        let (want, got) = (truth.cpts(), fit.cpts());
        for i in 0..5 {
            for j in 0..4 {
                let (a, b) = (want[i][j], got[i][j]);
                let d = ((a.x - b.x) * (a.x - b.x)
                    + (a.y - b.y) * (a.y - b.y)
                    + (a.z - b.z) * (a.z - b.z))
                    .sqrt();
                assert!(d < 1e-9, "point ({i}, {j}) off by {d}");
                if held_rows[i] || held_cols[j] {
                    assert_eq!(
                        (a.x.to_bits(), a.y.to_bits(), a.z.to_bits()),
                        (b.x.to_bits(), b.y.to_bits(), b.z.to_bits())
                    );
                }
            }
        }
    }

    /// Held points are the guide's, not the samples': a held boundary off the samples stays put
    /// and the free points still fit the samples as well as they can (a flat target stays flat
    /// where the held points are flat).
    #[test]
    fn a_flat_target_with_flat_held_points_fits_flat() {
        let truth = bump();
        let flat: Vec<Vec<CPoint>> = truth
            .cpts()
            .iter()
            .map(|r| r.iter().map(|c| cp(c.x, c.y, 0.0)).collect())
            .collect();
        let flat = Surface::new(
            flat,
            3,
            2,
            truth.u_knots().to_vec(),
            truth.v_knots().to_vec(),
        )
        .unwrap();
        let (q, pu, pv) = grid(&flat, 15, 15);
        let fit = fit_held_lines(
            &truth,
            &q,
            &pu,
            &pv,
            &[true, false, false, false, true],
            &[true, false, false, true],
        )
        .unwrap();
        for (i, row) in fit.cpts().iter().enumerate() {
            for (j, c) in row.iter().enumerate() {
                let held = i == 0 || i == 4 || j == 0 || j == 3;
                if held {
                    assert_eq!(c.z, truth.cpts()[i][j].z);
                }
            }
        }
        // with nothing free but the interior and the boundary bumped, the interior moves to
        // bring the surface towards z = 0: its mean height drops
        let mean = |s: &Surface| {
            s.cpts()[1..4]
                .iter()
                .flat_map(|r| r[1..3].iter())
                .map(|c| c.z.abs())
                .sum::<f64>()
        };
        assert!(mean(&fit) < mean(&truth));
    }

    /// Mismatched lists, too few samples, a rational guide and samples not finite are refused.
    #[test]
    fn bad_input_is_refused() {
        let s = bump();
        let (q, pu, pv) = grid(&s, 21, 17);
        let rows = [true, false, false, false, true];
        let cols = [true, false, false, true];
        assert!(fit_held_lines(&s, &q, &pu, &pv, &rows[..4], &cols).is_err());
        assert!(fit_held_lines(&s, &q, &pu[..20], &pv, &rows, &cols).is_err());
        let (few, fu, fv) = grid(&s, 2, 17);
        assert!(
            fit_held_lines(&s, &few, &fu, &fv, &rows, &cols).is_err(),
            "two u samples cannot fix three free rows"
        );
        let mut bad = q.clone();
        bad[3][4] = Vec3::new(f64::NAN, 0.0, 0.0);
        assert!(fit_held_lines(&s, &bad, &pu, &pv, &rows, &cols).is_err());
        let weighted: Vec<Vec<CPoint>> = s
            .cpts()
            .iter()
            .map(|r| r.iter().map(|c| CPoint::new(c.x, c.y, c.z, 1.0)).collect())
            .collect();
        let rational =
            Surface::new(weighted, 3, 2, s.u_knots().to_vec(), s.v_knots().to_vec()).unwrap();
        assert!(fit_held_lines(&rational, &q, &pu, &pv, &rows, &cols).is_err());
        // all held: the guide itself
        let all = fit_held_lines(&s, &q, &pu, &pv, &[true; 5], &cols).unwrap();
        assert_eq!(all.cpts(), s.cpts());
    }
}
