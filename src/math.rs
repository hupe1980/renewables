//! The float seam: `std` methods or `libm`, chosen once here so no model needs a `cfg`.
//!
//! Rust's `core` has no transcendental functions, so a `no_std` build takes them from
//! `libm`. If both features are on, `std` wins. Clamps here propagate NaN the way NumPy's
//! `maximum`, `minimum` and `clip` do (pvlib's behaviour); `f64::max` would hide it.

#[cfg(feature = "std")]
mod imp {
    #[inline]
    pub fn sin(x: f64) -> f64 {
        x.sin()
    }
    #[inline]
    pub fn cos(x: f64) -> f64 {
        x.cos()
    }
    #[inline]
    pub fn tan(x: f64) -> f64 {
        x.tan()
    }
    #[inline]
    pub fn asin(x: f64) -> f64 {
        x.asin()
    }
    #[inline]
    pub fn acos(x: f64) -> f64 {
        x.acos()
    }
    #[inline]
    pub fn atan(x: f64) -> f64 {
        x.atan()
    }
    #[inline]
    pub fn atan2(y: f64, x: f64) -> f64 {
        y.atan2(x)
    }
    #[inline]
    pub fn powf(x: f64, y: f64) -> f64 {
        x.powf(y)
    }
    #[inline]
    pub fn exp(x: f64) -> f64 {
        x.exp()
    }
    #[inline]
    pub fn sqrt(x: f64) -> f64 {
        x.sqrt()
    }
    #[inline]
    pub fn floor(x: f64) -> f64 {
        x.floor()
    }
    #[inline]
    pub fn ceil(x: f64) -> f64 {
        x.ceil()
    }
    #[inline]
    pub fn ln(x: f64) -> f64 {
        x.ln()
    }
    /// Python's `round`: to the nearest integer, ties to even.
    #[inline]
    pub fn round_ties_even(x: f64) -> f64 {
        x.round_ties_even()
    }
}

#[cfg(all(feature = "libm", not(feature = "std")))]
mod imp {
    pub use libm::{acos, asin, atan, atan2, ceil, cos, exp, floor, sin, sqrt, tan};
    #[inline]
    pub fn ln(x: f64) -> f64 {
        libm::log(x)
    }
    #[inline]
    pub fn round_ties_even(x: f64) -> f64 {
        libm::rint(x)
    }
    #[inline]
    pub fn powf(x: f64, y: f64) -> f64 {
        libm::pow(x, y)
    }
}

pub(crate) use imp::*;

/// `x` to an integer power by repeated multiplication (`core` has no `powi`).
#[inline]
pub(crate) fn powi(x: f64, n: u32) -> f64 {
    (0..n).fold(1.0, |acc, _| acc * x)
}

/// Degrees to radians.
#[inline]
pub(crate) fn rad(deg: f64) -> f64 {
    deg * (core::f64::consts::PI / 180.0)
}

/// Radians to degrees.
#[inline]
pub(crate) fn deg(rad: f64) -> f64 {
    rad * (180.0 / core::f64::consts::PI)
}

/// `cos` of an angle in degrees (pvlib `tools.cosd`).
#[inline]
pub(crate) fn cosd(x: f64) -> f64 {
    cos(rad(x))
}

/// `sin` of an angle in degrees (pvlib `tools.sind`).
#[inline]
pub(crate) fn sind(x: f64) -> f64 {
    sin(rad(x))
}

/// `tan` of an angle in degrees (pvlib `tools.tand`).
#[inline]
pub(crate) fn tand(x: f64) -> f64 {
    tan(rad(x))
}

/// Python's float `%`: the result has the sign of the divisor (NumPy `remainder`).
#[inline]
pub(crate) fn pymod(x: f64, m: f64) -> f64 {
    x - m * floor(x / m)
}

/// NumPy `maximum`: NaN in either argument gives NaN.
#[inline]
pub(crate) fn maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a >= b {
        a
    } else {
        b
    }
}

/// NumPy `minimum`: NaN in either argument gives NaN.
#[inline]
pub(crate) fn minimum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a <= b {
        a
    } else {
        b
    }
}

/// NumPy `clip`: NaN stays NaN.
#[inline]
pub(crate) fn clip(x: f64, lo: f64, hi: f64) -> f64 {
    minimum(maximum(x, lo), hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_propagate_nan() {
        assert!(maximum(f64::NAN, 0.0).is_nan());
        assert!(maximum(0.0, f64::NAN).is_nan());
        assert!(minimum(f64::NAN, 1.0).is_nan());
        assert!(clip(f64::NAN, -1.0, 1.0).is_nan());
        assert_eq!(clip(2.0, -1.0, 1.0), 1.0);
    }

    #[test]
    fn pymod_follows_python() {
        assert_eq!(pymod(-10.0, 360.0), 350.0);
        assert_eq!(pymod(370.0, 360.0), 10.0);
    }
}
