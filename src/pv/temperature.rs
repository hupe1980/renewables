//! Cell temperature models.

use crate::math::exp;

/// Faiman's default heat-loss coefficient `u0`, W/(m²·K) (pvlib's default, from
/// IEC 61853-2 fits for open-rack glass/cell/polymer modules).
pub const FAIMAN_U0: f64 = 25.0;

/// Faiman's default wind-dependent coefficient `u1`, W·s/(m³·K).
pub const FAIMAN_U1: f64 = 6.84;

/// Cell temperature in °C by Ross with the datasheet NOCT (pvlib's `temperature.ross`
/// with `noct`): `T = T_air + (NOCT − 20) / 80 · E · 0.1`, where `E` is the irradiance on
/// the plane in W/m².
///
/// Ignores wind and mounting: the datasheet baseline. At the NOCT conditions (800 W/m²,
/// 20 °C air) it returns NOCT.
///
/// ```
/// use renewables::pv::temperature::ross;
///
/// assert_eq!(ross(800.0, 20.0, 45.0), 45.0);
/// assert_eq!(ross(1000.0, 25.0, 45.0), 56.25);
/// ```
#[must_use]
pub fn ross(poa_w_m2: f64, t_air_c: f64, noct_c: f64) -> f64 {
    t_air_c + (noct_c - 20.0) / 80.0 * poa_w_m2 * 0.1
}

/// Cell temperature in °C by Faiman (2008), as pvlib's `temperature.faiman`:
/// `T = T_air + E / (u0 + u1 · ws)`, with wind speed `ws` in m/s at module height.
///
/// Ignores thermal mass (it is a steady state) and sky temperature. Use [`FAIMAN_U0`] and
/// [`FAIMAN_U1`] without a fitted pair.
///
/// ```
/// use renewables::pv::temperature::{FAIMAN_U0, FAIMAN_U1, faiman};
///
/// let t = faiman(1000.0, 25.0, 1.0, FAIMAN_U0, FAIMAN_U1);
/// assert!((t - 56.4).abs() < 0.1);
/// ```
#[must_use]
pub fn faiman(poa_w_m2: f64, t_air_c: f64, wind_m_s: f64, u0: f64, u1: f64) -> f64 {
    t_air_c + poa_w_m2 / (u0 + u1 * wind_m_s)
}

/// The Sandia (SAPM) thermal parameters of one module and mounting (King et al. 2004,
/// pvlib's `TEMPERATURE_MODEL_PARAMETERS['sapm']`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sapm {
    /// `a`, the upper limit of the module temperature rise at low wind.
    pub a: f64,
    /// `b`, how fast wind cools the module, s/m.
    pub b: f64,
    /// `ΔT`, the cell above the back of the module at 1000 W/m², K.
    pub delta_t_c: f64,
}

impl Sapm {
    /// Glass/cell/glass, open rack.
    pub const OPEN_RACK_GLASS_GLASS: Self = Self { a: -3.47, b: -0.0594, delta_t_c: 3.0 };
    /// Glass/cell/glass, close roof mount.
    pub const CLOSE_MOUNT_GLASS_GLASS: Self = Self { a: -2.98, b: -0.0471, delta_t_c: 1.0 };
    /// Glass/cell/polymer sheet, open rack: the usual module on a ground mount, and NREL's
    /// weather-corrected performance ratio default.
    pub const OPEN_RACK_GLASS_POLYMER: Self = Self { a: -3.56, b: -0.075, delta_t_c: 3.0 };
    /// Glass/cell/polymer sheet, insulated back (building-integrated).
    pub const INSULATED_BACK_GLASS_POLYMER: Self = Self { a: -2.81, b: -0.0455, delta_t_c: 0.0 };
}

/// Cell temperature in °C by the Sandia model (King et al. 2004), as pvlib's
/// `temperature.sapm_cell`: the back of the module at `E · exp(a + b · ws) + T_air`, the
/// cell `E / 1000 · ΔT` above it. Wind speed in m/s at 10 m.
///
/// ```
/// use renewables::pv::temperature::{Sapm, sapm};
///
/// let t = sapm(1000.0, 25.0, 1.0, Sapm::OPEN_RACK_GLASS_POLYMER);
/// assert!((t - 54.4).abs() < 0.1);
/// ```
#[must_use]
pub fn sapm(poa_w_m2: f64, t_air_c: f64, wind_m_s: f64, p: Sapm) -> f64 {
    let module = poa_w_m2 * exp(p.a + p.b * wind_m_s) + t_air_c;
    module + poa_w_m2 / 1000.0 * p.delta_t_c
}
