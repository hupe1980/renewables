//! Irradiance: extraterrestrial, clear sky (Haurwitz, Ineichen, REST2), decomposition of GHI
//! (Erbs, DIRINT, Engerer2, YANG4), and transposition onto a plane.
//!
//! Every function here follows the night policy: when the sun's apparent elevation is at or
//! below 0°, every output is exactly 0 whatever the weather says. NaN in an input the
//! output depends on gives NaN.

use crate::atmosphere::{airmass_absolute, airmass_relative, pressure_at_altitude};
use crate::dirint_table::DIRINT;
use crate::math::{clip, cos, cosd, exp, ln, maximum, minimum, powf, powi, rad, sind, sqrt};
use crate::sun::{SunPosition, cos_incidence};
use crate::{Site, Surface, UtcTime};

/// pvlib's default ground albedo (`get_ground_diffuse`): 0.25. Grass is about 0.2, fresh
/// snow 0.8.
pub const ALBEDO_DEFAULT: f64 = 0.25;

/// The solar constant pvlib uses: 1366.1 W/m².
pub const SOLAR_CONSTANT_W_M2: f64 = 1366.1;

/// Global, direct normal and diffuse horizontal irradiance together, in W/m², so the three
/// cannot be swapped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Components {
    /// Global horizontal irradiance.
    pub ghi: f64,
    /// Direct normal irradiance.
    pub dni: f64,
    /// Diffuse horizontal irradiance.
    pub dhi: f64,
}

impl Components {
    /// All zero.
    pub const NIGHT: Self = Self { ghi: 0.0, dni: 0.0, dhi: 0.0 };

    const NAN: Self = Self { ghi: f64::NAN, dni: f64::NAN, dhi: f64::NAN };
}

/// Irradiance on a plane (plane of array) in W/m², by origin.
///
/// pvlib's `poa_direct` is `beam`; its `poa_sky_diffuse` is `sky_diffuse + circumsolar`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaneOfArray {
    /// Direct beam on the plane.
    pub beam: f64,
    /// Diffuse light from the bright disc around the sun, projected like the beam (0 for
    /// [`isotropic`]). A horizon that hides the sun hides it too.
    pub circumsolar: f64,
    /// The rest of the sky's diffuse light: the isotropic dome and, for [`hdkr`] and
    /// [`perez`], the horizon band (which can be negative in Perez).
    pub sky_diffuse: f64,
    /// Light reflected from the ground.
    pub ground_diffuse: f64,
}

impl PlaneOfArray {
    /// All zero.
    pub const NIGHT: Self = Self { beam: 0.0, circumsolar: 0.0, sky_diffuse: 0.0, ground_diffuse: 0.0 };

    pub(crate) const NAN: Self =
        Self { beam: f64::NAN, circumsolar: f64::NAN, sky_diffuse: f64::NAN, ground_diffuse: f64::NAN };

    /// Total irradiance on the plane (pvlib's `poa_global`).
    #[must_use]
    pub fn total(self) -> f64 {
        self.beam + (self.sky_diffuse + self.circumsolar) + self.ground_diffuse
    }

    /// Every part multiplied by `k`.
    #[must_use]
    pub(crate) fn scaled(self, k: f64) -> Self {
        Self {
            beam: self.beam * k,
            circumsolar: self.circumsolar * k,
            sky_diffuse: self.sky_diffuse * k,
            ground_diffuse: self.ground_diffuse * k,
        }
    }
}

/// `Some(NaN)` for an unknown sun, `Some(0)` at night, `None` when the sun is up.
pub(crate) fn night(sun: SunPosition) -> Option<f64> {
    if sun.apparent_elevation_deg.is_nan() || sun.azimuth_deg.is_nan() {
        Some(f64::NAN)
    } else if sun.is_up() {
        None
    } else {
        Some(0.0)
    }
}

/// Extraterrestrial irradiance normal to the sun's rays in W/m², by Spencer (1971) with
/// the UTC day of the year and a solar constant of 1366.1 W/m² (pvlib's
/// `get_extra_radiation`, `method='spencer'`). Varies ±3.4 % over the year.
///
/// Ignores the time of day and the year: one value per calendar day, within about 0.1 %
/// of an ephemeris (`nrel` in pvlib). Any instant is valid.
#[must_use]
pub fn extraterrestrial(t: UtcTime) -> f64 {
    let b = 2.0 * core::f64::consts::PI * (f64::from(t.day_of_year()) - 1.0) / 365.0;
    let r = 1.00011
        + 0.034221 * crate::math::cos(b)
        + 0.00128 * crate::math::sin(b)
        + 0.000719 * crate::math::cos(2.0 * b)
        + 7.7e-05 * crate::math::sin(2.0 * b);
    SOLAR_CONSTANT_W_M2 * r
}

/// Clear-sky GHI in W/m² by Haurwitz (1945): `1098 · cos z · exp(−0.059 / cos z)` with the
/// apparent zenith (pvlib's `clearsky.haurwitz`). Ignores the atmosphere's state (aerosols,
/// water vapour) and altitude; a rough envelope, not a forecast. For
/// [`engerer2`]'s and [`yang4`]'s clear sky, prefer [`clear_sky_ineichen`] with the site's
/// Linke turbidity, or [`clear_sky_rest2`].
#[must_use]
pub fn clear_sky_haurwitz(sun: SunPosition) -> f64 {
    if let Some(v) = night(sun) {
        return v;
    }
    let cz = sun.cos_zenith();
    1098.0 * cz * exp(-0.059 / cz)
}

/// Splits GHI into DNI and DHI by Erbs, Klein and Duffie (1982), as pvlib's
/// `irradiance.erbs`: clearness index `kt = GHI / (E₀ · max(cos z, 0.065))` clipped to
/// [0, 1], a piecewise diffuse fraction, and DNI set to 0 (DHI to GHI) when the zenith
/// exceeds 87° or GHI or DNI is negative.
///
/// Ignores everything but GHI and the sun (no temperature, humidity or variability): a
/// one-predictor model, unbiased on average, wrong in any single hour by tens of percent.
#[must_use]
pub fn erbs(ghi_w_m2: f64, sun: SunPosition) -> Components {
    match night(sun) {
        Some(v) if v.is_nan() => return Components::NAN,
        Some(_) => return Components::NIGHT,
        None => {}
    }
    let ghi = ghi_w_m2;
    let z = sun.apparent_zenith_deg();
    let kt = clip(ghi / (sun.dni_extra_w_m2 * maximum(cosd(z), 0.065)), 0.0, 1.0);
    let df = if kt > 0.8 {
        0.165
    } else if kt > 0.22 {
        0.9511 - 0.1604 * kt + 4.388 * powi(kt, 2) - 16.638 * powi(kt, 3) + 12.336 * powi(kt, 4)
    } else {
        1.0 - 0.09 * kt
    };
    let dhi = df * ghi;
    let dni = (ghi - dhi) / cosd(z);
    if z > 87.0 || ghi < 0.0 || dni < 0.0 {
        Components { ghi, dni: 0.0, dhi: ghi }
    } else {
        Components { ghi, dni, dhi }
    }
}

/// The highest zenith at which [`dirint`] finds beam (pvlib's `max_zenith`).
const DIRINT_MAX_ZENITH_DEG: f64 = 87.0;

/// DISC's clearness index and airmass, and the clearness index freed of the zenith's
/// influence (Perez et al. 1992, eq. 1): `(kt, airmass, kt')`.
fn clearness(ghi: f64, sun: SunPosition) -> (f64, f64, f64) {
    let z = sun.apparent_zenith_deg();
    let i0 = disc_extraterrestrial(sun);
    let kt = clip(ghi / (i0 * maximum(cosd(z), 0.065)), 0.0, 1.0);
    // Kasten (1966), which DISC was fitted with, not Kasten and Young (1989).
    let relative = 1.0 / (cosd(z) + 0.15 * powf(93.885 - z, -1.253));
    let am = minimum(airmass_absolute(relative, sun.pressure_pa), 12.0);
    let kt_prime = kt / (1.031 * exp(-1.4 / (0.9 + 9.4 / am)) + 0.1);
    (kt, am, clip(kt_prime, 0.0, 1.0))
}

/// DISC counts with a solar constant of 1370 W/m².
fn disc_extraterrestrial(sun: SunPosition) -> f64 {
    sun.dni_extra_w_m2 * (1370.0 / SOLAR_CONSTANT_W_M2)
}

/// How unsteady the sky is around a value, for [`dirint`]: the mean change of the
/// zenith-independent clearness index to the value before and the value after, from 0
/// (steady) to 1 (Perez et al. 1992, eq. 2 and 3; pvlib's `delta_kt_prime`).
///
/// Each value is a GHI in W/m² with its sun. A neighbour does not count when it is missing,
/// NaN, or has the sun below 3°; with none left the answer is `None`, and [`dirint`] works
/// without it. Give neighbours at most 1.5 hours away. With a sun from
/// [`sun::position_during`](crate::sun::position_during), give the interval's mean GHI: the
/// sunlit fraction is accounted for. NaN when the value itself or its sun is NaN and a
/// neighbour counts.
///
/// ```
/// use renewables::{Site, UtcTime, irradiance, sun};
/// let site = Site::new(52.52, 13.40, 34.0)?;
/// let at = |hour| sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, hour, 0, 0).unwrap());
/// let steady = irradiance::stability_index((700.0, at(10)), Some((640.0, at(9))), Some((740.0, at(11))));
/// let broken = irradiance::stability_index((700.0, at(10)), Some((250.0, at(9))), Some((300.0, at(11))));
/// assert!(steady < broken);
/// assert_eq!(irradiance::stability_index((700.0, at(10)), None, None), None);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn stability_index(
    now: (f64, SunPosition),
    previous: Option<(f64, SunPosition)>,
    next: Option<(f64, SunPosition)>,
) -> Option<f64> {
    let kt_prime =
        |(ghi, sun): (f64, SunPosition)| clearness(ghi / clip(sun.sunlit_fraction, 0.0, 1.0), sun).2;
    let here = kt_prime(now);
    let (mut sum, mut count) = (0.0, 0.0);
    for neighbour in [previous, next].into_iter().flatten() {
        let there = kt_prime(neighbour);
        if neighbour.1.apparent_zenith_deg() <= DIRINT_MAX_ZENITH_DEG && !there.is_nan() {
            sum += (here - there).abs();
            count += 1.0;
        }
    }
    (count > 0.0).then_some(sum / count)
}

/// Splits GHI into DNI and DHI by DIRINT (Perez, Ineichen, Maxwell, Seals and Zelenka
/// 1992), as pvlib's `irradiance.dirint` without a dew point: Maxwell's DISC, corrected by
/// a table over the clearness, the zenith and how steady the sky is.
///
/// `stability` is [`stability_index`] of the value and its neighbours, or `None` for a
/// value on its own (pvlib's `use_delta_kt_prime=False`); 0 to 1, clipped. On ten German
/// stations from 2023 to 2025 (hourly means, against measured diffuse irradiance) the
/// RMSE of the beam is 21 % with neighbours and 23 % without, against 25 % for [`erbs`];
/// of the light on east and west roofs 6.0 %, 6.3 % and 7.5 %.
///
/// DNI is 0 and DHI equals GHI when the zenith exceeds 87° or GHI is negative. DNI never
/// exceeds `GHI / cos z`, so `DHI + DNI · cos z = GHI`.
/// NaN in GHI, the sun or a given `stability` gives NaN.
///
/// Ignores water vapour and aerosol: both only show in GHI itself.
///
/// ```
/// use renewables::{Site, UtcTime, irradiance, sun};
/// let site = Site::new(52.52, 13.40, 34.0)?;
/// let at = |hour| sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, hour, 0, 0).unwrap());
/// let (before, now, after) = ((640.0, at(9)), (740.0, at(10)), (800.0, at(11)));
/// let c = irradiance::dirint(740.0, at(10), irradiance::stability_index(now, Some(before), Some(after)));
/// assert!((c.dhi + c.dni * at(10).cos_zenith() - 740.0).abs() < 1e-9);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn dirint(ghi_w_m2: f64, sun: SunPosition, stability: Option<f64>) -> Components {
    match night(sun) {
        Some(v) if v.is_nan() => return Components::NAN,
        Some(_) => return Components::NIGHT,
        None => {}
    }
    let ghi = ghi_w_m2;
    let z = sun.apparent_zenith_deg();
    let (kt, am, kt_prime) = clearness(ghi, sun);
    if kt_prime.is_nan() || stability.is_some_and(f64::is_nan) {
        return Components::NAN;
    }
    if z > DIRINT_MAX_ZENITH_DEG || ghi < 0.0 {
        return Components { ghi, dni: 0.0, dhi: ghi };
    }
    let coefficient = DIRINT
        .get(bin(kt_prime, &[0.24, 0.4, 0.56, 0.7, 0.8]))
        .and_then(|t| t.get(bin(z, &[25.0, 40.0, 55.0, 70.0, 80.0])))
        .and_then(|t| t.get(stability.map_or(6, |s| bin(s, &[0.015, 0.035, 0.07, 0.15, 0.3]))))
        .copied()
        .unwrap_or(f64::NAN);
    let cos_z = cosd(z);
    let disc = maximum(disc_kn(kt, am) * disc_extraterrestrial(sun), 0.0);
    let beam = disc * coefficient;
    if !beam.is_finite() {
        return Components::NAN; // no such irradiance above the atmosphere
    }
    let dni = minimum(beam, ghi / cos_z);
    Components { ghi, dni, dhi: maximum(ghi - dni * cos_z, 0.0) }
}

/// DISC's direct clearness index (Maxwell 1987; pvlib's `_disc_kn`).
fn disc_kn(kt: f64, am: f64) -> f64 {
    let (a, b, c) = if kt <= 0.6 {
        (
            0.512 + kt * (-1.56 + kt * (2.286 - 2.222 * kt)),
            0.37 + 0.962 * kt,
            -0.28 + kt * (0.932 - 2.048 * kt),
        )
    } else {
        (
            -5.743 + kt * (21.77 + kt * (-27.49 + 11.56 * kt)),
            41.4 + kt * (-118.5 + kt * (66.05 + 31.9 * kt)),
            -47.01 + kt * (184.2 + kt * (-222.0 + 73.81 * kt)),
        )
    };
    let clear = 0.866 + am * (-0.122 + am * (0.0121 + am * (-0.000_653 + 1.4e-5 * am)));
    clear - (a + b * exp(c * am))
}

/// The bin of `x`: how many of the ascending `edges` it has reached.
fn bin(x: f64, edges: &[f64]) -> usize {
    edges.iter().filter(|&&e| x >= e).count()
}

/// The averaging period of the GHI that [`engerer2`] splits: it picks the model's
/// coefficient set (Bright and Engerer 2019). Required, never defaulted: an hourly mean
/// and a one-minute value of the same sky split differently.
///
/// ```compile_fail,E0599
/// let r = renewables::irradiance::Resolution::default(); // no default resolution
/// ```
///
/// ```compile_fail,E0061
/// # use renewables::{Site, UtcTime, irradiance, sun};
/// # let s = sun::position(Site::new(52.5, 13.4, 34.0).unwrap(), UtcTime::from_unix(0));
/// let c = irradiance::engerer2(500.0, 800.0, s); // which resolution? the compiler asks
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Resolution {
    /// One-minute means (or instantaneous values).
    OneMinute,
    /// Five-minute means.
    FiveMinutes,
    /// Ten-minute means.
    TenMinutes,
    /// Quarter-hour means: satellite products, meters, the European market interval.
    FifteenMinutes,
    /// Half-hour means.
    ThirtyMinutes,
    /// Hourly means: most weather forecasts and reanalyses.
    Hourly,
}

impl Resolution {
    /// The averaging period in minutes.
    ///
    /// ```
    /// use renewables::irradiance::Resolution;
    /// assert_eq!(Resolution::FifteenMinutes.minutes(), 15.0);
    /// ```
    #[must_use]
    pub const fn minutes(self) -> f64 {
        match self {
            Self::OneMinute => 1.0,
            Self::FiveMinutes => 5.0,
            Self::TenMinutes => 10.0,
            Self::FifteenMinutes => 15.0,
            Self::ThirtyMinutes => 30.0,
            Self::Hourly => 60.0,
        }
    }

    /// `(C, β₀, β₁, β₂, β₃, β₄, β₅)`, as bsrn's `ENGERER2_PARAMS`.
    const fn engerer2(self) -> [f64; 7] {
        match self {
            Self::OneMinute => {
                [0.105_620, -4.133_20, 8.257_80, 0.010_087_0, 0.000_888_010, -4.930_20, 0.443_780]
            }
            Self::FiveMinutes => {
                [0.093_936_0, -4.577_10, 8.464_10, 0.010_012_0, 0.003_975_00, -4.392_10, 0.393_310]
            }
            Self::TenMinutes => {
                [0.079_965_0, -4.853_90, 8.476_40, 0.018_849_0, 0.005_149_70, -4.145_70, 0.374_660]
            }
            Self::FifteenMinutes => {
                [0.065_972_0, -4.721_10, 8.329_40, 0.009_544_40, 0.005_349_30, -4.169_00, 0.395_260]
            }
            Self::ThirtyMinutes => {
                [0.032_675_0, -4.868_10, 8.186_70, 0.015_829_0, 0.005_992_20, -4.030_40, 0.473_710]
            }
            Self::Hourly => {
                [-0.009_753_90, -5.316_90, 8.508_40, 0.013_241_0, 0.007_435_60, -3.032_90, 0.564_030]
            }
        }
    }
}

/// Splits GHI into DNI and DHI by Engerer2 (Engerer 2015, refitted on worldwide data at
/// each averaging period by Bright and Engerer 2019), as bsrn's `engerer2_separation`.
///
/// Besides the clearness index it reads the clear-sky GHI (how far the sky is from clear:
/// `ΔKtc`), the apparent solar time and the zenith, and the share of GHI above the clear
/// sky (`K_de`, cloud enhancement). Bring the clear-sky GHI from
/// [`clear_sky_ineichen`] (or any clear-sky model) for the same sun, and name the
/// averaging period of the data: the coefficients differ.
///
/// Uses the geometric zenith and the sun's [`SunPosition::dni_extra_w_m2`] and
/// [`SunPosition::solar_time_h`]. DNI is 0 and DHI equals GHI when the zenith exceeds 87°
/// or GHI or DNI is negative. Night policy applies; NaN in gives NaN out.
///
/// ```
/// use renewables::irradiance::{self, Resolution};
/// use renewables::{Site, UtcTime, sun};
///
/// let site = Site::new(52.52, 13.40, 34.0)?;
/// let s = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
/// let clear = irradiance::clear_sky_ineichen(s, site, 3.0).ghi;
/// let broken_clouds = irradiance::engerer2(0.6 * clear, clear, s, Resolution::Hourly);
/// let blue_sky = irradiance::engerer2(clear, clear, s, Resolution::Hourly);
/// assert!(blue_sky.dni > broken_clouds.dni);
/// assert!(blue_sky.dhi < 0.25 * blue_sky.ghi);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn engerer2(ghi_w_m2: f64, ghi_clear_w_m2: f64, sun: SunPosition, resolution: Resolution) -> Components {
    match night(sun) {
        Some(v) if v.is_nan() => return Components::NAN,
        Some(_) => return Components::NIGHT,
        None => {}
    }
    let [c, b0, b1, b2, b3, b4, b5] = resolution.engerer2();
    let k = logistic_k(ghi_w_m2, ghi_clear_w_m2, sun, c, [b0, b1, b2, b3, b4, b5], true, 0.0);
    split_by_k(ghi_w_m2, k, sun)
}

/// The diffuse fraction of the Engerer2 family: `C + (1 − C) / (1 + exp(β₀ + β₁ Kt + β₂ AST
/// + β₃ Z + β₄ ΔKtc + extra)) + β₅ K_de`, clipped to [0, 1] (NaN stays NaN). Engerer2 clips
/// `Kt` to [0, 1]; bsrn's YANG4 does not.
fn logistic_k(
    ghi: f64,
    ghi_clear: f64,
    sun: SunPosition,
    c: f64,
    b: [f64; 6],
    clip_kt: bool,
    extra: f64,
) -> f64 {
    let [b0, b1, b2, b3, b4, b5] = b;
    let z = sun.zenith_deg();
    let cos_z = cosd(z);
    let mu0 = maximum(cos_z, 0.0);
    let e0n = sun.dni_extra_w_m2;
    let ghi_extra = e0n * maximum(mu0, 0.065);
    let kt = if clip_kt { clip(ghi / (e0n * maximum(cos_z, 0.065)), 0.0, 1.0) } else { ghi / ghi_extra };
    let ktc = if ghi_extra > 0.0 { ghi_clear / ghi_extra } else { f64::NAN };
    let dktc = ktc - kt;
    let k_de = if ghi - ghi_clear > 0.015 && ghi > 0.0 { (ghi - ghi_clear) / ghi } else { 0.0 };
    let k = c
        + (1.0 - c) / (1.0 + exp(b0 + b1 * kt + b2 * sun.solar_time_h + b3 * z + b4 * dktc + extra))
        + b5 * k_de;
    clip(k, 0.0, 1.0)
}

/// GHI split by a diffuse fraction, bsrn's `_k_to_dhi_bni`: DNI 0 and DHI = GHI beyond 87°
/// or for a negative GHI or DNI.
fn split_by_k(ghi: f64, k: f64, sun: SunPosition) -> Components {
    let z = sun.zenith_deg();
    let mu0 = maximum(cosd(z), 0.0);
    let dhi = ghi * k;
    let dni = (ghi - dhi) / mu0;
    if z > 87.0 || ghi < 0.0 || dni < 0.0 || mu0 <= 0.0 {
        Components { ghi, dni: 0.0, dhi: ghi }
    } else {
        Components { ghi, dni, dhi }
    }
}

/// Engerer2's diffuse fraction of one hour, the input [`yang4`] reads: the hour's mean GHI
/// and clear-sky GHI from its sub-hourly `(ghi, ghi_clear)` samples, with the sun at the
/// middle of the hour and the hourly coefficients, as bsrn's `yang4_separation` resamples.
///
/// NaN values are skipped in each mean; with half the GHI samples or more missing, or the
/// sun below the horizon at mid-hour, the result is NaN. Give the samples of the hour that
/// ends at a full hour, (h − 1, h], and the sun at h − 30 min.
#[must_use]
pub fn hourly_diffuse_fraction(
    samples: impl IntoIterator<Item = (f64, f64)>,
    sun_mid_hour: SunPosition,
) -> f64 {
    let (mut n, mut n_ghi, mut sum_ghi, mut n_clear, mut sum_clear) = (0u32, 0u32, 0.0, 0u32, 0.0);
    for (ghi, clear) in samples {
        n += 1;
        if !ghi.is_nan() {
            n_ghi += 1;
            sum_ghi += ghi;
        }
        if !clear.is_nan() {
            n_clear += 1;
            sum_clear += clear;
        }
    }
    if f64::from(n_ghi) <= f64::from(n) / 2.0 || night(sun_mid_hour).is_some() {
        return f64::NAN;
    }
    let ghi = sum_ghi / f64::from(n_ghi);
    let clear = if n_clear == 0 { f64::NAN } else { sum_clear / f64::from(n_clear) };
    let [c, b0, b1, b2, b3, b4, b5] = Resolution::Hourly.engerer2();
    logistic_k(ghi, clear, sun_mid_hour, c, [b0, b1, b2, b3, b4, b5], true, 0.0)
}

/// Splits one-minute GHI into DNI and DHI by YANG4 (Yang 2021, the YANG2 coefficients from
/// SURFRAD), as bsrn's `yang4_separation`: Engerer2's predictors plus the hour's Engerer2
/// diffuse fraction, a temporal-resolution cascade that captures how clouds move within the
/// hour.
///
/// The best one-minute separation model in Yang's (2022) comparison at 126 stations.
/// `hourly_k` comes from [`hourly_diffuse_fraction`] over the minutes of the hour this one
/// falls in. Without sub-hourly data use [`engerer2`].
///
/// Uses the geometric zenith, [`SunPosition::dni_extra_w_m2`] and
/// [`SunPosition::solar_time_h`]. DNI is 0 and DHI equals GHI beyond 87° or for a negative
/// GHI or DNI. Night policy applies; NaN in gives NaN out (a NaN `hourly_k` too, unless the
/// sun is beyond 87°).
///
/// ```
/// use renewables::irradiance;
/// use renewables::{Site, UtcTime, sun};
///
/// let site = Site::new(52.52, 13.40, 34.0)?;
/// let at = |m: i64| UtcTime::from_unix(1_782_036_000 + 60 * m); // 21 June 2026, 10:00 UTC
/// let minutes: Vec<_> = (1..=60)
///     .map(|m| {
///         let s = sun::position(site, at(m));
///         let clear = irradiance::clear_sky_ineichen(s, site, 3.0).ghi;
///         let ghi = if m % 20 < 8 { 0.35 * clear } else { clear }; // a cloud every 20 minutes
///         (s, ghi, clear)
///     })
///     .collect();
/// let mid_hour = sun::position(site, at(30));
/// let broken = irradiance::hourly_diffuse_fraction(minutes.iter().map(|&(_, g, c)| (g, c)), mid_hour);
/// let blue = irradiance::hourly_diffuse_fraction(minutes.iter().map(|&(_, _, c)| (c, c)), mid_hour);
///
/// // Minute 51 is clear; in a broken hour, cloud edges add diffuse light.
/// let (s, ghi, clear) = minutes[50];
/// let in_broken_hour = irradiance::yang4(ghi, clear, s, broken);
/// let in_blue_hour = irradiance::yang4(ghi, clear, s, blue);
/// assert!(in_broken_hour.dhi > 1.5 * in_blue_hour.dhi);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn yang4(ghi_w_m2: f64, ghi_clear_w_m2: f64, sun: SunPosition, hourly_k: f64) -> Components {
    match night(sun) {
        Some(v) if v.is_nan() => return Components::NAN,
        Some(_) => return Components::NIGHT,
        None => {}
    }
    let k = logistic_k(
        ghi_w_m2,
        ghi_clear_w_m2,
        sun,
        0.0361,
        [-0.5744, 4.3184, -0.0011, 0.0004, -4.7952, 1.4414],
        false,
        -2.8396 * hourly_k,
    );
    split_by_k(ghi_w_m2, k, sun)
}

/// Beam irradiance on a plane: `max(DNI · cos θ, 0)` (pvlib's `beam_component`).
fn beam(dni: f64, sun: SunPosition, surface: Surface) -> f64 {
    maximum(dni * cos_incidence(sun, surface), 0.0)
}

/// Ground-reflected irradiance on a plane in W/m²: `GHI · albedo · (1 − cos β) / 2`
/// (pvlib's `get_ground_diffuse`). Assumes an infinite, uniform, diffusely reflecting
/// ground. Not subject to the night policy: it is a function of GHI only.
#[must_use]
pub fn ground_diffuse(ghi_w_m2: f64, surface: Surface, albedo: f64) -> f64 {
    ghi_w_m2 * albedo * (1.0 - cosd(surface.tilt_deg())) * 0.5
}

fn transpose(
    c: Components,
    sun: SunPosition,
    surface: Surface,
    albedo: f64,
    sky: impl FnOnce() -> (f64, f64),
) -> PlaneOfArray {
    match night(sun) {
        Some(v) if v.is_nan() => PlaneOfArray::NAN,
        Some(_) => PlaneOfArray::NIGHT,
        None => {
            let (sky_diffuse, circumsolar) = sky();
            PlaneOfArray {
                beam: beam(c.dni, sun, surface),
                circumsolar,
                sky_diffuse,
                ground_diffuse: ground_diffuse(c.ghi, surface, albedo),
            }
        }
    }
}

/// Irradiance on a plane with an isotropic sky (Liu and Jordan 1963; pvlib's
/// `isotropic`): sky diffuse `DHI · (1 + cos β) / 2`, plus beam and ground. A horizontal
/// plane receives exactly GHI when the components close (`GHI = DHI + DNI cos z`).
///
/// Ignores circumsolar brightening and horizon brightening: underestimates sunny-day
/// irradiance on planes facing the sun.
#[must_use]
pub fn isotropic(c: Components, sun: SunPosition, surface: Surface, albedo: f64) -> PlaneOfArray {
    transpose(c, sun, surface, albedo, || (c.dhi * (1.0 + cosd(surface.tilt_deg())) * 0.5, 0.0))
}

/// Irradiance on a plane by Hay and Davies (1980), as pvlib's `haydavies`: the sky diffuse
/// is split into a circumsolar part (anisotropy index `DNI / E₀`) projected like the beam
/// and an isotropic rest. `Rb = max(cos θ, 0) / max(cos z, 0.01745)`.
///
/// Ignores horizon brightening ([`hdkr`] adds it).
#[must_use]
pub fn hay_davies(c: Components, sun: SunPosition, surface: Surface, albedo: f64) -> PlaneOfArray {
    transpose(c, sun, surface, albedo, || {
        let rb = maximum(cos_incidence(sun, surface), 0.0) / maximum(sun.cos_zenith(), 0.01745);
        let ai = c.dni / sun.dni_extra_w_m2;
        let term2 = 0.5 * (1.0 + cosd(surface.tilt_deg()));
        let iso = maximum(c.dhi * (1.0 - ai) * term2, 0.0);
        let circ = maximum(c.dhi * (ai * rb), 0.0);
        (iso, circ)
    })
}

/// Irradiance on a plane by Hay, Davies, Klucher and Reindl (Reindl et al. 1990), as
/// pvlib's `reindl`: Hay–Davies plus a horizon-brightening term
/// `√(HB / GHI) · sin³(β / 2)` with `HB = max(DNI cos z, 0)`.
///
/// Ignores the circumsolar disc's size and the sky's brightness distribution beyond these
/// three parts (Perez models both). Valid for any plane; the beam ratio's denominator is
/// floored at cos 89° as in pvlib.
#[must_use]
pub fn hdkr(c: Components, sun: SunPosition, surface: Surface, albedo: f64) -> PlaneOfArray {
    transpose(c, sun, surface, albedo, || {
        let cz = sun.cos_zenith();
        let rb = maximum(cos_incidence(sun, surface), 0.0) / maximum(cz, 0.01745);
        let ai = c.dni / sun.dni_extra_w_m2;
        let hb = maximum(c.dni * cz, 0.0);
        let svf = (1.0 + cosd(surface.tilt_deg())) / 2.0;
        // pvlib: 0 where GHI == 0 (and NaN stays NaN through the division).
        #[allow(clippy::float_cmp)]
        let hb_to_ghi = if c.ghi == 0.0 { 0.0 } else { hb / c.ghi };
        let h = sqrt(hb_to_ghi) * powi(sind(surface.tilt_deg() / 2.0), 3);
        let term1 = (1.0 - ai) * svf;
        let term2 = ai * rb;
        let term3 = term1 * h;
        (c.dhi * (term1 + term3), c.dhi * term2)
    })
}

/// Perez's 1990 coefficients (`allsitescomposite1990`): F11, F12, F13, F21, F22, F23 per
/// clearness bin, overcast to clear.
const PEREZ_1990: [[f64; 6]; 8] = [
    [-0.0080, 0.5880, -0.0620, -0.0600, 0.0720, -0.0220],
    [0.1300, 0.6830, -0.1510, -0.0190, 0.0660, -0.0290],
    [0.3300, 0.4870, -0.2210, 0.0550, -0.0640, -0.0260],
    [0.5680, 0.1870, -0.2950, 0.1090, -0.1520, -0.0140],
    [0.8730, -0.3920, -0.3620, 0.2260, -0.4620, 0.0010],
    [1.1320, -1.2370, -0.4120, 0.2880, -0.8230, 0.0560],
    [1.0600, -1.6000, -0.3590, 0.2640, -1.1270, 0.1310],
    [0.6780, -0.3270, -0.2500, 0.1560, -1.3770, 0.2510],
];

/// Upper edges of Perez's clearness bins 1 to 7 (bin 8 is above 6.2).
const PEREZ_BINS: [f64; 7] = [1.065, 1.23, 1.5, 1.95, 2.8, 4.5, 6.2];

/// Irradiance on a plane by Perez et al. (1990), as pvlib's `perez` with the
/// `allsitescomposite1990` coefficients and the Kasten–Young relative airmass of the
/// apparent zenith ([`crate::atmosphere::airmass_relative`]).
///
/// The sky is a dome, a circumsolar disc and a horizon band, weighted by the sky's
/// clearness `ε` (eight bins) and brightness `Δ = DHI · AM / E₀`. The most validated
/// transposition model for tilted planes (Loutzenhiser et al. 2007); `Grade::Forecast`
/// uses it.
///
/// Differences from pvlib: a daytime sky with DHI = DNI = 0 gives 0 (pvlib: NaN from 0/0);
/// NaN in any input gives NaN (pvlib turns a NaN airmass into 0).
///
/// Ignores the discontinuities between bins (pvlib's `perez_driesse` smooths them) and any
/// horizon obstruction (see `pv::Horizon`).
#[must_use]
pub fn perez(c: Components, sun: SunPosition, surface: Surface, albedo: f64) -> PlaneOfArray {
    transpose(c, sun, surface, albedo, || {
        #[allow(clippy::float_cmp)]
        let dark = c.dhi == 0.0 && c.dni == 0.0;
        if dark {
            return (0.0, 0.0);
        }
        let z_deg = sun.apparent_zenith_deg();
        let z = rad(z_deg);
        let delta = c.dhi * airmass_relative(z_deg) / sun.dni_extra_w_m2;
        let kz3 = 1.041 * powi(z, 3);
        let eps = ((c.dhi + c.dni) / c.dhi + kz3) / (1.0 + kz3);
        let f = if eps >= 0.0 {
            PEREZ_1990.get(PEREZ_BINS.iter().filter(|&&edge| edge <= eps).count()).copied()
        } else {
            None // negative or NaN clearness: pvlib's NaN coefficients
        };
        let [f11, f12, f13, f21, f22, f23] = f.unwrap_or([f64::NAN; 6]);
        let f1 = maximum(f11 + f12 * delta + f13 * z, 0.0);
        let f2 = f21 + f22 * delta + f23 * z;
        let a = maximum(cos_incidence(sun, surface), 0.0);
        let b = maximum(cosd(z_deg), cosd(85.0));
        let term1 = 0.5 * (1.0 - f1) * (1.0 + cosd(surface.tilt_deg()));
        let term2 = f1 * a / b;
        let term3 = f2 * sind(surface.tilt_deg());
        let total = maximum(c.dhi * (term1 + term2 + term3), 0.0);
        #[allow(clippy::float_cmp)]
        let none = total == 0.0;
        if none { (0.0, 0.0) } else { (c.dhi * term1 + c.dhi * term3, c.dhi * term2) }
    })
}

/// The cloudless atmosphere REST2 reads ([`clear_sky_rest2`]): aerosols, water vapour,
/// ozone and the ground, from a reanalysis (MERRA-2, CAMS) or a forecast.
///
/// Values outside REST2's ranges are clipped to them, as bsrn does: pressure 300 to
/// 1100 hPa, ozone 0 to 0.6 atm-cm, water 0 to 10 cm, Ångström α 0 to 2.5 and β 0 to 1.1,
/// albedo 0 to 1, NO₂ 0 to 0.03 atm-cm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rest2Atmosphere {
    /// Surface pressure, Pa.
    pub pressure_pa: f64,
    /// Ground albedo (MERRA-2 `ALBEDO`).
    pub albedo: f64,
    /// Ångström exponent α (MERRA-2 `ALPHA`; about 1.3 for continental aerosol).
    pub angstrom_alpha: f64,
    /// Ångström turbidity β, the aerosol optical depth at 1 µm (MERRA-2 `BETA`). From the
    /// optical depth at 550 nm: `β = τ₅₅₀ · 0.55^α`.
    pub angstrom_beta: f64,
    /// Total column ozone, atm-cm (MERRA-2 `TO3`; 300 Dobson units are 0.3).
    pub ozone_atm_cm: f64,
    /// Precipitable water, cm (MERRA-2 `TQV`; kg/m² divided by 10).
    pub precipitable_water_cm: f64,
    /// Total column NO₂, atm-cm; 0.0002 is bsrn's default.
    pub no2_atm_cm: f64,
}

/// REST2's air mass `1 / (μ₀ + a · Z^b / (c − Z)^d)` for a geometric zenith `Z` in degrees.
fn rest2_airmass(mu0: f64, z: f64, [a, b, c, d]: [f64; 4]) -> f64 {
    (1.0 / (mu0 + a * powf(z, b) / powf(c - z, d))).abs()
}

/// Clear-sky GHI, DNI and DHI by Gueymard's REST2 (2008), as bsrn's `rest2_model`: two
/// spectral bands, Rayleigh, mixed gases, ozone, NO₂, water vapour and aerosol
/// transmittances, and multiple reflection between ground and sky.
///
/// Among the best of 75 and 95 clear-sky models in worldwide benchmarks (Sun et al.
/// 2019, 2021), if its inputs are good: aerosol optical depth matters most. Without them use
/// [`clear_sky_ineichen`].
///
/// Uses the geometric zenith and the sun's [`SunPosition::dni_extra_w_m2`]. 0 while the
/// geometric zenith is 90° or more (the night policy covers the apparent sun). A negative
/// component, possible in implausible atmospheres, is NaN, as in bsrn.
///
/// ```
/// use renewables::irradiance::{self, Rest2Atmosphere};
/// use renewables::{Site, UtcTime, sun};
///
/// let site = Site::new(52.52, 13.40, 34.0)?;
/// let s = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
/// let alpha = 1.3;
/// let summer = Rest2Atmosphere {
///     pressure_pa: 101_000.0,
///     albedo: 0.2,
///     angstrom_alpha: alpha,
///     angstrom_beta: 0.12 * 0.55_f64.powf(alpha), // AOD 0.12 at 550 nm
///     ozone_atm_cm: 0.33,
///     precipitable_water_cm: 2.1,
///     no2_atm_cm: 0.0002,
/// };
/// let c = irradiance::clear_sky_rest2(s, summer);
/// assert!(c.ghi > 850.0 && c.dni > 800.0 && c.dhi < 150.0);
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
#[allow(clippy::many_single_char_names, clippy::too_many_lines)]
pub fn clear_sky_rest2(sun: SunPosition, atmosphere: Rest2Atmosphere) -> Components {
    match night(sun) {
        Some(v) if v.is_nan() => return Components::NAN,
        Some(_) => return Components::NIGHT,
        None => {}
    }
    let zenith = sun.zenith_deg();
    if zenith.is_nan() {
        return Components::NAN;
    }
    if zenith >= 90.0 {
        return Components::NIGHT;
    }
    let a = atmosphere;
    let ps = clip(a.pressure_pa / 100.0, 300.0, 1100.0);
    let uo = clip(a.ozone_atm_cm, 0.0, 0.6);
    let wv = clip(a.precipitable_water_cm, 0.0, 10.0);
    let alpha = clip(a.angstrom_alpha, 0.0, 2.5);
    let beta = clip(a.angstrom_beta, 0.0, 1.1);
    let rg = clip(a.albedo, 0.0, 1.0);
    let un = clip(a.no2_atm_cm, 0.0, 0.03);

    let z = clip(zenith, 0.0, 89.999);
    let mu0 = cos(rad(z));
    let ama = rest2_airmass(mu0, z, [0.16851, 0.18198, 95.318, 1.9542]);
    let amw = rest2_airmass(mu0, z, [0.10648, 0.11423, 93.781, 1.9203]);
    let amo = rest2_airmass(mu0, z, [1.0651, 0.6379, 101.8, 2.2694]);
    let am_r = rest2_airmass(mu0, z, [0.48353, 0.095846, 96.741, 1.754]);
    let am_re =
        ((ps / 1013.25) * (1.0 / (mu0 + 0.48353 * powf(z, 0.095846) / powf(96.741 - z, 1.754)))).abs();

    // Band 1 (0.29 to 0.70 µm).
    let tr1 =
        (1.0 + 1.8169 * am_re - 0.033454 * am_re * am_re) / (1.0 + 2.063 * am_re + 0.31978 * am_re * am_re);
    let tg1 = (1.0 + 0.95885 * am_re + 0.012871 * am_re * am_re)
        / (1.0 + 0.96321 * am_re + 0.015455 * am_re * am_re);
    let f1 = uo * (10.979 - 8.5421 * uo) / (1.0 + 2.0115 * uo + 40.189 * uo * uo);
    let f2 = uo * (-0.027589 - 0.005138 * uo) / (1.0 - 2.4857 * uo + 13.942 * uo * uo);
    let f3 = uo * (10.995 - 5.5001 * uo) / (1.0 + 1.6784 * uo + 42.406 * uo * uo);
    let to1 = (1.0 + f1 * amo + f2 * amo * amo) / (1.0 + f3 * amo);
    let g1 = (0.17499 + 41.654 * un - 2146.4 * un * un) / (1.0 + 22295. * un * un);
    let g2 = un * (-1.2134 + 59.324 * un) / (1.0 + 8847.8 * un * un);
    let g3 = (0.17499 + 61.658 * un + 9196.4 * un * un) / (1.0 + 74109. * un * un);
    let tn1 = minimum((1.0 + g1 * amw + g2 * amw * amw) / (1.0 + g3 * amw), 1.0);
    let tn1166 = minimum((1.0 + g1 * 1.66 + g2 * 1.66 * 1.66) / (1.0 + g3 * 1.66), 1.0);
    let h1 = wv * (0.065445 + 0.00029901 * wv) / (1.0 + 1.2728 * wv);
    let h2 = wv * (0.065687 + 0.0013218 * wv) / (1.0 + 1.2008 * wv);
    let tw1 = (1.0 + h1 * amw) / (1.0 + h2 * amw);
    let tw1166 = (1.0 + h1 * 1.66) / (1.0 + h2 * 1.66);
    let d0 = 0.57664 - 0.024743 * alpha;
    let d1 = (0.093942 - 0.2269 * alpha + 0.12848 * alpha * alpha) / (1.0 + 0.6418 * alpha);
    let d2 = (-0.093819 + 0.36668 * alpha - 0.12775 * alpha * alpha) / (1.0 - 0.11651 * alpha);
    let d3 = alpha * (0.15232 - 0.087214 * alpha + 0.012664 * alpha * alpha)
        / (1.0 - 0.90454 * alpha + 0.26167 * alpha * alpha);
    let ua1 = ln(1.0 + ama * beta);
    let lam1 = (d0 + d1 * ua1 + d2 * ua1 * ua1) / (1.0 + d3 * ua1 * ua1);
    let ta1 = (beta * powf(lam1, -alpha)).abs();
    let ta_1 = exp(-ama * ta1);
    let tas1 = exp(-ama * 0.92 * ta1);
    let br1 = 0.5 * (0.89013 - 0.0049558 * am_r + 0.000045721 * am_r * am_r);
    #[allow(clippy::approx_constant, reason = "Gueymard's published coefficient, not ln 2")]
    let ba = 1.0 - exp(-0.6931 - 1.8326 * mu0);
    let k0 = (3.715 + 0.368 * ama + 0.036294 * ama * ama) / (1.0 + 0.0009391 * ama * ama);
    let k1 = (-0.164 - 0.72567 * ama + 0.20701 * ama * ama) / (1.0 + 0.0019012 * ama * ama);
    let k2 = (-0.052288 + 0.31902 * ama + 0.17871 * ama * ama) / (1.0 + 0.0069592 * ama * ama);
    let fa1 = (k0 + k1 * ta1) / (1.0 + k2 * ta1);
    let rs1 = (0.13363 + 0.00077358 * alpha + beta * (0.37567 + 0.22946 * alpha) / (1.0 - 0.10832 * alpha))
        / (1.0 + beta * (0.84057 + 0.68683 * alpha) / (1.0 - 0.08158 * alpha));

    // Band 2 (0.70 to 4 µm): no ozone, no NO₂.
    let tr2 = (1.0 - 0.010394 * am_re) / (1.0 - 0.00011042 * am_re * am_re);
    let tg2 = (1.0 + 0.27284 * am_re - 0.00063699 * am_re * am_re) / (1.0 + 0.30306 * am_re);
    let c1 = wv * (19.566 - 1.6506 * wv + 1.0672 * wv * wv) / (1.0 + 5.4248 * wv + 1.6005 * wv * wv);
    let c2 = wv * (0.50158 - 0.14732 * wv + 0.047584 * wv * wv) / (1.0 + 1.1811 * wv + 1.0699 * wv * wv);
    let c3 = wv * (21.286 - 0.39232 * wv + 1.2692 * wv * wv) / (1.0 + 4.8318 * wv + 1.412 * wv * wv);
    let c4 = wv * (0.70992 - 0.23155 * wv + 0.096514 * wv * wv) / (1.0 + 0.44907 * wv + 0.75425 * wv * wv);
    let tw2 = (1.0 + c1 * amw + c2 * amw * amw) / (1.0 + c3 * amw + c4 * amw * amw);
    let tw2166 = (1.0 + c1 * 1.66 + c2 * 1.66 * 1.66) / (1.0 + c3 * 1.66 + c4 * 1.66 * 1.66);
    let e0 = (1.183 - 0.022989 * alpha + 0.020829 * alpha * alpha) / (1.0 + 0.11133 * alpha);
    let e1 = (-0.50003 - 0.18329 * alpha + 0.23835 * alpha * alpha) / (1.0 + 1.6756 * alpha);
    let e2 = (-0.50001 + 1.1414 * alpha + 0.0083589 * alpha * alpha) / (1.0 + 11.168 * alpha);
    let e3 = (-0.70003 - 0.73587 * alpha + 0.51509 * alpha * alpha) / (1.0 + 4.7665 * alpha);
    let ua2 = ln(1.0 + ama * beta);
    let lam2 = (e0 + e1 * ua2 + e2 * ua2 * ua2) / (1.0 + e3 * ua2);
    // bsrn takes this power in complex numbers: a negative λ₂ keeps its magnitude.
    let ta2 = beta.abs() * powf(lam2.abs(), -alpha);
    let ta_2 = exp(-ama * ta2);
    let tas2 = exp(-ama * 0.84 * ta2);
    let br2 = 0.5;
    let m0 = (3.4352 + 0.65267 * ama + 0.00034328 * ama * ama) / (1.0 + 0.034388 * powf(ama, 1.5));
    let m1 = (1.231 - 1.63853 * ama + 0.20667 * ama * ama) / (1.0 + 0.1451 * powf(ama, 1.5));
    let m2 = (0.8889 - 0.55063 * ama + 0.50152 * ama * ama) / (1.0 + 0.14865 * powf(ama, 1.5));
    let fa2 = (m0 + m1 * ta2) / (1.0 + m2 * ta2);
    let rs2 = (0.010191 + 0.00085547 * alpha + beta * (0.14618 + 0.062758 * alpha) / (1.0 - 0.19402 * alpha))
        / (1.0 + beta * (0.58101 + 0.17426 * alpha) / (1.0 - 0.17586 * alpha));

    let e0n1 = sun.dni_extra_w_m2 * 0.46512;
    let ebn1 = e0n1 * tr1 * tg1 * to1 * tn1 * tw1 * ta_1;
    let edp1 = e0n1
        * mu0
        * to1
        * tg1
        * tn1166
        * tw1166
        * (br1 * (1.0 - tr1) * powf(ta_1, 0.25) + ba * fa1 * tr1 * (1.0 - powf(tas1, 0.25)));
    let edd1 = rg * rs1 * (ebn1 * mu0 + edp1) / (1.0 - rg * rs1);
    let e0n2 = sun.dni_extra_w_m2 * 0.51951;
    let ebn2 = e0n2 * tr2 * tg2 * tw2 * ta_2;
    let edp2 = e0n2
        * mu0
        * tg2
        * tw2166
        * (br2 * (1.0 - tr2) * powf(ta_2, 0.25) + ba * fa2 * tr2 * (1.0 - powf(tas2, 0.25)));
    let edd2 = rg * rs2 * (ebn2 * mu0 + edp2) / (1.0 - rg * rs2);

    let dni = ebn1 + ebn2;
    let dhi = edp1 + edd1 + edp2 + edd2;
    let ghi = dni * mu0 + dhi;
    let negative_is_nan = |x: f64| if x < 0.0 { f64::NAN } else { x };
    Components { ghi: negative_is_nan(ghi), dni: negative_is_nan(dni), dhi: negative_is_nan(dhi) }
}

/// Clear-sky GHI, DNI and DHI by Ineichen and Perez (2002), as pvlib's
/// `Location.get_clearsky(model='ineichen')`: absolute airmass at the site's
/// standard-atmosphere pressure, Spencer extraterrestrial irradiance, no Perez enhancement.
///
/// `linke_turbidity` describes how hazy the atmosphere is: about 2 for clean mountain air, 3
/// to 4 for central Europe, 5 to 7 for polluted or humid air. pvlib looks it up in a
/// monthly climatology (SoDa, 9 MB) that is not embedded here: take the value for your site
/// and month from there or from CAMS.
///
/// Ignores clouds (it is a clear-sky model), and aerosol and water vapour beyond the single
/// turbidity number. Night policy applies.
#[must_use]
pub fn clear_sky_ineichen(sun: SunPosition, site: Site, linke_turbidity: f64) -> Components {
    match night(sun) {
        Some(v) if v.is_nan() => return Components::NAN,
        Some(_) => return Components::NIGHT,
        None => {}
    }
    let z = sun.apparent_zenith_deg();
    let alt = site.altitude_m();
    let tl = linke_turbidity;
    let am = airmass_absolute(airmass_relative(z), pressure_at_altitude(alt));
    let e0 = sun.dni_extra_w_m2;
    let cos_zenith = maximum(cosd(z), 0.0);
    let fh1 = exp(-alt / 8000.0);
    let fh2 = exp(-alt / 1250.0);
    let cg1 = 5.09e-05 * alt + 0.868;
    let cg2 = 3.92e-05 * alt + 0.0387;
    let g = exp(-cg2 * am * (fh1 + fh2 * (tl - 1.0)));
    let ghi = cg1 * e0 * cos_zenith * tl / tl * maximum(g, 0.0);
    let b = 0.664 + 0.163 / fh1;
    let bnci = e0 * maximum(b * exp(-0.09 * am * (tl - 1.0)), 0.0);
    let bnci_2 = (1.0 - (0.1 - 0.2 * exp(-tl)) / (0.1 + 0.882 / fh1)) / cos_zenith;
    let bnci_2 = ghi * minimum(maximum(bnci_2, 0.0), 1e20);
    let dni = minimum(bnci, bnci_2);
    Components { ghi, dni, dhi: ghi - dni * cos_zenith }
}
