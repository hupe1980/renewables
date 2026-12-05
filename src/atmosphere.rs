//! Air pressure and the atmosphere used for refraction.

use crate::math::{cos, exp, powf, rad};

/// Air pressure in Pa at an altitude in metres, by the standard-atmosphere formula of
/// pvlib's `atmosphere.alt2pres`: `100 · ((44331.514 − h) / 11880.516)^(1/0.1902632)`.
///
/// Valid from sea level to the tropopause (about 11 km); NaN gives NaN.
///
/// ```
/// let p = renewables::atmosphere::pressure_at_altitude(0.0);
/// assert!((p - 101_325.0).abs() < 1.0);
/// ```
#[must_use]
pub fn pressure_at_altitude(altitude_m: f64) -> f64 {
    100.0 * powf((44_331.514 - altitude_m) / 11_880.516, 1.0 / 0.190_263_2)
}

/// Pressure and air temperature for atmospheric refraction of the sun's elevation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Atmosphere {
    /// Air pressure in Pa.
    pub pressure_pa: f64,
    /// Air temperature in °C.
    pub t_air_c: f64,
}

impl Atmosphere {
    /// 101,325 Pa and 12 °C: pvlib's `spa_python` defaults.
    pub const STANDARD: Self = Self { pressure_pa: 101_325.0, t_air_c: 12.0 };

    /// The standard-atmosphere pressure at an altitude ([`pressure_at_altitude`]), 12 °C.
    #[must_use]
    pub fn at_altitude(altitude_m: f64) -> Self {
        Self { pressure_pa: pressure_at_altitude(altitude_m), t_air_c: 12.0 }
    }
}

/// Relative airmass by Kasten and Young (1989), pvlib's `get_relative_airmass` default:
/// `1 / (cos z + 0.50572 · (96.07995 − z)^−1.6364)` with the apparent zenith in degrees.
///
/// The path length through the atmosphere relative to the zenith: 1 overhead, about 2 at
/// 60°, 38 at the horizon. NaN above 90° (no sun), as pvlib.
///
/// ```
/// let am = renewables::atmosphere::airmass_relative(60.0);
/// assert!((am - 1.994).abs() < 1e-3);
/// ```
#[must_use]
pub fn airmass_relative(apparent_zenith_deg: f64) -> f64 {
    let z = apparent_zenith_deg;
    if z > 90.0 {
        return f64::NAN;
    }
    1.0 / (cos(rad(z)) + 0.50572 * powf(6.07995 + (90.0 - z), -1.6364))
}

/// Absolute (pressure-corrected) airmass: `relative · p / 101325` (pvlib's
/// `get_absolute_airmass`). Lower at altitude, where there is less air above.
#[must_use]
pub fn airmass_absolute(airmass_relative: f64, pressure_pa: f64) -> f64 {
    airmass_relative * pressure_pa / 101_325.0
}

/// Gas constant of dry air in J/(kg·K), as OpenOA.
const R_DRY: f64 = 287.058;
/// Gas constant of water vapour in J/(kg·K).
const R_VAPOUR: f64 = 461.5;

/// Air density in kg/m³ from the air temperature, the pressure and the relative humidity,
/// by IEC 61400-12-1's humid-air formula as OpenOA's `compute_air_density` evaluates it:
/// `ρ = (1/T) · (p/R₀ − φ · P_w · (1/R₀ − 1/R_w))` with `P_w = 2.05e-5 · exp(0.0631846 · T)`,
/// T in kelvin, R₀ = 287.058 and R_w = 461.5 J/(kg·K).
///
/// `relative_humidity` is a fraction from 0 to 1, not a percentage; 0 is dry air. Use the
/// temperature and pressure at hub height. NaN when the humidity is outside [0, 1] (which
/// catches a percentage passed by mistake), the temperature is at or below absolute zero,
/// the pressure is negative, or the water vapour pressure `φ · P_w` exceeds the air
/// pressure (an impossible state, where the formula would give a negative density).
///
/// ```
/// use renewables::atmosphere::air_density;
/// let rho = air_density(15.0, 101_325.0, 0.0);
/// assert!((rho - 1.225).abs() < 1e-3); // the standard atmosphere
/// assert!(air_density(15.0, 101_325.0, 0.8) < rho); // humid air is lighter
/// assert!(air_density(15.0, 101_325.0, 80.0).is_nan()); // 80 %, not 0.8
/// ```
#[must_use]
pub fn air_density(t_air_c: f64, pressure_pa: f64, relative_humidity: f64) -> f64 {
    let t = t_air_c + 273.15;
    if !(0.0..=1.0).contains(&relative_humidity) || t <= 0.0 || pressure_pa < 0.0 {
        return f64::NAN;
    }
    let vapour_pa = relative_humidity * (0.000_020_5 * exp(0.063_184_6 * t));
    if vapour_pa > pressure_pa {
        return f64::NAN;
    }
    (1.0 / t) * (pressure_pa / R_DRY - vapour_pa * (1.0 / R_DRY - 1.0 / R_VAPOUR))
}

/// Air temperature in °C at `to_height_m` from one at `from_height_m`, with the standard
/// atmosphere's lapse rate of −6.5 K per km (windpowerlib `temperature.linear_gradient`).
/// Weather models give 2 m temperatures; a hub is 100 m or more above.
///
/// ```
/// use renewables::atmosphere::temperature_at_height;
/// assert!((temperature_at_height(12.0, 2.0, 132.0) - 11.155).abs() < 1e-9);
/// ```
#[must_use]
pub fn temperature_at_height(t_air_c: f64, from_height_m: f64, to_height_m: f64) -> f64 {
    t_air_c - 0.0065 * (to_height_m - from_height_m)
}

/// Air pressure in Pa at `to_height_m` from one at `from_height_m`, falling by 1/8 hPa per
/// metre (windpowerlib's `density.ideal_gas`, near the ground). Weather models give the
/// surface pressure; take it to the hub, then [`air_density`]. NaN when the result would be
/// negative.
///
/// ```
/// use renewables::atmosphere::{air_density, pressure_at_height, temperature_at_height};
/// // A 2 m forecast at a site 300 m above sea level, the hub 135 m up.
/// let (t, p) = (temperature_at_height(8.0, 2.0, 135.0), pressure_at_height(97_800.0, 0.0, 135.0));
/// let rho = air_density(t, p, 0.7);
/// assert!(rho > 1.18 && rho < 1.21);
/// ```
#[must_use]
pub fn pressure_at_height(pressure_pa: f64, from_height_m: f64, to_height_m: f64) -> f64 {
    let p = (pressure_pa / 100.0 - (to_height_m - from_height_m) * 1.0 / 8.0) * 100.0;
    if p < 0.0 { f64::NAN } else { p }
}
