//! Wind turbines: published and synthetic power curves, interval means, and the
//! density-normalised wind speed.
//!
//! A [`PowerCurve`] is the turbine's published table of wind speed against electrical
//! power, read by linear interpolation between its points, with an explicit cut-in and
//! cut-out, for forecasts and plausibility checks. The `P_theo` of a Redispatch lost-energy
//! claim is a rule both parties reproduce to the last digit, in exact decimals: use
//! [`bilarem::wind::CertifiedCurve`](https://docs.rs/bilarem/latest/bilarem/wind/struct.CertifiedCurve.html),
//! fed with the hub-height wind speed from [`speed_at_height`].
//!
//! ```
//! use renewables::wind::{Averaging, PowerCurve};
//!
//! // A published curve in m/s and W, cut-in 3 m/s, cut-out 25 m/s.
//! const CURVE: &[(f64, f64)] = &[
//!     (3.0, 40_000.0), (4.0, 160_000.0), (5.0, 380_000.0), (6.0, 720_000.0),
//!     (7.0, 1_150_000.0), (8.0, 1_600_000.0), (9.0, 1_900_000.0), (10.0, 2_000_000.0),
//!     (25.0, 2_000_000.0),
//! ];
//! let curve = PowerCurve::new(CURVE, 3.0, 25.0)?;
//!
//! assert_eq!(curve.power(6.0), 720_000.0); // on a point: the published value
//! assert!((curve.power(6.5) - 935_000.0).abs() < 1e-6); // between: linear
//! assert_eq!(curve.power(2.9), 0.0); // below cut-in
//! assert_eq!(curve.power(25.0), 2_000_000.0); // the cut-out speed still produces
//! assert_eq!(curve.power(25.1), 0.0); // above it the turbine stops
//!
//! // A quarter hour from one-minute speeds: the averaging is named, never assumed.
//! let minutes = [8.6, 9.4, 10.2, 9.8, 10.6, 9.1, 8.7, 9.9, 10.4, 9.6, 9.2, 10.1, 9.7, 9.3, 10.0];
//! let at_mean = curve.interval_mean(&minutes, Averaging::CurveAtMeanSpeed);
//! let of_curve = curve.interval_mean(&minutes, Averaging::MeanOfCurve);
//! assert!(of_curve < at_mean); // the curve bends at the rated knee
//! # Ok::<(), renewables::Error>(())
//! ```

use crate::Error;
use crate::math::{exp, ln, powf};
use crate::synthetic_curve_table::SYNTHETIC_CURVE;

/// A turbine's power curve: published points of wind speed (m/s) and electrical power
/// (W), a cut-in and a cut-out speed.
///
/// `C` is the storage of the points: a `&'static [(f64, f64)]` table in code, an array, or
/// a `Vec` read from a file. The curve keeps it as given and never allocates.
///
/// The power is 0 below the cut-in and above the cut-out; the cut-out speed itself
/// produces, as certified tables list the rated power there. Between points the curve is
/// linear (IEC 61400-12-1), with numpy `interp`'s arithmetic, so it equals
/// windpowerlib's `power_curve`. Reading a 0.1 m/s grid interpolated from the table gives
/// the same values as reading the curve at a 0.1 m/s speed directly. The curve is used as
/// published: no air-density correction, no hysteresis around the cut-out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerCurve<C> {
    points: C,
    cut_in_m_s: f64,
    cut_out_m_s: f64,
    rated_w: f64,
}

impl<C: AsRef<[(f64, f64)]>> PowerCurve<C> {
    /// A power curve from points `(speed m/s, power W)` in increasing speed, with the
    /// turbine's cut-in and cut-out speeds in m/s.
    ///
    /// # Errors
    ///
    /// Refuses fewer than two points; a speed that is not finite, negative, or not above
    /// the one before; a power that is not finite or negative; a cut-in outside the
    /// table's speeds; a cut-out not above the cut-in or beyond the last point. A table
    /// that starts above the cut-in or ends below the cut-out is refused rather than
    /// guessed: add the published point.
    ///
    /// ```
    /// use renewables::wind::PowerCurve;
    /// let err = PowerCurve::new([(3.0, 0.0), (3.0, 50.0)], 3.0, 3.0).unwrap_err();
    /// assert_eq!(err.to_string(), "power curve speed_m_s = 3 must be above the previous value 3");
    /// let err = PowerCurve::new([(3.0, 0.0), (20.0, 2e6)], 3.0, 25.0).unwrap_err();
    /// assert_eq!(err.to_string(), "cut_out_m_s = 25 is outside [3, 20]");
    /// ```
    pub fn new(points: C, cut_in_m_s: f64, cut_out_m_s: f64) -> Result<Self, Error> {
        let table = points.as_ref();
        if table.len() < 2 {
            #[allow(clippy::cast_precision_loss)]
            let value = table.len() as f64;
            return Err(Error::OutOfRange {
                what: "power curve points",
                value,
                min: 2.0,
                max: f64::INFINITY,
            });
        }
        let mut previous: Option<f64> = None;
        let mut rated_w = 0.0;
        for &(speed, power) in table {
            finite("power curve speed_m_s", speed)?;
            finite("power curve power_w", power)?;
            at_least("power curve speed_m_s", speed, 0.0)?;
            at_least("power curve power_w", power, 0.0)?;
            if let Some(before) = previous {
                if speed <= before {
                    return Err(Error::NotIncreasing {
                        what: "power curve speed_m_s",
                        value: speed,
                        previous: before,
                    });
                }
            }
            previous = Some(speed);
            if power > rated_w {
                rated_w = power;
            }
        }
        let first = table.first().map_or(f64::NAN, |p| p.0);
        let last = table.last().map_or(f64::NAN, |p| p.0);
        finite("cut_in_m_s", cut_in_m_s)?;
        finite("cut_out_m_s", cut_out_m_s)?;
        if !(first..=last).contains(&cut_in_m_s) {
            return Err(Error::OutOfRange { what: "cut_in_m_s", value: cut_in_m_s, min: first, max: last });
        }
        if cut_out_m_s <= cut_in_m_s {
            return Err(Error::NotIncreasing {
                what: "cut_out_m_s",
                value: cut_out_m_s,
                previous: cut_in_m_s,
            });
        }
        if cut_out_m_s > last {
            return Err(Error::OutOfRange {
                what: "cut_out_m_s",
                value: cut_out_m_s,
                min: cut_in_m_s,
                max: last,
            });
        }
        Ok(Self { points, cut_in_m_s, cut_out_m_s, rated_w })
    }

    /// The electrical power in W at a wind speed in m/s (at hub height, as the curve was
    /// certified).
    ///
    /// 0 below the cut-in and above the cut-out (a negative speed is below the cut-in, an
    /// infinite one above the cut-out, as windpowerlib); the published power on a point;
    /// linear between points. NaN gives NaN.
    #[must_use]
    #[allow(clippy::float_cmp)]
    pub fn power(&self, wind_m_s: f64) -> f64 {
        if wind_m_s.is_nan() {
            return f64::NAN;
        }
        if wind_m_s < self.cut_in_m_s || wind_m_s > self.cut_out_m_s {
            return 0.0;
        }
        let table = self.points.as_ref();
        // At least one point lies at or below the speed: the first is at or below the cut-in.
        let above = table.partition_point(|p| p.0 <= wind_m_s);
        let Some(&(v0, p0)) = above.checked_sub(1).and_then(|j| table.get(j)) else {
            return f64::NAN;
        };
        if v0 == wind_m_s {
            return p0;
        }
        let Some(&(v1, p1)) = table.get(above) else {
            return p0;
        };
        let slope = (p1 - p0) / (v1 - v0);
        slope * (wind_m_s - v0) + p0
    }

    /// The electrical power in W at a wind speed in m/s and an air density in kg/m³ that
    /// differs from the curve's 1.225 kg/m³, by the Svenningsen (2010) correction as
    /// windpowerlib's `power_curve_density_correction`: each point's speed is scaled by
    /// `(1.225 / ρ)^e`, with `e` rising from 1/3 at 7.5 m/s to 2/3 at 12.5 m/s.
    ///
    /// For forecasts and plausibility at sites whose air is thinner or denser than standard
    /// (altitude, temperature). A lost-energy claim reads the certified curve as published,
    /// in bilarem.
    ///
    /// The cut-in and cut-out stay at the speeds you gave (they are controller settings).
    /// Between them: 0 below the first scaled point (as windpowerlib), the last point's power
    /// above the last scaled point (windpowerlib gives 0 there), linear in between. NaN for a
    /// NaN speed and for a density outside (0, 4] kg/m³, where the scaled speeds would stop
    /// increasing.
    ///
    /// ```
    /// # use renewables::wind::PowerCurve;
    /// let curve = PowerCurve::new([(3.0, 0.0), (12.0, 3e6), (25.0, 3e6)], 3.0, 25.0)?;
    /// assert_eq!(curve.power_at_density(8.0, 1.225), curve.power(8.0));
    /// assert!(curve.power_at_density(8.0, 1.0) < curve.power(8.0)); // thin air, less power
    /// # Ok::<(), renewables::Error>(())
    /// ```
    #[must_use]
    #[allow(clippy::float_cmp)]
    pub fn power_at_density(&self, wind_m_s: f64, density_kg_m3: f64) -> f64 {
        if wind_m_s.is_nan() || !(density_kg_m3 > 0.0 && density_kg_m3 <= 4.0) {
            return f64::NAN;
        }
        if wind_m_s < self.cut_in_m_s || wind_m_s > self.cut_out_m_s {
            return 0.0;
        }
        let ratio = 1.225 / density_kg_m3;
        let scaled = |v: f64| {
            let e = if v <= 7.5 {
                1.0 / 3.0
            } else if v >= 12.5 {
                2.0 / 3.0
            } else {
                // numpy interp between (7.5, 1/3) and (12.5, 2/3)
                (2.0 / 3.0 - 1.0 / 3.0) / (12.5 - 7.5) * (v - 7.5) + 1.0 / 3.0
            };
            powf(ratio, e) * v
        };
        let table = self.points.as_ref();
        let above = table.partition_point(|p| scaled(p.0) <= wind_m_s);
        let Some(&(v0, p0)) = above.checked_sub(1).and_then(|j| table.get(j)) else {
            return 0.0; // below the first scaled point
        };
        let x0 = scaled(v0);
        if x0 == wind_m_s {
            return p0;
        }
        let Some(&(v1, p1)) = table.get(above) else {
            return p0; // above the last scaled point: the last power
        };
        let x1 = scaled(v1);
        let slope = (p1 - p0) / (x1 - x0);
        slope * (wind_m_s - x0) + p0
    }

    /// The mean power in W over an interval from finer wind speeds in m/s (one-minute or
    /// ten-second values in a quarter hour), by the named [`Averaging`].
    ///
    /// There is no default: the two readings differ where the curve bends, and the choice
    /// belongs in the caller's code. NaN for an empty slice or any NaN speed.
    ///
    /// ```compile_fail,E0061
    /// # let curve = renewables::wind::PowerCurve::new([(3.0, 0.0), (25.0, 1.0)], 3.0, 25.0).unwrap();
    /// let p = curve.interval_mean(&[8.0, 9.0]); // which mean? the compiler asks
    /// ```
    #[must_use]
    pub fn interval_mean(&self, speeds_m_s: &[f64], averaging: Averaging) -> f64 {
        if speeds_m_s.is_empty() {
            return f64::NAN;
        }
        #[allow(clippy::cast_precision_loss)]
        let n = speeds_m_s.len() as f64;
        match averaging {
            Averaging::CurveAtMeanSpeed => self.power(mean(speeds_m_s.iter().copied(), n)),
            Averaging::MeanOfCurve => mean(speeds_m_s.iter().map(|&v| self.power(v)), n),
        }
    }

    /// The points as given, `(speed m/s, power W)`.
    #[must_use]
    pub fn points(&self) -> &[(f64, f64)] {
        self.points.as_ref()
    }

    /// The cut-in speed in m/s.
    #[must_use]
    pub fn cut_in_m_s(&self) -> f64 {
        self.cut_in_m_s
    }

    /// The cut-out speed in m/s.
    #[must_use]
    pub fn cut_out_m_s(&self) -> f64 {
        self.cut_out_m_s
    }

    /// The largest power in the table, in W.
    #[must_use]
    pub fn rated_w(&self) -> f64 {
        self.rated_w
    }
}

/// How an interval's mean power comes from finer wind speeds. Required, never defaulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Averaging {
    /// The curve at the interval's mean wind speed: `P(mean(v))`.
    CurveAtMeanSpeed,
    /// The mean of the curve over the finer speeds: `mean(P(v))`. Counts the minutes
    /// below the cut-in and above the cut-out as 0.
    MeanOfCurve,
}

/// How wind speed grows with height, for [`speed_at_height`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Profile {
    /// The logarithmic profile of a neutral atmosphere:
    /// `v · ln((h − d) / z₀) / ln((h_data − d) / z₀)`, with the displacement height
    /// `d = 0.7 · obstacle_height_m` (forest, buildings) and the roughness length `z₀`
    /// (windpowerlib `logarithmic_profile`).
    ///
    /// | Terrain | `roughness_m` |
    /// |---|---|
    /// | open sea | 0.0002 |
    /// | flat grassland | 0.03 |
    /// | farmland with hedges | 0.1 |
    /// | villages, scattered woods | 0.4 |
    /// | forest, towns | 1.0 |
    Logarithmic {
        /// Roughness length z₀ in m.
        roughness_m: f64,
        /// Height of obstacles such as trees in m; 0 in open terrain.
        obstacle_height_m: f64,
    },
    /// The power law (Hellman): `v · (h / h_data)^α` (windpowerlib `hellman`). `α` is
    /// 1/7 over open land in a neutral atmosphere ([`Profile::ONE_SEVENTH`]), about 0.1
    /// over the sea, 0.3 and more in a stable night atmosphere; or `1 / ln(h / z₀)`.
    PowerLaw {
        /// The shear exponent α.
        exponent: f64,
    },
}

impl Profile {
    /// The power law with α = 1/7, windpowerlib's default.
    pub const ONE_SEVENTH: Self = Self::PowerLaw { exponent: 1.0 / 7.0 };
}

/// The wind speed in m/s at `to_height_m` from a speed at `from_height_m`, both above
/// ground, by a [`Profile`]: a weather model's 10 m or 100 m wind to the hub.
///
/// Mean profiles: right for hourly means in a well-mixed atmosphere, rough at night
/// (stable) and at sunrise; with two measured heights, fit the shear exponent instead.
/// NaN when a height is not positive (power law), when the data height is not above the
/// displacement plus the roughness length (logarithmic; windpowerlib raises), or for a
/// roughness that is not positive. Below the roughness length the logarithmic speed is 0.
///
/// ```
/// use renewables::wind::{self, Profile};
/// // A 100 m model wind to a 135 m hub over farmland.
/// let v = wind::speed_at_height(7.2, 100.0, 135.0, Profile::Logarithmic { roughness_m: 0.1, obstacle_height_m: 0.0 });
/// assert!(v > 7.2 && v < 7.6);
/// assert!(wind::speed_at_height(5.0, 10.0, 100.0, Profile::ONE_SEVENTH) > 6.9);
/// ```
#[must_use]
pub fn speed_at_height(wind_m_s: f64, from_height_m: f64, to_height_m: f64, profile: Profile) -> f64 {
    match profile {
        Profile::Logarithmic { roughness_m, obstacle_height_m } => {
            let d = 0.7 * obstacle_height_m;
            let usable = roughness_m > 0.0 && from_height_m - d > roughness_m && !to_height_m.is_nan();
            if !usable {
                return f64::NAN;
            }
            if to_height_m - d <= roughness_m {
                return 0.0;
            }
            wind_m_s * ln((to_height_m - d) / roughness_m) / ln((from_height_m - d) / roughness_m)
        }
        Profile::PowerLaw { exponent } => {
            if !(from_height_m > 0.0 && to_height_m > 0.0) {
                return f64::NAN;
            }
            wind_m_s * powf(to_height_m / from_height_m, exponent)
        }
    }
}

/// The wind speed in m/s normalised to a reference air density, for a pitch-regulated
/// turbine (IEC 61400-12-1): `v · (ρ / ρ_ref)^(1/3)`, as OpenOA's
/// `air_density_adjusted_wind_speed` with its series mean replaced by an explicit reference.
///
/// The reference is the caller's: 1.225 kg/m³ or the site's mean density. Densities from
/// [`crate::atmosphere::air_density`]. NaN when either density is not positive.
///
/// ```
/// use renewables::wind::normalise_wind_speed;
/// assert_eq!(normalise_wind_speed(10.0, 1.225, 1.225), 10.0);
/// assert!(normalise_wind_speed(10.0, 1.1, 1.225) < 10.0); // thin air carries less power
/// ```
#[must_use]
pub fn normalise_wind_speed(wind_m_s: f64, density_kg_m3: f64, reference_kg_m3: f64) -> f64 {
    if density_kg_m3 <= 0.0 || reference_kg_m3 <= 0.0 {
        return f64::NAN;
    }
    wind_m_s * powf(density_kg_m3 / reference_kg_m3, 1.0 / 3.0)
}

/// The points of [`PowerCurve::synthetic`]: 0 to 100 % of the rated power, and the cut-out.
const SYNTHETIC_POINTS: usize = SYNTHETIC_CURVE.len() + 1;

impl PowerCurve<[(f64, f64); SYNTHETIC_POINTS]> {
    /// A typical curve for a turbine known only by its nameplate: rated power in W, rotor
    /// diameter in m and cut-out speed in m/s (Ryberg et al. 2019, as RESKit's
    /// `PowerCurve.from_specific_power`). It rises from the speed at which such turbines start.
    ///
    /// **For forecasts over many turbines, never for settlement.** Against 34 published NREL
    /// curves the model was not fitted to, the yearly energy at a mean wind of 7.5 m/s was off by
    /// 2.6 % on average and 5.3 % at worst; at 6 m/s by 3.9 % and 8.3 %. Use the maker's curve when
    /// you have it.
    ///
    /// ```
    /// use renewables::wind::PowerCurve;
    /// let curve = PowerCurve::synthetic(3_050_000.0, 101.0, 25.0)?; // an E-101
    /// assert_eq!(curve.power(20.0), 3_050_000.0);
    /// assert!((curve.power(8.0) / 1_200_000.0 - 1.0).abs() < 0.1); // the maker says 1,200 kW
    /// # Ok::<(), renewables::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// When a value is not finite, when the specific power (rated power over rotor area) is
    /// outside 100 to 1,000 W/m², or when the cut-out is not above the speed at which the
    /// curve reaches its rated power.
    pub fn synthetic(rated_w: f64, rotor_diameter_m: f64, cut_out_m_s: f64) -> Result<Self, Error> {
        finite("rated_w", rated_w)?;
        finite("rotor_diameter_m", rotor_diameter_m)?;
        // RESKit's order of operations, so the numbers agree to the last digits.
        let specific = rated_w / (rotor_diameter_m * rotor_diameter_m) / core::f64::consts::PI * 4.0;
        crate::error::check("specific power (W per m² of rotor)", specific, 100.0, 1_000.0)?;
        let mut points = [(cut_out_m_s, rated_w); SYNTHETIC_POINTS];
        for (point, &(load, constant, scale)) in points.iter_mut().zip(&SYNTHETIC_CURVE) {
            *point = (exp(constant + scale * ln(specific)), load * rated_w);
        }
        let start = points.first().map_or(f64::NAN, |p| p.0);
        Self::new(points, start, cut_out_m_s)
    }
}

/// The arithmetic mean `sum / n`; when the sum overflows (values near `f64::MAX`), the
/// sum of `value / n` instead, so a mean of finite values stays finite.
fn mean(values: impl Iterator<Item = f64> + Clone, n: f64) -> f64 {
    let sum: f64 = values.clone().sum();
    if sum.is_infinite() && values.clone().all(f64::is_finite) {
        values.map(|v| v / n).sum()
    } else {
        sum / n
    }
}

fn finite(what: &'static str, value: f64) -> Result<(), Error> {
    if value.is_finite() { Ok(()) } else { Err(Error::NotFinite { what, value }) }
}

fn at_least(what: &'static str, value: f64, min: f64) -> Result<(), Error> {
    if value >= min { Ok(()) } else { Err(Error::OutOfRange { what, value, min, max: f64::INFINITY }) }
}
