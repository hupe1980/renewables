//! Quality control of measured irradiance: the BSRN limits and comparisons of Long and Shi
//! (2008), as the `bsrn` package's `qc` tests.
//!
//! A pyranometer drifts, a tracker stops, a dome ices over, a logger writes the wrong
//! column. Before measured irradiance settles a lost-energy claim or trains a model, check
//! each value against what the sun allows ([`ghi`], [`dni`], [`dhi`]) and the three against
//! each other ([`closure_holds`], [`diffuse_ratio_holds`]); [`check`] runs them all.
//!
//! ```
//! use renewables::irradiance::Components;
//! use renewables::{Site, UtcTime, quality, sun};
//!
//! let s = sun::position(Site::new(52.52, 13.40, 34.0)?, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
//! let measured = Components { ghi: 820.0, dni: 790.0, dhi: 140.0 };
//! assert!(quality::check(measured, s).passes());
//!
//! // The DNI and DHI columns swapped by the logger: the three no longer add up.
//! let swapped = Components { ghi: 820.0, dni: 140.0, dhi: 790.0 };
//! let report = quality::check(swapped, s);
//! assert!(!report.closure && !report.passes());
//! # Ok::<(), renewables::Error>(())
//! ```
//!
//! The zenith is the geometric one and the extraterrestrial irradiance the sun's
//! [`SunPosition::dni_extra_w_m2`]. A flag is not a verdict: an extremely rare value may be
//! real (cloud enhancement), and a failed comparison says one of the three is wrong, not
//! which.

use crate::error::{self, Error};
use crate::irradiance::{Components, Resolution};
use crate::math::{cosd, maximum, powf, round_ties_even, sqrt};
use crate::sun::SunPosition;

/// Where a value lies against the BSRN limits for the sun's position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Within the extremely rare limits.
    Plausible,
    /// Within the physically possible limits but outside the extremely rare ones: keep it,
    /// look at it.
    ExtremelyRare,
    /// Outside the physically possible limits: a fault, not weather.
    PhysicallyImpossible,
    /// NaN: no value to judge.
    Missing,
}

/// Every test on one set of components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Report {
    /// [`ghi`].
    pub ghi: Level,
    /// [`dni`].
    pub dni: Level,
    /// [`dhi`].
    pub dhi: Level,
    /// [`closure_holds`].
    pub closure: bool,
    /// [`diffuse_ratio_holds`].
    pub diffuse_ratio: bool,
}

impl Report {
    /// `true` when all three values are [`Level::Plausible`] and both comparisons hold.
    #[must_use]
    pub fn passes(self) -> bool {
        self.ghi == Level::Plausible
            && self.dni == Level::Plausible
            && self.dhi == Level::Plausible
            && self.closure
            && self.diffuse_ratio
    }
}

/// Every test: the three levels and the two comparisons.
#[must_use]
pub fn check(c: Components, sun: SunPosition) -> Report {
    Report {
        ghi: ghi(c.ghi, sun),
        dni: dni(c.dni, sun),
        dhi: dhi(c.dhi, sun),
        closure: closure_holds(c, sun),
        diffuse_ratio: diffuse_ratio_holds(c, sun),
    }
}

/// GHI in W/m² against `[−4, 1.5 · E₀ · μ₀^1.2 + 100]` (physically possible) and
/// `[−2, 1.2 · E₀ · μ₀^1.2 + 50]` (extremely rare), with `μ₀ = max(cos z, 0)`.
#[must_use]
pub fn ghi(ghi_w_m2: f64, sun: SunPosition) -> Level {
    let (e, m) = (sun.dni_extra_w_m2, mu0_pow(sun, 1.2));
    level(ghi_w_m2, (-4.0, 1.5 * e * m + 100.0), (-2.0, 1.2 * e * m + 50.0))
}

/// DNI in W/m² against `[−4, E₀]` (physically possible) and `[−2, 0.95 · E₀ · μ₀^0.2 + 10]`
/// (extremely rare).
#[must_use]
pub fn dni(dni_w_m2: f64, sun: SunPosition) -> Level {
    let e = sun.dni_extra_w_m2;
    level(dni_w_m2, (-4.0, e), (-2.0, 0.95 * e * mu0_pow(sun, 0.2) + 10.0))
}

/// DHI in W/m² against `[−4, 0.95 · E₀ · μ₀^1.2 + 50]` (physically possible) and
/// `[−2, 0.75 · E₀ · μ₀^1.2 + 30]` (extremely rare).
#[must_use]
pub fn dhi(dhi_w_m2: f64, sun: SunPosition) -> Level {
    let (e, m) = (sun.dni_extra_w_m2, mu0_pow(sun, 1.2));
    level(dhi_w_m2, (-4.0, 0.95 * e * m + 50.0), (-2.0, 0.75 * e * m + 30.0))
}

/// `true` when GHI agrees with `DNI · cos z + DHI`: within 8 % at zenith ≤ 75°, within 15 %
/// above. Holds trivially where it is not tested: GHI ≤ 50 W/m² (or NaN), or no zenith.
/// Fails when the sum is not positive or a component is NaN while GHI is tested.
#[must_use]
pub fn closure_holds(c: Components, sun: SunPosition) -> bool {
    let z = sun.zenith_deg();
    let sum = c.dni * cosd(z) + c.dhi;
    let ratio = if sum > 0.0 { (c.ghi / sum - 1.0).abs() } else { f64::NAN };
    let low = !(z <= 75.0 && c.ghi > 50.0) || ratio <= 0.08;
    let high = !(z > 75.0 && c.ghi > 50.0) || ratio <= 0.15;
    low && high
}

/// `true` when the diffuse fraction `DHI / GHI` stays below 1.05 at zenith < 75°, below
/// 1.1 above. Holds trivially where it is not tested: GHI ≤ 50 W/m², DHI ≤ 0, or NaN.
#[must_use]
pub fn diffuse_ratio_holds(c: Components, sun: SunPosition) -> bool {
    let z = sun.zenith_deg();
    let k = if c.ghi > 0.0 { c.dhi / c.ghi } else { f64::NAN };
    let tested = c.ghi > 50.0 && k > 0.0;
    let low = !(z < 75.0 && tested) || k < 1.05;
    let high = !(z >= 75.0 && tested) || k < 1.1;
    low && high
}

fn mu0_pow(sun: SunPosition, exponent: f64) -> f64 {
    powf(maximum(cosd(sun.zenith_deg()), 0.0), exponent)
}

fn level(value: f64, possible: (f64, f64), rare: (f64, f64)) -> Level {
    if value.is_nan() {
        Level::Missing
    } else if value < possible.0 || value > possible.1 {
        Level::PhysicallyImpossible
    } else if value < rare.0 || value > rare.1 {
        Level::ExtremelyRare
    } else {
        Level::Plausible
    }
}

// ── Clear-sky periods ─────────────────────────────────────────────────────────────────────

/// The thresholds of [`detect_clear_sky`], pvlib's `detect_clearsky` keywords.
///
/// Start from [`ClearSkyLimits::RENO_HANSEN`] (one-minute data) or
/// [`ClearSkyLimits::jordan_hansen`] (1 to 30 minutes) and change a field if you must:
/// `ClearSkyLimits { window_min: 15.0, ..ClearSkyLimits::RENO_HANSEN }`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClearSkyLimits {
    /// Length of the sliding window in minutes; it must hold at least three samples.
    pub window_min: f64,
    /// Largest difference of the window means, measured against scaled clear sky, W/m².
    pub mean_diff_w_m2: f64,
    /// Largest difference of the window maxima, W/m².
    pub max_diff_w_m2: f64,
    /// Lowest line length of the measured series minus that of the clear sky.
    pub lower_line_length: f64,
    /// Highest line length difference.
    pub upper_line_length: f64,
    /// Largest standard deviation of the measured slopes over the window mean, 1/min.
    pub var_diff: f64,
    /// Largest change between successive differences of measured and clear sky, W/m².
    pub slope_dev_w_m2: f64,
    /// Most rescalings of the clear sky; at least 1.
    pub max_iterations: u32,
}

impl ClearSkyLimits {
    /// Reno and Hansen (2016), pvlib's defaults: a ten-minute window on one-minute GHI.
    pub const RENO_HANSEN: Self = Self {
        window_min: 10.0,
        mean_diff_w_m2: 75.0,
        max_diff_w_m2: 75.0,
        lower_line_length: -5.0,
        upper_line_length: 10.0,
        var_diff: 0.005,
        slope_dev_w_m2: 8.0,
        max_iterations: 20,
    };

    /// Jordan and Hansen (2023), Table 1, interpolated for the data's resolution (pvlib's
    /// `infer_limits=True`). Fitted for 1 to 30 minutes: hourly data leaves two samples in
    /// the 120-minute window, which [`detect_clear_sky`] refuses.
    #[must_use]
    pub fn jordan_hansen(resolution: Resolution) -> Self {
        let m = resolution.minutes();
        let at = |values: [f64; 4]| interp(m, [1.0, 5.0, 15.0, 30.0], values);
        Self {
            window_min: at([50.0, 60.0, 90.0, 120.0]),
            mean_diff_w_m2: at([75.0, 75.0, 75.0, 75.0]),
            max_diff_w_m2: at([60.0, 65.0, 75.0, 90.0]),
            lower_line_length: at([-45.0, -45.0, -45.0, -45.0]),
            upper_line_length: at([80.0, 80.0, 80.0, 80.0]),
            var_diff: at([0.005, 0.01, 0.032, 0.07]),
            slope_dev_w_m2: at([50.0, 60.0, 75.0, 96.0]),
            max_iterations: 20,
        }
    }
}

/// What [`detect_clear_sky`] found besides the flags.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    /// The factor on the clear-sky series that best fits the clear samples (least squares):
    /// below 1 when the clear-sky model is too bright for the site, as pvlib's `alpha`.
    pub alpha: f64,
    /// Rescalings run.
    pub iterations: u32,
    /// `false` when `alpha` still moved after `max_iterations` (pvlib warns).
    pub converged: bool,
    /// Samples flagged clear.
    pub clear_samples: usize,
}

/// Flags the clear-sky samples of a measured irradiance series by Reno and Hansen (2016),
/// as pvlib's `detect_clearsky`.
///
/// A window of samples is clear when its mean, maximum, line length, slope variability
/// and largest slope change all agree with the clear-sky series; a sample is clear when any
/// clear window holds it. The clear sky is then rescaled to the clear samples and the test
/// repeated until the scale settles. `measured_w_m2` and `clear_sky_w_m2` hold one value per
/// instant, equally spaced at `resolution`, on the same plane (GHI, or POA as Jordan and
/// Hansen 2023 extended it); `clear` receives the flags. A window with a NaN is not clear.
///
/// Use the clear samples to calibrate a plant (orientation, peak power, soiling) or to judge
/// a clear-sky model; the detection itself is no proof of clear sky.
///
/// # Errors
///
/// [`Error::LengthMismatch`] when `clear_sky_w_m2` or `clear` differs in length from
/// `measured_w_m2`; [`Error::OutOfRange`] when the window holds fewer than three samples,
/// the series is shorter than one window, or `max_iterations` is 0.
///
/// ```
/// use renewables::irradiance::Resolution;
/// use renewables::quality::{self, ClearSkyLimits};
///
/// // A clear-sky model's day, and a pyranometer that sees 95 % of it, with clouds at noon.
/// let model: Vec<f64> = (0..600).map(|i| 900.0 * (std::f64::consts::PI * f64::from(i) / 600.0).sin()).collect();
/// let mut measured: Vec<f64> = model.iter().map(|g| 0.95 * g).collect();
/// measured[280..320].iter_mut().for_each(|g| *g *= 0.4);
///
/// let mut clear = vec![false; measured.len()];
/// let d = quality::detect_clear_sky(&measured, &model, Resolution::OneMinute, ClearSkyLimits::RENO_HANSEN, &mut clear)?;
/// assert!(clear[100] && !clear[300]);
/// assert!((d.alpha - 0.95).abs() < 1e-3);
/// # Ok::<(), renewables::Error>(())
/// ```
pub fn detect_clear_sky(
    measured_w_m2: &[f64],
    clear_sky_w_m2: &[f64],
    resolution: Resolution,
    limits: ClearSkyLimits,
    clear: &mut [bool],
) -> Result<Detection, Error> {
    let n = measured_w_m2.len();
    for (what, found) in [("clear_sky_w_m2", clear_sky_w_m2.len()), ("clear", clear.len())] {
        if found != n {
            return Err(Error::LengthMismatch { what, expected: n, found });
        }
    }
    let dt = resolution.minutes();
    error::check("window_min", limits.window_min, 3.0 * dt, f64::MAX)?;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "pvlib's int(window / dt)")]
    let w = (limits.window_min / dt) as usize;
    #[expect(clippy::cast_precision_loss, reason = "series lengths are far below 2^52")]
    if n < w {
        return Err(Error::OutOfRange {
            what: "measured samples",
            value: n as f64,
            min: w as f64,
            max: f64::MAX,
        });
    }
    if limits.max_iterations == 0 {
        return Err(Error::OutOfRange {
            what: "max_iterations",
            value: 0.0,
            min: 1.0,
            max: f64::from(u32::MAX),
        });
    }
    let mut alpha = 1.0;
    let mut detection = Detection { alpha, iterations: 0, converged: false, clear_samples: 0 };
    for iteration in 1..=limits.max_iterations {
        clear.fill(false);
        let windows = measured_w_m2.windows(w).zip(clear_sky_w_m2.windows(w));
        for (start, (m, c)) in windows.enumerate() {
            if window_is_clear(m, c, alpha, dt, &limits) {
                clear.iter_mut().skip(start).take(w).for_each(|f| *f = true);
            }
        }
        let (mut fit, mut norm) = (0.0, 0.0);
        for ((&m, &c), _) in measured_w_m2.iter().zip(clear_sky_w_m2).zip(clear.iter()).filter(|(_, f)| **f) {
            fit += m * c;
            norm += c * c;
        }
        let previous = alpha;
        if !(norm.is_nan() || norm == 0.0) {
            alpha = fit / norm;
        }
        detection = Detection {
            alpha,
            iterations: iteration,
            converged: round_ties_even(alpha * 10_000.0) == round_ties_even(previous * 10_000.0),
            clear_samples: clear.iter().filter(|f| **f).count(),
        };
        if detection.converged {
            break;
        }
    }
    Ok(detection)
}

/// Reno and Hansen's five criteria and pvlib's non-zero clear-sky mean, on one window.
fn window_is_clear(m: &[f64], c: &[f64], alpha: f64, dt: f64, l: &ClearSkyLimits) -> bool {
    #[expect(clippy::cast_precision_loss, reason = "a window holds few samples")]
    let (n, slopes) = (m.len() as f64, (m.len() - 1) as f64);
    let (meas_mean, clear_mean) = (m.iter().sum::<f64>() / n, c.iter().sum::<f64>() / n);
    let (meas_max, clear_max) = (nan_max(m.iter().copied()), nan_max(c.iter().copied()));
    let slope = |p: &[f64]| match *p {
        [a, b] => (b - a) / dt,
        _ => f64::NAN,
    };
    let slope_mean = m.windows(2).map(slope).sum::<f64>() / slopes;
    let slope_var =
        m.windows(2).map(|p| (slope(p) - slope_mean) * (slope(p) - slope_mean)).sum::<f64>() / (slopes - 1.0);
    let slope_nstd = sqrt(slope_var) / meas_mean;
    let step = |p: &[f64]| match *p {
        [a, b] => b - a,
        _ => f64::NAN,
    };
    let length = |d: f64| sqrt(d * d + dt * dt);
    let meas_length: f64 = m.windows(2).map(|p| length(step(p))).sum();
    let clear_length: f64 = c.windows(2).map(|p| length(step_scaled(p, alpha))).sum();
    let line_diff = meas_length - clear_length;
    let residual_step = m.windows(2).zip(c.windows(2)).map(|(mp, cp)| match (mp, cp) {
        (&[m0, m1], &[c0, c1]) => ((m1 - alpha * c1) - (m0 - alpha * c0)).abs(),
        _ => f64::NAN,
    });
    let slope_max = nan_max(residual_step);
    (meas_mean - alpha * clear_mean).abs() < l.mean_diff_w_m2
        && (meas_max - alpha * clear_max).abs() < l.max_diff_w_m2
        && line_diff > l.lower_line_length
        && line_diff < l.upper_line_length
        && slope_nstd < l.var_diff
        && slope_max < l.slope_dev_w_m2
        && clear_mean != 0.0
        && !clear_mean.is_nan()
}

/// `alpha·c₁ − alpha·c₀`: pvlib scales the series before it takes differences.
fn step_scaled(p: &[f64], alpha: f64) -> f64 {
    match *p {
        [a, b] => alpha * b - alpha * a,
        _ => f64::NAN,
    }
}

/// NumPy's `max`: NaN if any value is NaN.
fn nan_max(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NEG_INFINITY, maximum)
}

/// NumPy's `interp` on four increasing points, clamped at both ends.
fn interp(x: f64, xs: [f64; 4], ys: [f64; 4]) -> f64 {
    let mut y = ys[0];
    for (xp, yp) in xs.windows(2).zip(ys.windows(2)) {
        if let (&[x0, x1], &[y0, y1]) = (xp, yp) {
            if x >= x1 {
                y = y1;
            } else if x > x0 {
                y = y0 + (x - x0) * (y1 - y0) / (x1 - x0);
                break;
            }
        }
    }
    y
}

/// The variability index of Stein, Hansen and Reno (2012), as pvanalytics'
/// `variability_index`: the line length of the measured series over that of the clear sky.
///
/// 1 on a clear day; above 1 the more the clouds make irradiance jump (broken clouds often
/// give 5 to 20 on one-minute data). Takes `(measured, clear_sky)` pairs in W/m², equally
/// spaced at `resolution`. A step with a NaN at either end is left out of both lengths.
///
/// ```
/// use renewables::irradiance::Resolution;
/// use renewables::quality;
///
/// let clear = [0.0, 100.0, 200.0, 300.0, 400.0, 500.0];
/// let haze = quality::variability_index(clear.map(|c| (0.9 * c, c)), Resolution::OneMinute);
/// let measured = [0.0, 100.0, 10.0, 300.0, 20.0, 400.0];
/// let broken = quality::variability_index(measured.into_iter().zip(clear), Resolution::OneMinute);
/// assert!(haze < 1.0 && broken > 2.0);
/// ```
#[must_use]
pub fn variability_index(samples: impl IntoIterator<Item = (f64, f64)>, resolution: Resolution) -> f64 {
    let dt = resolution.minutes();
    let length = |d: f64| sqrt(d * d + dt * dt);
    let (mut measured, mut clear) = (0.0, 0.0);
    let mut previous: Option<(f64, f64)> = None;
    for (m, c) in samples {
        if let Some((pm, pc)) = previous {
            let (dm, dc) = (m - pm, c - pc);
            if !dm.is_nan() && !dc.is_nan() {
                measured += length(dm);
                clear += length(dc);
            }
        }
        previous = Some((m, c));
    }
    measured / clear
}
