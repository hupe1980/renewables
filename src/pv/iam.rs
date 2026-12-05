//! Incidence-angle modifiers: the share of the beam the module's glass lets through at an
//! angle of incidence, relative to normal incidence.
//!
//! Light that hits the glass at a steep angle is partly reflected: about 5 % is lost at
//! 60°, all of it at 90°. [`physical`] derives this from Fresnel's equations; [`martin_ruiz`]
//! is a one-parameter empirical fit. `pv::System` applies [`physical`] to the beam with
//! `Grade::Forecast`, as pvlib's `ModelChain` does.

use crate::math::{cosd, exp, maximum, powi, sqrt};

/// Refractive index of module glass, pvlib's default for [`physical`].
pub const PHYSICAL_N: f64 = 1.526;
/// Glazing extinction coefficient in 1/m, pvlib's default for [`physical`].
pub const PHYSICAL_K: f64 = 4.0;
/// Glazing thickness in m, pvlib's default for [`physical`].
pub const PHYSICAL_L: f64 = 0.002;
/// Angular losses coefficient, pvlib's default for [`martin_ruiz`].
pub const MARTIN_RUIZ_A_R: f64 = 0.16;

/// Fresnel transmission through glass with absorption (De Soto et al. 2006, Duffie and
/// Beckman), pvlib's `iam.physical` without an anti-reflective layer: the mean of the s- and
/// p-polarised transmittances at `aoi_deg`, divided by the transmittance at normal
/// incidence.
///
/// 1 at 0°, about 0.946 at 60°, 0 from 90° (to rounding). `n` is the refractive index,
/// `k_per_m` the extinction coefficient and `l_m` the glass thickness: [`PHYSICAL_N`],
/// [`PHYSICAL_K`], [`PHYSICAL_L`] for standard glass.
///
/// Ignores anti-reflective coatings, soiling and the diffuse light's angles.
///
/// ```
/// use renewables::pv::iam::{physical, PHYSICAL_K, PHYSICAL_L, PHYSICAL_N};
/// assert_eq!(physical(0.0, PHYSICAL_N, PHYSICAL_K, PHYSICAL_L), 1.0);
/// assert!((physical(60.0, PHYSICAL_N, PHYSICAL_K, PHYSICAL_L) - 0.946).abs() < 1e-3);
/// ```
#[must_use]
pub fn physical(aoi_deg: f64, n: f64, k_per_m: f64, l_m: f64) -> f64 {
    let (n1, n2) = (1.0, n);
    let cos1 = maximum(0.0, cosd(aoi_deg));
    let sin1 = sqrt(1.0 - powi(cos1, 2));
    let n1cos1 = n1 * cos1;
    let n2cos1 = n2 * cos1;
    let sin2 = n1 / n2 * sin1;
    let cos2 = sqrt(1.0 - powi(sin2, 2));
    let n1cos2 = n1 * cos2;
    let n2cos2 = n2 * cos2;
    let rho_s = powi((n1cos1 - n2cos2) / (n1cos1 + n2cos2), 2);
    let rho_p = powi((n1cos2 - n2cos1) / (n1cos2 + n2cos1), 2);
    let rho_0 = powi((n1 - n2) / (n1 + n2), 2);
    let absorption = exp(-k_per_m * l_m / cos2);
    let tau_s = (1.0 - rho_s) * absorption;
    let tau_p = (1.0 - rho_p) * absorption;
    let tau_0 = (1.0 - rho_0) * exp(-k_per_m * l_m);
    let iam = (tau_s + tau_p) / 2.0 / tau_0;
    // pvlib: with n2 ≈ 1 the Fresnel terms vanish, so 90° and beyond are set to 0.
    if (n2 - 1.0).abs() <= 1e-8 + 1e-5 && aoi_deg >= 90.0 { 0.0 } else { iam }
}

/// Martin and Ruiz (2001), pvlib's `iam.martin_ruiz`:
/// `(1 − exp(−cos θ / a_r)) / (1 − exp(−1 / a_r))`, 0 from 90°.
///
/// `a_r` is the angular losses coefficient, 0.16 ([`MARTIN_RUIZ_A_R`]) for standard glass;
/// NaN when `a_r ≤ 0` (pvlib raises).
#[must_use]
pub fn martin_ruiz(aoi_deg: f64, a_r: f64) -> f64 {
    if a_r <= 0.0 {
        return f64::NAN;
    }
    if aoi_deg.abs() >= 90.0 {
        return 0.0;
    }
    (1.0 - exp(-cosd(aoi_deg) / a_r)) / (1.0 - exp(-1.0 / a_r))
}
