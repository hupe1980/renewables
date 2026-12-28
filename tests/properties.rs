//! Property tests over every f64, including NaN, ±∞, subnormals and ±1e308.
//!
//! No public physics function panics; `UtcTime` never panics or wraps; the plant's AC power
//! is NaN or in [0, min(AC rating, export limit)]; a wind turbine's power is NaN or in
//! [0, rated]; rows of modules make no light; any curve the constructor accepts can be read; no split makes light;
//! clear-sky detection on any series and any limits either refuses or flags whole windows.

use proptest::prelude::*;
use renewables::atmosphere::{self, Atmosphere};
use renewables::irradiance::{self, Components};
use renewables::pv::{self, Grade, Losses, temperature};
use renewables::sun::{self, SunPosition};
use renewables::{Site, Surface, UtcTime, quality, wind};

const CASES: u32 = 10_000;

/// Any f64, with the special values well represented.
fn any_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        3 => proptest::num::f64::ANY,
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
        1 => Just(0.0),
        1 => Just(-0.0),
        1 => Just(f64::MIN_POSITIVE / 2.0),
        1 => Just(1e308),
        1 => Just(-1e308),
        3 => -2_000.0..2_000.0f64,
    ]
}

fn sun_any() -> BoxedStrategy<SunPosition> {
    (any_f64(), any_f64(), any_f64(), any_f64(), any_f64(), any_f64(), any_f64())
        .prop_map(|(e, g, a, x, f, h, p)| SunPosition {
            apparent_elevation_deg: e,
            elevation_deg: g,
            azimuth_deg: a,
            dni_extra_w_m2: x,
            sunlit_fraction: f,
            solar_time_h: h,
            pressure_pa: p,
        })
        .boxed()
}

fn surface_any() -> impl Strategy<Value = Surface> {
    (0.0..=180.0f64, 0.0..360.0f64).prop_map(|(t, a)| Surface::new(t, a).unwrap())
}

fn site_any() -> impl Strategy<Value = Site> {
    (-90.0..=90.0f64, -180.0..=180.0f64, -500.0..=9_000.0f64)
        .prop_map(|(a, b, c)| Site::new(a, b, c).unwrap())
}

fn components_any() -> impl Strategy<Value = Components> {
    (any_f64(), any_f64(), any_f64()).prop_map(|(ghi, dni, dhi)| Components { ghi, dni, dhi })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn sun_never_panics(site in site_any(), secs in any::<i64>(), p in any_f64(), t in any_f64(), dt in any_f64(), surface in surface_any(), s in sun_any()) {
        let time = UtcTime::from_unix(secs);
        let _ = sun::position(site, time);
        let _ = sun::position_with(site, time, Atmosphere { pressure_pa: p, t_air_c: t }, dt);
        let _ = sun::delta_t(time);
        let _ = sun::cos_incidence(s, surface);
        let _ = sun::incidence_deg(s, surface);
        let _ = atmosphere::pressure_at_altitude(p);
        let _ = irradiance::extraterrestrial(time);
    }

    #[test]
    fn irradiance_never_panics(s in sun_any(), c in components_any(), ghi in any_f64(), surface in surface_any(), albedo in any_f64()) {
        let _ = irradiance::clear_sky_haurwitz(s);
        let _ = irradiance::erbs(ghi, s);
        let _ = irradiance::isotropic(c, s, surface, albedo);
        let _ = irradiance::hay_davies(c, s, surface, albedo);
        let _ = irradiance::hdkr(c, s, surface, albedo);
        let _ = irradiance::ground_diffuse(ghi, surface, albedo);
        let _ = irradiance::perez(c, s, surface, albedo);
        let _ = irradiance::clear_sky_ineichen(s, Site::new(0.0, 0.0, 0.0).unwrap(), ghi);
        let _ = atmosphere::airmass_relative(ghi);
        let _ = atmosphere::airmass_absolute(ghi, albedo);
    }


    #[test]
    fn horizon_never_panics(points in proptest::collection::vec(any_f64(), 0..400), s in sun_any(), az in any_f64()) {
        if let Ok(h) = pv::Horizon::new(&points) {
            let e = h.elevation_deg(az);
            prop_assert!(e.is_nan() || (0.0..90.0).contains(&e), "{e}");
            let _ = h.hides(s);
        }
    }

    #[test]
    fn pv_never_panics(a in any_f64(), b in any_f64(), c in any_f64(), d in any_f64(), e in any_f64(), cap in any::<bool>()) {
        let _ = temperature::ross(a, b, c);
        let _ = temperature::faiman(a, b, c, d, e);
        let _ = pv::pvwatts_dc(a, b, c, d);
        let _ = pv::pvwatts_dc_marion(a, b, c, d, e, cap);
        let _ = pv::pvwatts_inverter(a, b, c);
        let _ = pv::iam::physical(a, b, c, d);
        let _ = pv::iam::martin_ruiz(a, b);
        let _ = pv::pvwatts_losses(Losses { soiling: a, shading: b, snow: c, mismatch: d, wiring: e, ..Losses::PVWATTS });
    }

    #[test]
    fn constructors_never_panic(a in any_f64(), b in any_f64(), c in any_f64(), y in any::<i32>(), mo in any::<u32>(), d in any::<u32>(), h in any::<u32>(), n in any::<i128>()) {
        let _ = Site::new(a, b, c);
        let _ = Surface::new(a, b);
        let _ = pv::Inverter::pvwatts(a, b);
        if let Ok(arr) = pv::Array::new(Surface::HORIZONTAL, 1.0) {
            let _ = arr.with_gamma_pdc(a);
            let _ = arr.with_albedo(b);
            let _ = arr.with_faiman(a, c);
        }
        let _ = UtcTime::from_ymd_hms(y, mo, d, h, h, h);
        let _ = UtcTime::from_unix_nanos(n);
    }

    #[test]
    fn utc_time_never_panics_or_wraps(a in any::<i64>(), b in any::<i64>(), na in 0u32..1_000_000_000) {
        let (x, y) = (UtcTime::from_unix(a), UtcTime::from_unix(b));
        let m = x.midpoint(y);
        prop_assert!(x.min(y) <= m && m <= x.max(y));
        prop_assert_eq!(m, y.midpoint(x));
        let _ = (x.ymd_hms(), x.day_of_year(), x.to_string(), x.unix_seconds_f64());
        let t = UtcTime::from_unix_nanos(i128::from(a) * 1_000_000_000 + i128::from(na)).unwrap();
        prop_assert_eq!((t.unix_seconds(), t.subsec_nanos()), (a, na));
    }

    #[test]
    fn calendar_round_trips(y in -9_999i32..=9_999, mo in 1u32..=12, d in 1u32..=28, h in 0u32..24, mi in 0u32..60, s in 0u32..60) {
        let t = UtcTime::from_ymd_hms(y, mo, d, h, mi, s).unwrap();
        prop_assert_eq!(t.ymd_hms(), (i64::from(y), mo, d, h, mi, s));
    }

    #[test]
    fn ac_power_is_bounded(s in sun_any(), ghi in any_f64(), ta in any_f64(), ws in any_f64(), surface in surface_any(), c in components_any()) {
        let plant = pv::System::new(
            [
                pv::Array::new(surface, 10_000.0).unwrap().with_bifacial(pv::Rows::new(2.0, 5.0, 1.5).unwrap(), 0.8).unwrap(),
                pv::Array::new(pv::Tracker::new(10.0, 200.0, 55.0).unwrap(), 3_000.0).unwrap(),
                pv::Array::new(Surface::new(90.0, 270.0).unwrap(), 3_000.0).unwrap(),
            ],
            pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
        ).with_export_limit(6_000.0).unwrap()
        .with_horizon(pv::Horizon::new(&[5.0, 20.0, 0.0, 12.5]).unwrap());
        for w in [pv::Weather::from_ghi(ghi, ta, ws), pv::Weather::from_components(c, ta, ws)] {
            for g in [Grade::Settlement, Grade::Forecast] {
                let b = plant.breakdown(s, w, g);
                // An interval mean: at most the sunlit share of the limit.
                let f = if s.sunlit_fraction.is_nan() { 1.0 } else { s.sunlit_fraction.clamp(0.0, 1.0) };
                prop_assert!(b.ac_w.is_nan() || (0.0..=6_000.0 * f + 1e-9).contains(&b.ac_w), "{b:?}");
                prop_assert!(b.ac_inverter_w.is_nan() || (0.0..=8_000.0 * f + 1e-9).contains(&b.ac_inverter_w), "{b:?}");
                prop_assert!(b.ac_w.is_finite() || b.ac_w.is_nan());
                if s.apparent_elevation_deg <= 0.0 && !s.azimuth_deg.is_nan() {
                    prop_assert_eq!(b.ac_w, 0.0);
                }
            }
        }
    }

    /// A tracker's plane is one a fixed array could have, for any sun.
    #[test]
    fn a_tracker_stays_in_its_range(s in sun_any(), axis in (0.0..=90.0f64, 0.0..359.9f64, 0.1..=90.0f64),
                                    back in proptest::option::of((0.01..=1.0f64, -89.0..=89.0f64))) {
        let mut tracker = pv::Tracker::new(axis.0, axis.1, axis.2).unwrap();
        if let Some((gcr, cross)) = back {
            tracker = tracker.with_backtracking(gcr, cross).unwrap();
        }
        let (rotation, plane) = (tracker.rotation_deg(s), tracker.surface(s));
        prop_assert!(rotation.is_nan() || rotation.abs() <= axis.2, "{rotation}");
        prop_assert!(plane.tilt_deg().is_nan() || (0.0..=180.0).contains(&plane.tilt_deg()), "{plane:?}");
        prop_assert!(plane.azimuth_deg().is_nan() || (0.0..360.0).contains(&plane.azimuth_deg()), "{plane:?}");
        prop_assert_eq!(rotation.is_nan(), plane.tilt_deg().is_nan());
    }

    /// Rows return no light that is negative, nor more than the sky and the ground send.
    #[test]
    fn rows_make_no_light(s in sun_any(), c in components_any(), surface in surface_any(), albedo in 0.0..=1.0f64,
                          gcr in 0.001..=1.0f64, height in 0.001..=10.0f64, any in any_f64(),
                          real in (0.0..90.0f64, 0.0..360.0f64, 0.0..1_000.0f64, 0.0..700.0f64)) {
        let rows = pv::Rows::new(5.0 * gcr, 5.0, 5.0 * height).unwrap();
        let _ = pv::infinite_sheds(c, s, surface, rows, any);
        let _ = pv::Rows::new(any, c.ghi, c.dni);
        let (zenith, azimuth_deg, dni, dhi) = real;
        let sun = SunPosition {
            apparent_elevation_deg: 90.0 - zenith, elevation_deg: 90.0 - zenith, azimuth_deg,
            dni_extra_w_m2: 1_366.1, sunlit_fraction: 1.0, solar_time_h: 12.0, pressure_pa: 101_325.0,
        };
        let ghi = dhi + dni * sun.cos_zenith();
        let both = pv::infinite_sheds(Components { ghi, dni, dhi }, sun, surface, rows, albedo);
        for (poa, shaded) in [(both.front, both.front_shaded), (both.back, both.back_shaded)] {
            for part in [poa.beam, poa.circumsolar, poa.sky_diffuse, poa.ground_diffuse] {
                prop_assert!(part >= -1e-9 && part.is_finite(), "{both:?}");
            }
            prop_assert!((0.0..=1.0).contains(&shaded), "{both:?}");
            prop_assert!(poa.sky_diffuse <= dhi + 1e-9, "{both:?}");
            prop_assert!(poa.ground_diffuse <= albedo * ghi * (1.0 + 1e-9) + 1e-9, "{both:?}");
        }
    }

    #[test]
    fn from_slice_never_panics_and_matches_the_fixed_plant(s in sun_any(), ghi in any_f64(), surface in surface_any(), n in 0usize..=6) {
        let inverter = pv::Inverter::pvwatts(8_000.0, 0.96).unwrap();
        let planes = [pv::Array::new(surface, 4_000.0).unwrap(); 6];
        let plant = pv::System::<4>::from_slice(&planes[..n], inverter);
        prop_assert_eq!(plant.is_ok(), (1..=4).contains(&n));
        if let Ok(plant) = plant {
            let w = pv::Weather::from_ghi(ghi, 20.0, 2.0);
            let fixed = match n {
                1 => pv::System::new([planes[0]], inverter).ac_power(s, w, Grade::Forecast),
                2 => pv::System::new([planes[0]; 2], inverter).ac_power(s, w, Grade::Forecast),
                3 => pv::System::new([planes[0]; 3], inverter).ac_power(s, w, Grade::Forecast),
                _ => pv::System::new([planes[0]; 4], inverter).ac_power(s, w, Grade::Forecast),
            };
            let got = plant.ac_power(s, w, Grade::Forecast);
            prop_assert!(got.to_bits() == fixed.to_bits(), "{got} vs {fixed}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    /// Any accepted curve, read at any speed and averaged over any speeds, is NaN or within
    /// [0, rated]; any refused curve is refused without a panic.
    #[test]
    fn a_power_curve_is_bounded(
        points in proptest::collection::vec((any_f64(), any_f64()), 0..12),
        cut_in in any_f64(),
        cut_out in any_f64(),
        speeds in proptest::collection::vec(any_f64(), 0..8),
        densities in proptest::collection::vec(any_f64(), 8),
    ) {
        if let Ok(curve) = wind::PowerCurve::new(points.as_slice(), cut_in, cut_out) {
            for &v in &speeds {
                let p = curve.power(v);
                prop_assert!(p.is_nan() || (0.0..=curve.rated_w()).contains(&p), "{v}: {p}");
                prop_assert_eq!(p.is_nan(), v.is_nan());
            }
            for (&v, &rho) in speeds.iter().zip(&densities) {
                let p = curve.power_at_density(v, rho);
                prop_assert!(p.is_nan() || (0.0..=curve.rated_w()).contains(&p), "{v} {rho}: {p}");
            }
            for averaging in [wind::Averaging::CurveAtMeanSpeed, wind::Averaging::MeanOfCurve] {
                let p = curve.interval_mean(&speeds, averaging);
                prop_assert!(p.is_nan() || (0.0..=curve.rated_w() * (1.0 + 1e-12)).contains(&p), "{p}");
            }
        }
    }

    /// Sorted, valid tables are always accepted and read inside their bounds.
    #[test]
    fn a_valid_power_curve_is_accepted(
        steps in proptest::collection::vec((0.01..5.0f64, 0.0..1e7f64), 2..40),
        v in -5.0..80.0f64,
    ) {
        let mut speed = 0.0;
        let points: Vec<(f64, f64)> = steps.iter().map(|&(dv, p)| { speed += dv; (speed, p) }).collect();
        let (first, last) = (points[0].0, points[points.len() - 1].0);
        let curve = wind::PowerCurve::new(points, first, last).unwrap();
        let p = curve.power(v);
        prop_assert!((0.0..=curve.rated_w()).contains(&p), "{v}: {p}");
    }

    /// Any nameplate gives a curve that starts at 0 and reaches its rated power, or an error.
    #[test]
    fn a_synthetic_curve_is_whole(rated in 1e3..2e7f64, rotor in 5.0..250.0f64, cut_out in 5.0..40.0f64, any in (any_f64(), any_f64(), any_f64())) {
        let _ = wind::PowerCurve::synthetic(any.0, any.1, any.2);
        if let Ok(curve) = wind::PowerCurve::synthetic(rated, rotor, cut_out) {
            prop_assert_eq!(curve.rated_w(), rated);
            prop_assert_eq!(curve.power(cut_out), rated);
            prop_assert_eq!(curve.power(0.5), 0.0);
        }
    }

    #[test]
    fn air_density_never_panics(t in any_f64(), p in any_f64(), rh in any_f64(), v in any_f64(), r in any_f64()) {
        let rho = atmosphere::air_density(t, p, rh);
        prop_assert!(rho.is_nan() || rho >= 0.0, "{rho}");
        let _ = wind::normalise_wind_speed(v, rho, r);
    }
}

proptest! {
    // Up to ~130 SPA evaluations per case at extreme intervals: fewer cases.
    #![proptest_config(ProptestConfig { cases: 1_000, failure_persistence: None, ..ProptestConfig::default() })]

    /// The interval sun terminates and never panics for any two instants, in either order.
    #[test]
    fn position_during_never_panics(site in site_any(), a in any::<i64>(), b in any::<i64>(), near in -100_000i64..100_000) {
        for (x, y) in [(a, b), (a, a.saturating_add(near))] {
            let s = sun::position_during(site, UtcTime::from_unix(x), UtcTime::from_unix(y));
            prop_assert!(s.sunlit_fraction.is_nan() || (0.0..=1.0).contains(&s.sunlit_fraction), "{s:?}");
        }
    }
}

const RESOLUTIONS: [irradiance::Resolution; 6] = [
    irradiance::Resolution::OneMinute,
    irradiance::Resolution::FiveMinutes,
    irradiance::Resolution::TenMinutes,
    irradiance::Resolution::FifteenMinutes,
    irradiance::Resolution::ThirtyMinutes,
    irradiance::Resolution::Hourly,
];

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    /// Engerer2 never panics, keeps GHI as given, and splits a non-negative GHI into a DHI
    /// within [0, GHI] and a DNI that is not negative.
    #[test]
    fn engerer2_never_makes_light(ghi in any_f64(), clear in any_f64(), s in sun_any(), i in 0usize..6) {
        let c = irradiance::engerer2(ghi, clear, s, RESOLUTIONS[i]);
        if s.is_up() && ghi >= 0.0 && ghi.is_finite() {
            prop_assert!(c.ghi.is_nan() || c.ghi == ghi, "{c:?}");
            prop_assert!(c.dhi.is_nan() || (0.0..=ghi).contains(&c.dhi), "{c:?}");
            prop_assert!(c.dni.is_nan() || c.dni >= 0.0, "{c:?}");
        }
        let _ = quality::check(c, s);
    }

    /// DIRINT never panics, whatever the neighbours; its components close, are not negative,
    /// and are NaN when GHI or the stability is.
    #[test]
    fn dirint_closes_and_never_makes_light(ghi in any_f64(), s in sun_any(), stability in proptest::option::of(any_f64()),
                                           before in (any_f64(), sun_any()), after in (any_f64(), sun_any())) {
        let index = irradiance::stability_index((ghi, s), Some(before), Some(after));
        prop_assert!(index.is_none_or(|i| i.is_nan() || (0.0..=1.0).contains(&i)), "{index:?}");
        let real = SunPosition {
            azimuth_deg: 180.0, dni_extra_w_m2: 1_366.1, pressure_pa: 95_000.0,
            apparent_elevation_deg: s.apparent_elevation_deg.clamp(-90.0, 90.0), ..s
        };
        for s in [s, real] {
            for stability in [stability, index, None] {
                let c = irradiance::dirint(ghi, s, stability);
                let known = !s.azimuth_deg.is_nan() && !s.apparent_elevation_deg.is_nan();
                if known && !s.is_up() {
                    prop_assert_eq!(c, Components::NIGHT);
                } else if ghi.is_nan() || stability.is_some_and(f64::is_nan) || !known {
                    prop_assert!(c.dni.is_nan() && c.dhi.is_nan(), "{c:?}");
                } else if ghi >= 0.0 && ghi.is_finite() && s.apparent_elevation_deg <= 90.0 && !c.dni.is_nan() {
                    prop_assert!(c.dni >= 0.0 && (0.0..=ghi).contains(&c.dhi), "{c:?}");
                    prop_assert!((c.dhi + c.dni * s.cos_zenith() - ghi).abs() <= 1e-9 * ghi, "{c:?}");
                }
            }
        }
        // A real sun and a finite GHI always give a split.
        if real.is_up() && ghi.is_finite() {
            prop_assert!(!irradiance::dirint(ghi, real, None).dni.is_nan());
        }
    }

    /// YANG4 keeps the same bounds for any hourly input; the hourly diffuse fraction is NaN
    /// or within [0, 1].
    #[test]
    fn yang4_never_makes_light(ghi in any_f64(), clear in any_f64(), s in sun_any(), k in any_f64(),
                               hour in proptest::collection::vec((any_f64(), any_f64()), 0..70)) {
        let hourly = irradiance::hourly_diffuse_fraction(hour.iter().copied(), s);
        prop_assert!(hourly.is_nan() || (0.0..=1.0).contains(&hourly), "{hourly}");
        for k in [k, hourly] {
            let c = irradiance::yang4(ghi, clear, s, k);
            if s.is_up() && ghi >= 0.0 && ghi.is_finite() {
                prop_assert!(c.ghi.is_nan() || c.ghi == ghi, "{c:?}");
                prop_assert!(c.dhi.is_nan() || (0.0..=ghi).contains(&c.dhi), "{c:?}");
                prop_assert!(c.dni.is_nan() || c.dni >= 0.0, "{c:?}");
            }
        }
    }

    /// REST2 never panics and never gives a negative component, whatever the atmosphere.
    #[test]
    fn rest2_is_never_negative(s in sun_any(), v in proptest::collection::vec(any_f64(), 7)) {
        let atmosphere = irradiance::Rest2Atmosphere {
            pressure_pa: v[0], albedo: v[1], angstrom_alpha: v[2], angstrom_beta: v[3],
            ozone_atm_cm: v[4], precipitable_water_cm: v[5], no2_atm_cm: v[6],
        };
        let c = irradiance::clear_sky_rest2(s, atmosphere);
        for x in [c.ghi, c.dni, c.dhi] {
            prop_assert!(x.is_nan() || x >= 0.0, "{c:?}");
        }
        if !s.is_up() && !s.apparent_elevation_deg.is_nan() && !s.azimuth_deg.is_nan() {
            prop_assert_eq!(c, Components::NIGHT);
        }
    }

    /// Solar time stays within the day for any instant and longitude.
    #[test]
    fn solar_time_is_within_the_day(secs in any::<i64>(), lon in -180.0f64..=180.0) {
        let h = sun::solar_time_h(UtcTime::from_unix(secs), lon);
        prop_assert!((0.0..=24.0).contains(&h), "{h}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    /// Height and hub-air functions never panic; a non-negative speed stays non-negative
    /// (or NaN) under either profile with a non-negative exponent.
    #[test]
    fn hub_height_never_panics(v in any_f64(), a in any_f64(), b in any_f64(), z0 in any_f64(), obstacle in any_f64(), alpha in any_f64()) {
        let log = wind::speed_at_height(v, a, b, wind::Profile::Logarithmic { roughness_m: z0, obstacle_height_m: obstacle });
        let pow = wind::speed_at_height(v, a, b, wind::Profile::PowerLaw { exponent: alpha });
        if v >= 0.0 && alpha >= 0.0 && b > a {
            prop_assert!(log.is_nan() || log >= 0.0, "{log}");
            prop_assert!(pow.is_nan() || pow >= 0.0, "{pow}");
        }
        let p = atmosphere::pressure_at_height(v, a, b);
        prop_assert!(p.is_nan() || p >= 0.0);
        let _ = atmosphere::temperature_at_height(v, a, b);
    }

    #[test]
    fn clear_sky_detection_never_panics(
        series in proptest::collection::vec((any_f64(), any_f64()), 0..60),
        thresholds in proptest::collection::vec(any_f64(), 7),
        iterations in 0u32..4,
        minutes in 0usize..6,
    ) {
        use irradiance::Resolution;
        let resolution = [Resolution::OneMinute, Resolution::FiveMinutes, Resolution::TenMinutes,
            Resolution::FifteenMinutes, Resolution::ThirtyMinutes, Resolution::Hourly][minutes];
        let (measured, clear_sky): (Vec<f64>, Vec<f64>) = series.iter().copied().unzip();
        let limits = quality::ClearSkyLimits {
            window_min: thresholds[0].abs() % 200.0,
            mean_diff_w_m2: thresholds[1],
            max_diff_w_m2: thresholds[2],
            lower_line_length: thresholds[3],
            upper_line_length: thresholds[4],
            var_diff: thresholds[5],
            slope_dev_w_m2: thresholds[6],
            max_iterations: iterations,
        };
        let mut clear = vec![false; measured.len()];
        if let Ok(d) = quality::detect_clear_sky(&measured, &clear_sky, resolution, limits, &mut clear) {
            prop_assert!(d.iterations >= 1 && d.iterations <= iterations);
            prop_assert_eq!(d.clear_samples, clear.iter().filter(|f| **f).count());
            // A clear sample belongs to a window of at least three: no isolated flag.
            let isolated = clear.windows(3).any(|w| matches!(w, [false, true, false]));
            prop_assert!(!isolated && !matches!(clear.as_slice(), [true, false, ..] | [.., false, true] | [true]));
        }
        let samples = series.iter().map(|&(a, b)| pv::Measurement { ac_w: a, poa_w_m2: b, t_cell_c: a });
        let _ = pv::performance_ratio(samples.clone(), thresholds[1]);
        let _ = pv::performance_ratio_corrected(samples.clone(), thresholds[1], thresholds[2], thresholds[3]);
        let _ = pv::weighted_cell_temperature(samples);
        let vi = quality::variability_index(series.iter().copied(), resolution);
        prop_assert!(vi.is_nan() || vi >= 0.0);
    }
}

proptest! {
    // A fit evaluates some 600 to 10,000 orientations; fewer cases keep the suite fast.
    #![proptest_config(ProptestConfig { cases: 300, failure_persistence: None, ..ProptestConfig::default() })]

    /// The orientation fit refuses or returns a surface within the ranges, on any samples.
    #[test]
    fn fit_never_panics(
        samples in proptest::collection::vec((sun_any(), any_f64(), any_f64(), any_f64(), any_f64()), 0..8),
        ranges in proptest::collection::vec(any_f64(), 4),
    ) {
        let observations: Vec<pv::Observation> = samples
            .iter()
            .map(|&(sun, ghi, t, w, ac_w)| pv::Observation { sun, weather: pv::Weather::from_ghi(ghi, t, w), ac_w })
            .collect();
        let guess = pv::System::new(
            [pv::Array::new(Surface::new(30.0, 180.0).unwrap(), 1_000.0).unwrap()],
            pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
        );
        let (t0, a0) = (ranges[0].abs() % 90.0, ranges[2].abs() % 360.0);
        let (t1, a1) = (t0 + ranges[1].abs() % (90.0 - t0 + 1.0), a0 + ranges[3].abs() % 361.0);
        for (t, a) in [(t0..=t1, a0..=a1), (ranges[0]..=ranges[1], ranges[2]..=ranges[3])] {
            if let Ok(fit) = guess.fit(&observations, t.clone(), a.clone()) {
                prop_assert!(fit.samples >= 3);
                prop_assert!(fit.surface.tilt_deg() >= *t.start() - 1e-9 && fit.surface.tilt_deg() <= *t.end() + 1e-9);
                let azimuth = fit.surface.azimuth_deg();
                prop_assert!(
                    [azimuth, azimuth + 360.0].iter().any(|z| (*a.start() - 1e-9..=*a.end() + 1e-9).contains(z)),
                    "{azimuth} outside {a:?}"
                );
                prop_assert!(fit.p_dc0_w > 0.0 && fit.p_dc0_w.is_finite(), "{:?}", fit);
            }
        }
    }
}
