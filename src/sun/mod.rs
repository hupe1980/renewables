//! Where the sun is: NREL SPA, ΔT, and the angle of incidence on a plane.
//!
//! [`position`] is pvlib's `solarposition.spa_python` (and `Location.get_solarposition`,
//! which takes the pressure from the altitude) with ΔT from [`delta_t`]. Models downstream
//! use the **apparent** (refracted) elevation, as pvlib's `ModelChain` does.

mod spa;
#[rustfmt::skip]
mod spa_tables;

use crate::atmosphere::Atmosphere;
use crate::math::{acos, clip, cosd, deg, sind};
use crate::{Site, Surface, UtcTime, irradiance};

/// The sun as seen from a site at one instant, or during an interval ([`position_during`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunPosition {
    /// Elevation above the horizon with atmospheric refraction, degrees. Negative at night.
    pub apparent_elevation_deg: f64,
    /// Elevation without refraction (geometric), degrees.
    pub elevation_deg: f64,
    /// Azimuth from north, clockwise, degrees.
    pub azimuth_deg: f64,
    /// Extraterrestrial irradiance normal to the sun's rays on this day, W/m²
    /// ([`irradiance::extraterrestrial`]).
    pub dni_extra_w_m2: f64,
    /// The share of the interval this position stands for during which the sun is up, from
    /// 0 to 1: for an instant ([`position`]) 1 when the sun is up and 0 when it is down; from
    /// [`position_during`] the sunlit part of the interval. `pv::System` uses it to turn an
    /// interval-mean irradiance into the irradiance while the sun is up.
    pub sunlit_fraction: f64,
    /// Apparent (true) solar time in hours, 0 to 24: 12 when the sun crosses the meridian.
    /// By Ridley et al. (2010)'s equation of time ([`solar_time_h`]), as the Engerer2
    /// decomposition was fitted with.
    pub solar_time_h: f64,
    /// Air pressure at the site in Pa, as used for the refraction: how much air the light
    /// crosses ([`irradiance::dirint`]).
    pub pressure_pa: f64,
}

impl SunPosition {
    /// The sun is nowhere: below the horizon (−90°), sunlit fraction 0, every field finite.
    /// Every function under the night policy returns exactly 0 for it, whatever the
    /// weather. For a site [`Site::new`] refuses, when the caller must still evaluate a
    /// slot.
    pub const NIGHT: Self = Self {
        apparent_elevation_deg: -90.0,
        elevation_deg: -90.0,
        azimuth_deg: 0.0,
        dni_extra_w_m2: irradiance::SOLAR_CONSTANT_W_M2,
        sunlit_fraction: 0.0,
        solar_time_h: 0.0,
        pressure_pa: 101_325.0,
    };

    /// The sun is unknown: every field NaN, so every function that depends on it returns
    /// NaN (NaN in, NaN out). For a missing timestamp.
    pub const NAN: Self = Self {
        apparent_elevation_deg: f64::NAN,
        elevation_deg: f64::NAN,
        azimuth_deg: f64::NAN,
        dni_extra_w_m2: f64::NAN,
        sunlit_fraction: f64::NAN,
        solar_time_h: f64::NAN,
        pressure_pa: f64::NAN,
    };

    /// Apparent zenith angle, degrees: `90 − apparent_elevation_deg`.
    #[must_use]
    pub fn apparent_zenith_deg(self) -> f64 {
        90.0 - self.apparent_elevation_deg
    }

    /// Geometric zenith angle, degrees.
    #[must_use]
    pub fn zenith_deg(self) -> f64 {
        90.0 - self.elevation_deg
    }

    /// Cosine of the apparent zenith angle.
    #[must_use]
    pub fn cos_zenith(self) -> f64 {
        cosd(self.apparent_zenith_deg())
    }

    /// `true` when the apparent elevation is above 0°. Below or at the horizon every
    /// irradiance and power in this crate is exactly 0 (the night policy). NaN is not up.
    #[must_use]
    pub fn is_up(self) -> bool {
        self.apparent_elevation_deg > 0.0
    }
}

/// The sun's position by NREL SPA, with ΔT from [`delta_t`] and refraction for the
/// standard-atmosphere pressure at the site's altitude and 12 °C.
///
/// Accuracy is SPA's (±0.0003° from −2000 to 6000), limited in practice by ΔT for dates
/// far from today. Use [`position_with`] to give pressure, temperature or ΔT.
///
/// ```
/// use renewables::{Site, UtcTime, sun};
///
/// let berlin = Site::new(52.52, 13.40, 34.0)?;
/// let noon = sun::position(berlin, UtcTime::from_ymd_hms(2026, 6, 21, 11, 7, 0)?);
/// assert!((noon.apparent_elevation_deg - 60.9).abs() < 0.1);
/// assert!((noon.azimuth_deg - 180.0).abs() < 1.0); // due south at solar noon
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn position(site: Site, t: UtcTime) -> SunPosition {
    position_with(site, t, Atmosphere::at_altitude(site.altitude_m()), delta_t(t))
}

/// The sun's position by NREL SPA with an explicit atmosphere and ΔT (seconds).
///
/// Equals pvlib's `spa_python(time, lat, lon, altitude, pressure, temperature, delta_t)`.
#[must_use]
pub fn position_with(site: Site, t: UtcTime, atmosphere: Atmosphere, delta_t_s: f64) -> SunPosition {
    let s = spa::solar_position(
        t.unix_seconds_f64(),
        site.latitude_deg(),
        site.longitude_deg(),
        site.altitude_m(),
        atmosphere.pressure_pa / 100.0,
        atmosphere.t_air_c,
        delta_t_s,
    );
    let sunlit_fraction = if s.apparent_elevation.is_nan() {
        f64::NAN
    } else if s.apparent_elevation > 0.0 {
        1.0
    } else {
        0.0
    };
    SunPosition {
        apparent_elevation_deg: s.apparent_elevation,
        elevation_deg: s.elevation,
        azimuth_deg: s.azimuth,
        dni_extra_w_m2: irradiance::extraterrestrial(t),
        sunlit_fraction,
        solar_time_h: solar_time_h(t, site.longitude_deg()),
        pressure_pa: atmosphere.pressure_pa,
    }
}

/// The sun for weather averaged over an interval: the position at the middle of the part
/// of `[start, end]` during which the sun is up, with that part's share as
/// [`SunPosition::sunlit_fraction`].
///
/// Use it for interval means: Open-Meteo's preceding-hour values, satellite quarter hours,
/// a meter's 15-minute energy. In daylight it is the position at the interval's midpoint
/// with a fraction of 1. In the hour of sunrise or sunset it finds the crossing (to one
/// second, by bisection) and puts the sun in the middle of the sunlit minutes, where the
/// light the forecast averaged actually came from; the midpoint alone would either miss
/// that light (midpoint before sunrise) or put the sun too low. `pv::System` divides the
/// interval-mean irradiance by the fraction and multiplies the power by it, so the
/// interval's energy is right. This is how NREL's SAM treats sunrise and sunset hours.
///
/// The order of `start` and `end` does not matter. Assumes the sun is up for one
/// contiguous part of the interval: right for intervals up to several hours, not for a
/// whole day. Costs 3 SPA evaluations, about 15 in a sunrise or sunset interval.
///
/// ```
/// use renewables::{Site, UtcTime, sun};
///
/// let berlin = Site::new(52.52, 13.40, 34.0)?;
/// // 21 June: sunrise in Berlin is at 02:43 UTC. The hour from 02:00 to 03:00:
/// let s = sun::position_during(berlin, UtcTime::from_ymd_hms(2026, 6, 21, 2, 0, 0)?,
///                                      UtcTime::from_ymd_hms(2026, 6, 21, 3, 0, 0)?);
/// assert!(s.is_up());
/// assert!(s.sunlit_fraction > 0.2 && s.sunlit_fraction < 0.35);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn position_during(site: Site, start: UtcTime, end: UtcTime) -> SunPosition {
    let (a, b) = if start <= end { (start, end) } else { (end, start) };
    let mid = a.midpoint(b);
    let (pa, pm, pb) = (position(site, a), position(site, mid), position(site, b));
    if [pa, pm, pb].iter().any(|p| p.apparent_elevation_deg.is_nan()) {
        return SunPosition { sunlit_fraction: f64::NAN, ..pm };
    }
    let (up_a, up_m, up_b) = (pa.is_up(), pm.is_up(), pb.is_up());
    let lit_start = if up_a {
        Some(a)
    } else if up_m {
        Some(crossing(site, a, mid, up_a))
    } else if up_b {
        Some(crossing(site, mid, b, up_m))
    } else {
        None
    };
    let lit_end = if up_b {
        Some(b)
    } else if up_m {
        Some(crossing(site, mid, b, up_m))
    } else if up_a {
        Some(crossing(site, a, mid, up_a))
    } else {
        None
    };
    let (Some(s), Some(e)) = (lit_start, lit_end) else {
        return SunPosition { sunlit_fraction: 0.0, ..pm };
    };
    let length = b.unix_nanos() - a.unix_nanos();
    #[allow(clippy::cast_precision_loss)]
    let fraction = if length == 0 { 1.0 } else { (e.unix_nanos() - s.unix_nanos()) as f64 / length as f64 };
    let p = if s == a && e == b { pm } else { position(site, s.midpoint(e)) };
    SunPosition { sunlit_fraction: fraction, ..p }
}

/// The sunlit end of the sunrise or sunset between `lo` and `hi`, whose sun states differ:
/// bisection to one second, at most 64 steps.
fn crossing(site: Site, mut lo: UtcTime, mut hi: UtcTime, lo_up: bool) -> UtcTime {
    for _ in 0..64 {
        if hi.unix_nanos() - lo.unix_nanos() <= 1_000_000_000 {
            break;
        }
        let m = lo.midpoint(hi);
        if position(site, m).is_up() == lo_up {
            lo = m;
        } else {
            hi = m;
        }
    }
    if lo_up { lo } else { hi }
}

/// Apparent (true) solar time in hours at a longitude in degrees east, 0 to 24: the
/// UTC time of day shifted by the longitude and Ridley et al. (2010)'s equation of time
/// (bsrn's `_apparent_solar_time`, which Engerer2 and Yang4 were fitted with). Whole
/// seconds of the UTC time count; within about a minute of SPA's hour angle.
///
/// ```
/// use renewables::{UtcTime, sun};
/// // Berlin, 13.4° E, at 11:07 UTC on 21 June: solar noon.
/// let ast = sun::solar_time_h(UtcTime::from_ymd_hms(2026, 6, 21, 11, 7, 0)?, 13.4);
/// assert!((ast - 12.0).abs() < 0.02);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn solar_time_h(t: UtcTime, longitude_deg: f64) -> f64 {
    let (_, _, _, h, m, s) = t.ymd_hms();
    let decimal_hour = f64::from(h) + f64::from(m) / 60.0 + f64::from(s) / 3600.0;
    let beta = (360.0 / 365.242) * (f64::from(t.day_of_year()) - 1.0);
    let eot = 0.258 * cosd(beta) - 7.416 * sind(beta) - 3.648 * cosd(2.0 * beta) - 9.228 * sind(2.0 * beta);
    let noon = 12.0 - longitude_deg / 15.0 - eot / 60.0;
    let mut hour_angle = (decimal_hour - noon) * 15.0;
    if hour_angle >= 180.0 {
        hour_angle -= 360.0;
    }
    if hour_angle <= -180.0 {
        hour_angle += 360.0;
    }
    hour_angle / 15.0 + 12.0
}

/// ΔT = TT − UT in seconds for the instant's UTC year and month, by the Espenak and Meeus
/// polynomials (pvlib's `spa.calculate_deltat`), published in 2006: 75.4 s for mid-2026,
/// where the observed value is about 69 s (the difference moves the sun by about 0.0001°).
/// An extrapolation outside 1620 to 2050, and not intended before −1999 or after 3000.
/// For an observed value, use [`position_with`].
#[must_use]
pub fn delta_t(t: UtcTime) -> f64 {
    let (y, m) = t.year_month();
    spa::calculate_deltat(y, m)
}

/// Cosine of the angle of incidence of the sun's rays on a plane, clipped to [−1, 1]
/// (pvlib's `irradiance.aoi_projection`, with the apparent zenith). Negative when the sun
/// is behind the plane.
///
/// Ignores the horizon and anything shading the plane; a flat plane, any tilt from 0° to
/// 180°.
#[must_use]
pub fn cos_incidence(sun: SunPosition, surface: Surface) -> f64 {
    let z = sun.apparent_zenith_deg();
    let p = cosd(surface.tilt_deg()) * cosd(z)
        + sind(surface.tilt_deg()) * sind(z) * cosd(sun.azimuth_deg - surface.azimuth_deg());
    clip(p, -1.0, 1.0)
}

/// Angle of incidence on a plane in degrees, 0 to 180 (pvlib's `irradiance.aoi`).
#[must_use]
pub fn incidence_deg(sun: SunPosition, surface: Surface) -> f64 {
    deg(acos(cos_incidence(sun, surface)))
}
