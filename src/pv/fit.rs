//! Orientation and size of a plant from its own measurements.

use core::ops::RangeInclusive;

use super::Mount;
use super::PVWATTS_ETA_REF;
use super::system::{Grade, System, Weather, array_chain, sunlit_components};
use crate::Surface;
use crate::error::{self, Error};
use crate::math::{clip, minimum, pymod, sqrt};
use crate::sun::SunPosition;

/// One measured interval of a plant: the sun, the weather and the AC power it delivered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observation {
    /// The sun for the instant, or from [`sun::position_during`](crate::sun::position_during)
    /// for an interval mean.
    pub sun: SunPosition,
    /// The weather: measured or clear-sky irradiance, air temperature, wind.
    pub weather: Weather,
    /// The AC power the plant delivered, W.
    pub ac_w: f64,
}

/// What [`System::fit`] found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// The orientation that explains the measurements best. The azimuth of a flat plane
    /// (tilt 0) means nothing.
    pub surface: Surface,
    /// The DC power at STC that goes with it, W: the plant's effective size, including
    /// soiling and degradation the array's losses do not already cover.
    pub p_dc0_w: f64,
    /// Root-mean-square difference between the fitted plant's AC power and the
    /// measurements, W, over the samples used.
    pub rmse_w: f64,
    /// Observations used: sun at least 10° high, power above 0 and below 98 % of the
    /// inverter's AC rating and the export limit, nothing NaN.
    pub samples: usize,
}

/// (tilt, azimuth) steps of the coarse-to-fine search; each level searches ± the previous
/// step around the best candidate so far, and moves on while the best is on the edge.
const LEVELS: [(f64, f64); 4] = [(10.0, 20.0), (2.0, 4.0), (0.5, 1.0), (0.1, 0.1)];

/// The azimuth step over the whole range while the tilt is near flat.
const NEAR_FLAT_STEP: f64 = 4.0;

/// How often a level may move its window; a bound for contradictory measurements.
const MAX_MOVES: usize = 12;

/// The lowest sun a fit uses: below it, the horizon, the incidence angle and the
/// decomposition dominate the error.
const MIN_ELEVATION_DEG: f64 = 10.0;

impl System<1> {
    /// Finds the tilt, azimuth and DC power of the plant's array that best explain measured
    /// AC power, keeping everything else: the inverter, losses, temperature model, horizon
    /// and export limit. Deterministic: no random start, no tolerance to tune.
    ///
    /// For each orientation the DC power follows in closed form: the PVWatts inverter is
    /// inverted to the DC each measurement implies, and DC is proportional to the array's
    /// size. A coarse-to-fine grid (10°, 2°, 0.5°, 0.1° in tilt; 20°, 4°, 1°, 0.1° in
    /// azimuth) keeps the orientation with the least squared DC error. The same input always
    /// gives the same answer.
    ///
    /// Give it clear-sky periods: samples flagged by
    /// [`quality::detect_clear_sky`](crate::quality::detect_clear_sky), with the clear-sky
    /// model's components as the weather. Samples with a low sun, clipping, curtailment or
    /// no power are left out. `0.0..=360.0` searches the full circle; a part of it may cross
    /// north: `300.0..=420.0`. One array is fitted: an east–west roof comes out as one plane in between.
    ///
    /// # Errors
    ///
    /// [`Error::OutOfRange`] or [`Error::NotFinite`] when the tilt range is not within
    /// 0 to 90°, the azimuth range does not start in [0, 360) or spans more than 360°, a
    /// range is reversed, or fewer than three observations are usable.
    /// [`Error::Unsupported`] for a tracker or bifacial modules: a fixed plane would be wrong.
    ///
    /// ```
    /// use renewables::pv::{self, Grade, Observation};
    /// use renewables::{Site, Surface, UtcTime, irradiance, sun};
    ///
    /// let site = Site::new(52.52, 13.40, 34.0)?;
    /// let inverter = pv::Inverter::pvwatts(8_000.0, 0.96)?;
    /// let truth = pv::System::new([pv::Array::new(Surface::new(32.0, 205.0)?, 9_000.0)?], inverter);
    ///
    /// // Clear-sky hours over a year, as the meter saw them.
    /// let observations: Vec<Observation> = (0..365 * 24)
    ///     .map(|h| sun::position(site, UtcTime::from_unix(1_767_225_600 + 3_600 * h)))
    ///     .filter(|s| s.is_up())
    ///     .map(|sun| {
    ///         let weather = pv::Weather::from_components(irradiance::clear_sky_ineichen(sun, site, 3.0), 15.0, 2.0);
    ///         Observation { sun, weather, ac_w: truth.ac_power(sun, weather, Grade::Forecast) }
    ///     })
    ///     .collect();
    ///
    /// // A guess at the roof; the fit replaces orientation and size.
    /// let guess = pv::System::new([pv::Array::new(Surface::new(30.0, 180.0)?, 10_000.0)?], inverter);
    /// let fit = guess.fit(&observations, 0.0..=90.0, 90.0..=270.0)?;
    /// assert!((fit.surface.tilt_deg() - 32.0).abs() < 0.2);
    /// assert!((fit.surface.azimuth_deg() - 205.0).abs() < 0.2);
    /// assert!((fit.p_dc0_w - 9_000.0).abs() < 10.0);
    /// # Ok::<(), renewables::Error>(())
    /// ```
    pub fn fit(
        &self,
        observations: &[Observation],
        tilt_deg: RangeInclusive<f64>,
        azimuth_deg: RangeInclusive<f64>,
    ) -> Result<Fit, Error> {
        let [array] = self.arrays;
        if matches!(array.mount(), Mount::Tracker(_)) {
            return Err(Error::Unsupported { what: "the fit of a tracker" });
        }
        if array.bifacial().is_some() {
            return Err(Error::Unsupported { what: "the fit of bifacial modules" });
        }
        let (t_lo, t_hi) = (*tilt_deg.start(), *tilt_deg.end());
        let (a_lo, a_hi) = (*azimuth_deg.start(), *azimuth_deg.end());
        error::check("tilt_deg start", t_lo, 0.0, 90.0)?;
        error::check("tilt_deg end", t_hi, t_lo, 90.0)?;
        error::check("azimuth_deg start", a_lo, 0.0, 359.999_999)?;
        error::check("azimuth_deg end", a_hi, a_lo, a_lo + 360.0)?;
        let samples = observations.iter().filter(|o| self.usable(o)).count();
        if samples < 3 {
            #[expect(clippy::cast_precision_loss, reason = "a count below three")]
            return Err(Error::OutOfRange {
                what: "usable observations",
                value: samples as f64,
                min: 3.0,
                max: f64::MAX,
            });
        }

        let search = Search { system: self, observations, tilt: (t_lo, t_hi), azimuth: (a_lo, a_hi) };
        let Candidate { tilt, azimuth, p_dc0_w, .. } = search.run().ok_or(Error::OutOfRange {
            what: "usable observations",
            value: 0.0,
            min: 3.0,
            max: f64::MAX,
        })?;
        let surface = Surface::new(tilt, wrap(azimuth))?;
        let fitted = self.with_array(surface, p_dc0_w);
        let mut sum = 0.0;
        for o in observations.iter().filter(|o| self.usable(o)) {
            let d = fitted.ac_power(o.sun, o.weather, Grade::Forecast) - o.ac_w;
            sum += d * d;
        }
        #[expect(clippy::cast_precision_loss, reason = "observation counts are far below 2^52")]
        let rmse_w = sqrt(sum / samples as f64);
        Ok(Fit { surface, p_dc0_w, rmse_w, samples })
    }

    fn usable(&self, o: &Observation) -> bool {
        let f = clip(o.sun.sunlit_fraction, 0.0, 1.0);
        let ceiling =
            self.export_limit_w.map_or(self.inverter.p_ac0_w(), |l| minimum(l, self.inverter.p_ac0_w()));
        o.sun.apparent_elevation_deg >= MIN_ELEVATION_DEG
            && !o.sun.azimuth_deg.is_nan()
            && f > 0.0
            && o.ac_w > 0.0
            && o.ac_w / f < 0.98 * ceiling
            && !o.weather.t_air_c().is_nan()
            && !o.weather.wind_m_s().is_nan()
    }

    /// The least squared DC error over the usable observations for one orientation, and
    /// the DC power that achieves it: `P = Σ m·d / Σ d²`, `SSE = Σ m² − (Σ m·d)² / Σ d²`
    /// for the measured DC `m` and the DC per watt `d`; none when that size is not positive.
    fn squared_error(&self, observations: &[Observation], tilt: f64, azimuth: f64) -> Option<(f64, f64)> {
        let surface = Surface::new(tilt, wrap(azimuth)).ok()?;
        let [array] = self.arrays;
        let unit = array.resized(surface, 1.0);
        let hidden = |sun| self.horizon.as_ref().is_some_and(|h| h.hides(sun));
        let (mut md, mut dd, mut mm) = (0.0, 0.0, 0.0);
        for o in observations.iter().filter(|o| self.usable(o)) {
            let f = clip(o.sun.sunlit_fraction, 0.0, 1.0);
            let (components, _) = sunlit_components(o.sun, o.weather, Grade::Forecast, f);
            let d = array_chain(&unit, components, o.sun, o.weather, hidden(o.sun)).dc_after_losses_w;
            let m = self.measured_dc(o.ac_w / f);
            if d.is_nan() || m.is_nan() {
                continue;
            }
            md += m * d;
            dd += d * d;
            mm += m * m;
        }
        let p = md / dd;
        (p > 0.0 && p.is_finite()).then_some((mm - md * p, p))
    }

    /// The DC input the PVWatts inverter turns into `ac_w`: the increasing root of
    /// `ac / (η_nom / η_ref · P_dc0) = −0.0162 ζ² + 0.9858 ζ − 0.0059`.
    fn measured_dc(&self, ac_w: f64) -> f64 {
        let inv = &self.inverter;
        let y = ac_w * PVWATTS_ETA_REF / (inv.eta_nom() * inv.p_dc0_w());
        let zeta = (0.9858 - sqrt(0.9858 * 0.9858 - 4.0 * 0.0162 * (0.0059 + y))) / (2.0 * 0.0162);
        zeta * inv.p_dc0_w()
    }

    fn with_array(&self, surface: Surface, p_dc0_w: f64) -> Self {
        let [array] = self.arrays;
        Self { arrays: [array.resized(surface, p_dc0_w)], ..*self }
    }
}

/// An orientation, its size and its squared DC error.
#[derive(Clone, Copy)]
struct Candidate {
    sse: f64,
    tilt: f64,
    azimuth: f64,
    p_dc0_w: f64,
}

/// The coarse-to-fine search over a range of tilts and azimuths.
struct Search<'a> {
    system: &'a System<1>,
    observations: &'a [Observation],
    tilt: (f64, f64),
    azimuth: (f64, f64),
}

impl Search<'_> {
    fn run(&self) -> Option<Candidate> {
        let [(mut dt, mut da), finer @ ..] = LEVELS;
        let last = if self.full_circle() { self.azimuth.1 - da } else { self.azimuth.1 };
        let mut best = self.scan(None, self.tilt, dt, (self.azimuth.0, last), da)?;
        for (t_step, a_step) in finer {
            // Near flat the azimuth hardly matters, so the one found so far may be any.
            if best.tilt <= dt {
                best =
                    self.scan(Some(best), self.around(best.tilt, dt), t_step, self.azimuth, NEAR_FLAT_STEP)?;
            }
            for _ in 0..MAX_MOVES {
                let centre = best;
                let azimuths = if self.full_circle() {
                    (centre.azimuth - da, centre.azimuth + da)
                } else {
                    (
                        clip(centre.azimuth - da, self.azimuth.0, self.azimuth.1),
                        clip(centre.azimuth + da, self.azimuth.0, self.azimuth.1),
                    )
                };
                best = self.scan(Some(best), self.around(centre.tilt, dt), t_step, azimuths, a_step)?;
                // Done unless the best lies on the window's edge, where a better one may follow.
                if (best.tilt - centre.tilt).abs() < dt - t_step / 2.0
                    && turn(best.azimuth, centre.azimuth) < da - a_step / 2.0
                {
                    break;
                }
            }
            (dt, da) = (t_step, a_step);
        }
        Some(best)
    }

    fn full_circle(&self) -> bool {
        self.azimuth.1 - self.azimuth.0 >= 360.0
    }

    fn around(&self, tilt: f64, width: f64) -> (f64, f64) {
        (clip(tilt - width, self.tilt.0, self.tilt.1), clip(tilt + width, self.tilt.0, self.tilt.1))
    }

    /// The best of `best` and a grid of candidates.
    fn scan(
        &self,
        mut best: Option<Candidate>,
        tilts: (f64, f64),
        t_step: f64,
        azimuths: (f64, f64),
        a_step: f64,
    ) -> Option<Candidate> {
        for tilt in steps(tilts, t_step) {
            for azimuth in steps(azimuths, a_step) {
                let azimuth = if self.full_circle() { wrap(azimuth) } else { azimuth };
                if let Some((sse, p_dc0_w)) = self.system.squared_error(self.observations, tilt, azimuth) {
                    if best.is_none_or(|b| sse < b.sse) {
                        best = Some(Candidate { sse, tilt, azimuth, p_dc0_w });
                    }
                }
            }
        }
        best
    }
}

/// `lo, lo + step, …` up to `hi`, by an integer count so steps do not drift.
fn steps((lo, hi): (f64, f64), step: f64) -> impl Iterator<Item = f64> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most a few hundred steps"
    )]
    let n = ((hi - lo) / step + 1e-9) as u32;
    (0..=n).map(move |k| lo + f64::from(k) * step)
}

/// An azimuth as [0, 360).
fn wrap(azimuth: f64) -> f64 {
    let a = pymod(azimuth, 360.0);
    if a >= 360.0 { 0.0 } else { a }
}

/// The angle between two azimuths, 0 to 180.
fn turn(a: f64, b: f64) -> f64 {
    let d = wrap(a - b);
    minimum(d, 360.0 - d)
}
