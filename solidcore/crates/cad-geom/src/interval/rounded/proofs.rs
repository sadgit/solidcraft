//! Machine-checked proofs (Kani) that the certified intervals enclose what they claim to.
//! Compiled only by Kani (0.69.0, Linux), from this crate's folder:
//! `cargo kani -Z stubbing -Z unstable-options -j 4 --output-format terse`, about two minutes.
//! `exact`, `det::atan2` and `simplify` hold their own.
//!
//! Kani checks the code; two facts it takes from IEEE 754 are the reader's: an operation's exact
//! result lies between the neighbours of the double it gave, and rounding is monotonic.
//!
//! "Every double" below is every 64-bit pattern the harness does not exclude, not a sample.

use super::super::Interval;
use super::*;
use solidcore_numerics::next_down;

fn finite() -> f64 {
    let x: f64 = kani::any();
    kani::assume(x.is_finite());
    x
}

/// Finite ends in order, any such pair.
fn ends() -> (f64, f64) {
    let (lo, hi) = (finite(), finite());
    kani::assume(lo <= hi);
    (lo, hi)
}

/// `next_up` is the next double: above `x`, with none between, for every double but NaN and +inf.
#[kani::proof]
fn next_up_is_the_next_double() {
    let (x, z): (f64, f64) = (kani::any(), kani::any());
    kani::assume(!x.is_nan() && x < f64::INFINITY);
    let up = next_up(x);
    assert!(up > x);
    assert!(!(z > x && z < up));
}

/// The gap between `x` and the next double of larger magnitude, for a finite `x`.
fn ulp(x: f64) -> f64 {
    let e = (x.to_bits() >> 52) & 0x7ff;
    if e > 52 {
        f64::from_bits((e - 52) << 52)
    } else {
        f64::from_bits(1 << e.saturating_sub(1))
    }
}

/// Moving a finite double up by one ulp or more reaches the next double at least.
#[kani::proof]
fn a_step_of_an_ulp_reaches_the_next_double() {
    let (x, w) = (finite(), finite());
    kani::assume(w >= ulp(x));
    assert!(x + w >= next_up(x));
}

/// [`widening`] is at least an ulp at every power of two from [`WIDEN_TINY`] up. It grows with
/// `|x|` there (rounding is monotonic) and the ulp does not change before the next power of
/// two, so it is at least an ulp at every double in between.
#[kani::proof]
fn widening_is_an_ulp_at_powers_of_two() {
    let e: u64 = kani::any();
    kani::assume(e >= 1 && e <= 2046);
    let x = f64::from_bits(e << 52);
    kani::assume(x >= WIDEN_TINY / 2.0);
    // the binade that holds WIDEN_TINY is judged at its lower end by the plain expression
    assert!(x * WIDEN_REL + WIDEN_ABS >= ulp(x));
}

/// Below [`WIDEN_TINY`] the scaled path never gives less than [`WIDEN_ABS`], far over an ulp there.
#[kani::proof]
fn widening_is_an_ulp_below_the_threshold() {
    let x = finite();
    kani::assume(x.abs() < WIDEN_TINY);
    assert!(widening(x) >= ulp(x));
}

/// `Ivl::checked` holds its arguments for every pair, infinities included, and is the whole line
/// for a NaN. (For finite ends, that it holds the exact result too is the three proofs above.)
#[kani::proof]
fn checked_holds_its_arguments() {
    let (a, b): (f64, f64) = (kani::any(), kani::any());
    let i = Ivl::checked(a, b);
    assert!(!i.lo.is_nan() && !i.hi.is_nan());
    assert!(a.is_nan() || i.lo <= a);
    assert!(b.is_nan() || i.hi >= b);
    assert!(!(a.is_nan() || b.is_nan()) || i == Ivl::whole());
}

/// The step both one-ulp intervals end with: for any finite ends in order it moves each to the
/// next double outward. The exact result of a rounded operation lies between the neighbours of
/// the double it gave, so it is held.
#[kani::proof]
fn one_ulp_outward_reaches_the_next_doubles() {
    let (lo, hi) = ends();
    let r = Ivl::outward_ulp(lo, hi);
    assert!(r.lo == next_down(lo) && r.hi == next_up(hi));
    let r = Interval::rounded(lo, hi);
    assert!(r.lo == next_down(lo) && r.hi == next_up(hi));
}

/// Sums and differences take the right ends and their exact shortcuts hold.
#[kani::proof]
fn sums_and_differences_take_the_right_ends() {
    let ((a, b), (c, d)) = (small_ends(), small_ends());
    let (p, q) = (Interval { lo: a, hi: b }, Interval { lo: c, hi: d });
    let (r, s) = (p.add(q), p.sub(q));
    assert!(r.lo <= a + c && b + d <= r.hi && s.lo <= a - d && b - c <= s.hi);
    let (p, q) = (Ivl::new(a, b), Ivl::new(c, d));
    let (r, s) = (p.add_ulp(q), p.sub_ulp(q));
    assert!(r.lo <= a + c && b + d <= r.hi && s.lo <= a - d && b - c <= s.hi);
}

fn unwidened(a: f64, b: f64) -> Ivl {
    Ivl::new(a, b)
}

fn plain_product(a: f64, b: f64) -> f64 {
    a * b
}

/// A normal double of either sign, any exponent, with 8 free bits at the top of its fraction and 4
/// at the bottom: rounding ties and near ties both occur.
fn sparse() -> f64 {
    let (top, bottom): (u8, u8) = (kani::any(), kani::any());
    let e: u64 = kani::any();
    kani::assume(bottom < 16 && e >= 1 && e <= 2046);
    let sign = u64::from(kani::any::<bool>()) << 63;
    f64::from_bits(sign | (e << 52) | (u64::from(top) << 44) | u64::from(bottom))
}

/// [`product`]'s scaled path gives the bits of the plain product, for positive factors with 2
/// free bits at the top of the fraction and 1 at the bottom, over the exponents it serves.
#[kani::proof]
#[kani::solver(kissat)]
fn product_is_the_plain_product_sparse() {
    let factor = || {
        let (top, bottom, e): (u8, bool, u64) = (kani::any(), kani::any(), kani::any());
        kani::assume(top < 4 && e >= 1 && e <= 1022);
        (
            f64::from_bits((e << 52) | (u64::from(top) << 50) | u64::from(bottom)),
            e,
        )
    };
    let ((a, ea), (b, eb)) = (factor(), factor());
    kani::assume(ea + eb >= 970 && ea + eb < 1024);
    assert!(product(a, b).to_bits() == (a * b).to_bits());
}

/// [`widening`]'s scaled path gives the bits of the expression it replaces.
#[kani::proof]
#[kani::solver(kissat)]
fn widening_is_the_plain_expression_sparse() {
    let x = sparse();
    kani::assume(x.abs() < WIDEN_TINY);
    assert!(widening(x).to_bits() == (x.abs() * WIDEN_REL + WIDEN_ABS).to_bits());
}

/// A whole number from -15 to 15: sums and products of two are exact.
fn small() -> f64 {
    let n: i8 = kani::any();
    kani::assume(n >= -15 && n <= 15);
    f64::from(n)
}

fn small_ends() -> (f64, f64) {
    let (lo, hi) = (small(), small());
    kani::assume(lo <= hi);
    (lo, hi)
}

/// Whether `[lo, hi]` holds the four products of the ends, so (a product is linear in each
/// factor) every product.
fn holds_products(lo: f64, hi: f64, [a, b, c, d]: [f64; 4]) -> bool {
    [a * c, a * d, b * c, b * d]
        .into_iter()
        .all(|p| lo <= p && p <= hi)
}

/// Every sign case of the product's end selection. The products are exact, so the ends hold them
/// before [`Ivl::checked`] widens them; it and [`product`] have their own proofs.
#[kani::proof]
#[kani::unwind(5)]
#[kani::stub(product, plain_product)]
#[kani::stub(Ivl::checked, unwidened)]
fn ivl_mul_takes_the_right_ends() {
    let ((a, b), (c, d)) = (small_ends(), small_ends());
    let r = Ivl::new(a, b) * Ivl::new(c, d);
    assert!(holds_products(r.lo, r.hi, [a, b, c, d]));
}

#[kani::proof]
#[kani::unwind(5)]
fn ivl_mul_ulp_takes_the_right_ends() {
    let ((a, b), (c, d)) = (small_ends(), small_ends());
    let r = Ivl::new(a, b).mul_ulp(Ivl::new(c, d));
    assert!(holds_products(r.lo, r.hi, [a, b, c, d]));
}

#[kani::proof]
#[kani::unwind(5)]
fn interval_mul_takes_the_right_ends() {
    let ((a, b), (c, d)) = (small_ends(), small_ends());
    let r = Interval { lo: a, hi: b }.mul(Interval { lo: c, hi: d });
    assert!(holds_products(r.lo, r.hi, [a, b, c, d]));
}

#[kani::proof]
fn interval_square_encloses() {
    let (a, b) = small_ends();
    let x = small();
    kani::assume(a <= x && x <= b);
    let r = Interval { lo: a, hi: b }.square();
    assert!(r.lo <= x * x && x * x <= r.hi);
}

/// A ray that passes through a box is never reported to miss it, one axis, small whole numbers.
#[kani::proof]
#[kani::unwind(5)]
fn a_ray_through_a_box_meets_it() {
    use super::super::ray_bounds;
    let (lo, hi) = small_ends();
    let (at, along, t) = (small(), small(), small());
    kani::assume(t >= 0.0);
    let p = at + along * t;
    kani::assume(lo <= p && p <= hi);
    let depth = Interval {
        lo: 0.0,
        hi: f64::INFINITY,
    };
    let zero = Interval::ZERO;
    let met = ray_bounds(
        [Interval { lo, hi }, zero, zero],
        [at, 0.0, 0.0],
        [along, 0.0, 0.0],
        depth,
    );
    assert!(met.is_some_and(|m| m.lo <= t && t <= m.hi));
}

/// The middle of any finite interval lies in it or one least double outside it, and never outside
/// where each end is 0 or at least twice the least normal double, so that its half is exact.
#[kani::proof]
fn interval_midpoint_is_inside() {
    let (lo, hi) = ends();
    let m = Interval { lo, hi }.midpoint();
    assert!(next_down(lo) <= m && m <= next_up(hi));
    let halves = |x: f64| x == 0.0 || x.abs() >= 2.0 * f64::MIN_POSITIVE;
    assert!(!(halves(lo) && halves(hi)) || (lo <= m && m <= hi));
}
