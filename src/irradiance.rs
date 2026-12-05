//! Irradiance: extraterrestrial, clear sky, decomposition of GHI, and transposition onto a
//! plane.
//!
//! Every function here follows the night policy: when the sun's apparent elevation is at or
//! below 0°, every output is exactly 0 whatever the weather says. NaN in an input the
//! output depends on gives NaN.

use crate::atmosphere::{airmass_absolute, airmass_relative, pressure_at_altitude};
use crate::math::{clip, cosd, exp, maximum, minimum, powi, rad, sind, sqrt};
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

    const NAN: Self =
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
fn night(sun: SunPosition) -> Option<f64> {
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
/// water vapour) and altitude; a rough envelope, not a forecast.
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
    let ghi = ghi_w_m2;
    let z = sun.zenith_deg();
    let cos_z = cosd(z);
    let mu0 = maximum(cos_z, 0.0);
    let e0n = sun.dni_extra_w_m2;
    let kt = clip(ghi / (e0n * maximum(cos_z, 0.065)), 0.0, 1.0);
    let ghi_extra = e0n * maximum(mu0, 0.065);
    let ktc = if ghi_extra > 0.0 { ghi_clear_w_m2 / ghi_extra } else { f64::NAN };
    let dktc = ktc - kt;
    let k_de = if ghi - ghi_clear_w_m2 > 0.015 && ghi > 0.0 { (ghi - ghi_clear_w_m2) / ghi } else { 0.0 };
    let k =
        c + (1.0 - c) / (1.0 + exp(b0 + b1 * kt + b2 * sun.solar_time_h + b3 * z + b4 * dktc)) + b5 * k_de;
    let dhi = ghi * clip(k, 0.0, 1.0);
    let dni = (ghi - dhi) / mu0;
    if z > 87.0 || ghi < 0.0 || dni < 0.0 || mu0 <= 0.0 {
        Components { ghi, dni: 0.0, dhi: ghi }
    } else {
        Components { ghi, dni, dhi }
    }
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
