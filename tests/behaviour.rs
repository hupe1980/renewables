//! Promised behaviour: a roof's power, the night and NaN policies, refusals that name the
//! value and the range, frozen settlement values, and ems-forecast's expectations.

use renewables::irradiance::{self, Components};
use renewables::pv::{self, Grade};
use renewables::sun::{self, SunPosition};
use renewables::{Error, Site, Surface, UtcTime, quality, wind};

fn berlin() -> Site {
    Site::new(52.52, 13.40, 34.0).unwrap()
}

fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> UtcTime {
    UtcTime::from_ymd_hms(y, mo, d, h, mi, 0).unwrap()
}

fn plant(tilt: f64, azimuth: f64) -> pv::System {
    pv::System::new(
        [pv::Array::new(Surface::new(tilt, azimuth).unwrap(), 10_000.0).unwrap()],
        pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
    )
}

const GRADES: [Grade; 2] = [Grade::Settlement, Grade::Forecast];

// ── A roof ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn us1_noon_power_is_positive_bounded_and_the_end_of_the_breakdown() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    for g in GRADES {
        let b = plant(35.0, 180.0).breakdown(s, pv::Weather::from_ghi(850.0, 24.0, 2.0), g);
        assert!(b.ac_w > 0.0 && b.ac_w <= 8_000.0, "{b:?}");
        assert_eq!(b.ac_w, plant(35.0, 180.0).ac_power(s, pv::Weather::from_ghi(850.0, 24.0, 2.0), g));
        assert_eq!(b.ac_w, b.ac_inverter_w - b.curtailed_w);
        let [a] = b.arrays;
        let p = a.poa;
        assert!((p.total() - (p.beam + p.circumsolar + p.sky_diffuse + p.ground_diffuse)).abs() < 1e-9);
        assert_eq!(b.dc_w, a.dc_after_losses_w);
    }
}

#[test]
fn us1_night_is_exactly_zero_and_nothing_is_nan() {
    let s = sun::position(berlin(), at(2026, 6, 21, 23, 0));
    assert!(!s.is_up());
    for g in GRADES {
        let b = plant(35.0, 180.0).breakdown(s, pv::Weather::from_ghi(15.0, 12.0, 3.0), g);
        let [a] = b.arrays;
        assert_eq!(b.ac_w, 0.0);
        for v in [
            b.components.ghi,
            b.components.dni,
            b.components.dhi,
            a.poa.total(),
            a.dc_w,
            a.dc_after_losses_w,
            b.dc_w,
            b.clipped_w,
            b.ac_inverter_w,
            b.curtailed_w,
            a.cell_temperature_c,
        ] {
            assert!(!v.is_nan(), "{b:?}");
        }
    }
}

#[test]
fn us1_export_limit_curtails_and_says_how_much() {
    // A clear June noon drives the 8 kW inverter near 7.5 kW; the 6 kW limit takes the rest.
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let w = pv::Weather::from_ghi(850.0, 24.0, 2.0);
    let free = plant(35.0, 180.0).breakdown(s, w, Grade::Forecast);
    let capped = plant(35.0, 180.0).with_export_limit(6_000.0).unwrap().breakdown(s, w, Grade::Forecast);
    assert!(free.ac_w > 6_000.0);
    assert_eq!(capped.ac_w, 6_000.0);
    assert!((capped.curtailed_w - (free.ac_w - 6_000.0)).abs() < 1e-9);
    // A limit above the rating does nothing; a limit of 0 curtails everything.
    assert_eq!(
        plant(35.0, 180.0).with_export_limit(20_000.0).unwrap().ac_power(s, w, Grade::Forecast),
        free.ac_w
    );
    let zero = plant(35.0, 180.0).with_export_limit(0.0).unwrap().breakdown(s, w, Grade::Forecast);
    assert_eq!((zero.ac_w, zero.curtailed_w), (0.0, free.ac_w));
}

#[test]
fn the_inverter_clips_an_oversized_array_and_reports_it() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let big = pv::System::new(
        [pv::Array::new(Surface::new(35.0, 180.0).unwrap(), 15_000.0).unwrap()],
        pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
    );
    let b = big.breakdown(s, pv::Weather::from_ghi(900.0, 15.0, 2.0), Grade::Forecast);
    assert!((b.ac_w - 8_000.0).abs() < 1e-6, "{b:?}");
    assert!(b.clipped_w > 1_000.0);
}

// ── NaN propagates; geometry alone decides night ───────────────────────────────

#[test]
fn nan_weather_at_noon_gives_nan_never_a_plausible_number() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let c = irradiance::erbs(f64::NAN, s);
    assert!(c.dni.is_nan() && c.dhi.is_nan());
    for w in [
        pv::Weather::from_ghi(f64::NAN, 20.0, 1.0),
        pv::Weather::from_ghi(800.0, f64::NAN, 1.0),
        pv::Weather::from_ghi(800.0, 20.0, f64::NAN),
    ] {
        assert!(plant(35.0, 180.0).ac_power(s, w, Grade::Forecast).is_nan(), "{w:?}");
    }
}

#[test]
fn nan_weather_at_night_gives_zero() {
    let s = sun::position(berlin(), at(2026, 12, 21, 22, 0));
    let w = pv::Weather::from_ghi(f64::NAN, f64::NAN, f64::NAN);
    assert_eq!(plant(35.0, 180.0).ac_power(s, w, Grade::Forecast), 0.0);
}

#[test]
fn an_unknown_sun_gives_nan() {
    let s = SunPosition {
        apparent_elevation_deg: f64::NAN,
        elevation_deg: f64::NAN,
        azimuth_deg: 180.0,
        dni_extra_w_m2: 1366.1,
        sunlit_fraction: f64::NAN,
        solar_time_h: 12.0,
        pressure_pa: 101_325.0,
    };
    assert!(irradiance::clear_sky_haurwitz(s).is_nan());
    assert!(irradiance::erbs(500.0, s).dni.is_nan());
    assert!(
        plant(35.0, 180.0).ac_power(s, pv::Weather::from_ghi(500.0, 20.0, 1.0), Grade::Forecast).is_nan()
    );
}

#[test]
fn negative_ghi_gives_no_negative_power() {
    let s = sun::position(berlin(), at(2026, 3, 20, 6, 0));
    for ghi in [-5.0, -1_000.0] {
        let p = plant(35.0, 180.0).ac_power(s, pv::Weather::from_ghi(ghi, 5.0, 2.0), Grade::Forecast);
        assert!(p == 0.0, "ghi {ghi}: {p}");
    }
    // −∞ is not a number one can generate from: NaN, not 0.
    assert!(
        plant(35.0, 180.0)
            .ac_power(s, pv::Weather::from_ghi(f64::NEG_INFINITY, 5.0, 2.0), Grade::Forecast)
            .is_nan()
    );
}

// ── Refusals name the value and the range ──────────────────────────────────────

#[test]
fn constructors_refuse_with_the_value_and_the_range() {
    let msg = |e: Error| e.to_string();
    assert_eq!(msg(Site::new(91.0, 0.0, 0.0).unwrap_err()), "latitude_deg = 91 is outside [-90, 90]");
    assert_eq!(
        msg(Site::new(0.0, 0.0, f64::INFINITY).unwrap_err()),
        "altitude_m = inf is not a finite number"
    );
    assert!(msg(Surface::new(f64::NAN, 180.0).unwrap_err()).contains("tilt_deg = NaN"));
    assert!(msg(Surface::new(30.0, 360.0).unwrap_err()).contains("360 is north"));
    let roof = Surface::new(30.0, 180.0).unwrap();
    assert!(msg(pv::Array::new(roof, 0.0).unwrap_err()).contains("p_dc0_w = 0"));
    assert!(msg(pv::Array::new(roof, 1.0).unwrap().with_gamma_pdc(-0.35).unwrap_err()).contains("not %/K"));
    assert!(
        msg(pv::Array::new(roof, 1.0).unwrap().with_albedo(1.5).unwrap_err())
            .contains("albedo = 1.5 is outside [0, 1]")
    );
    let mut l = pv::Losses::PVWATTS;
    l.snow = 120.0;
    assert!(
        msg(pv::Array::new(roof, 1.0).unwrap().with_losses(l).unwrap_err()).contains("losses.snow = 120")
    );
    assert!(msg(pv::Inverter::pvwatts(8_000.0, 1.2).unwrap_err()).contains("eta_nom = 1.2"));
    assert!(msg(pv::Inverter::pvwatts(-1.0, 0.96).unwrap_err()).contains("p_ac0_w = -1"));
    let sys = plant(30.0, 180.0);
    assert!(msg(sys.with_export_limit(-1.0).unwrap_err()).contains("export_limit_w = -1"));
    assert!(sys.with_export_limit(f64::NAN).is_err());
    assert!(msg(UtcTime::from_ymd_hms(2026, 2, 29, 0, 0, 0).unwrap_err()).contains("2026-02-29"));
}

// ── Conventions ─────────────────────────────────────────────────────────────

#[test]
fn a_horizontal_plane_receives_ghi_under_the_isotropic_sky() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    for ghi in [50.0, 400.0, 850.0] {
        let c = irradiance::erbs(ghi, s);
        let poa = irradiance::isotropic(c, s, Surface::HORIZONTAL, 0.25);
        assert!((poa.total() - ghi).abs() < 1e-9, "{ghi}: {poa:?}");
        assert_eq!(poa.ground_diffuse, 0.0);
    }
}

#[test]
fn measured_components_skip_the_decomposition() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let c = Components { ghi: 800.0, dni: 700.0, dhi: 150.0 };
    let b = plant(35.0, 180.0).breakdown(s, pv::Weather::from_components(c, 20.0, 1.0), Grade::Forecast);
    assert_eq!(b.components, c);
}

#[test]
#[cfg(all(feature = "jiff", feature = "time"))]
fn utc_time_is_the_same_instant_from_every_time_crate() {
    let want = UtcTime::from_ymd_hms(2026, 3, 29, 1, 30, 0).unwrap(); // 03:30 CEST, after the change
    let j: jiff::ZonedDateTime = "2026-03-29T03:30:00+02:00[Europe/Berlin]".parse().unwrap();
    assert_eq!(UtcTime::from(j.timestamp()), want);
    let t = time::macros::datetime!(2026-03-29 03:30:00 +02:00);
    assert_eq!(UtcTime::from(t), want);
}

// ── ems-forecast's behavioural expectations ───────────────────────────────────────

#[test]
fn at_the_equinox_the_noon_sun_stands_at_ninety_less_the_latitude() {
    // Solar noon in Berlin on 20 March 2026 is about 11:14 UTC.
    let s = sun::position(berlin(), at(2026, 3, 20, 11, 14));
    assert!((s.elevation_deg - (90.0 - 52.52)).abs() < 0.5, "{s:?}");
}

#[test]
fn midsummer_beats_midwinter_by_about_forty_seven_degrees() {
    let summer = sun::position(berlin(), at(2026, 6, 21, 11, 7));
    let winter = sun::position(berlin(), at(2026, 12, 21, 11, 4));
    assert!(((summer.elevation_deg - winter.elevation_deg) - 46.9).abs() < 0.3);
}

#[test]
fn a_south_facing_roof_beats_a_north_facing_one() {
    let s = sun::position(berlin(), at(2026, 4, 15, 11, 0));
    let w = pv::Weather::from_ghi(700.0, 15.0, 2.0);
    assert!(
        plant(35.0, 180.0).ac_power(s, w, Grade::Forecast)
            > plant(35.0, 0.0).ac_power(s, w, Grade::Forecast) * 1.3
    );
}

#[test]
fn heat_costs_output() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let p = |t| plant(35.0, 180.0).breakdown(s, pv::Weather::from_ghi(500.0, t, 1.0), Grade::Forecast).ac_w;
    assert!(p(5.0) > p(25.0) && p(25.0) > p(40.0));
}

#[test]
fn a_summer_day_produces_more_than_a_winter_day() {
    let day = |m, d| -> f64 {
        (0..96)
            .map(|q| {
                let start = at(2026, m, d, 0, 0).unix_seconds() + q * 900;
                let mid = UtcTime::from_unix(start).midpoint(UtcTime::from_unix(start + 900));
                let s = sun::position(berlin(), mid);
                plant(35.0, 180.0).ac_power(
                    s,
                    pv::Weather::from_ghi(irradiance::clear_sky_haurwitz(s), 15.0, 2.0),
                    Grade::Forecast,
                )
            })
            .sum::<f64>()
            / 4.0
    };
    assert!(day(6, 21) > 2.0 * day(12, 21));
}

#[test]
#[cfg(feature = "jiff")]
fn the_geometry_does_not_move_when_the_clocks_do() {
    // 01:59 and 03:00 local on 29 March 2026 in Berlin are one minute apart in UTC.
    let before: jiff::ZonedDateTime = "2026-03-29T01:59:00+01:00[Europe/Berlin]".parse().unwrap();
    let after: jiff::ZonedDateTime = "2026-03-29T03:00:00+02:00[Europe/Berlin]".parse().unwrap();
    let (a, b) = (UtcTime::from(before.timestamp()), UtcTime::from(after.timestamp()));
    assert_eq!(b.unix_seconds() - a.unix_seconds(), 60);
    let (sa, sb) = (sun::position(berlin(), a), sun::position(berlin(), b));
    assert!((sa.azimuth_deg - sb.azimuth_deg).abs() < 0.5);
}

#[test]
fn the_components_never_exceed_the_light_that_arrived() {
    for h in 4..20 {
        let s = sun::position(berlin(), at(2026, 6, 21, h, 0));
        for ghi in [0.0, 20.0, 300.0, 800.0, 1100.0] {
            let c = irradiance::erbs(ghi, s);
            assert!(c.dhi <= ghi + 1e-9 && c.dni >= 0.0, "{h} {ghi}: {c:?}");
            if s.is_up() {
                assert!(
                    (c.dhi + c.dni * s.cos_zenith() - ghi).abs() < 1e-6 * ghi.max(1.0),
                    "closure {h} {ghi}: {c:?}"
                );
            }
        }
    }
}

#[test]
fn the_low_sun_produces_no_light_from_nowhere() {
    // Just above the horizon, a few W/m² must not become a huge beam.
    let s = SunPosition {
        apparent_elevation_deg: 0.5,
        elevation_deg: 0.0,
        azimuth_deg: 90.0,
        dni_extra_w_m2: 1400.0,
        sunlit_fraction: 1.0,
        solar_time_h: 12.0,
        pressure_pa: 101_325.0,
    };
    let c = irradiance::erbs(30.0, s);
    assert_eq!(c.dni, 0.0);
    let east = Surface::new(90.0, 90.0).unwrap();
    assert!(irradiance::hay_davies(c, s, east, 0.25).total() < 60.0);
}

#[test]
fn a_trickle_of_direct_current_does_not_become_alternating_current() {
    // The PVWatts curve crosses zero at about 0.6 % load.
    assert_eq!(pv::pvwatts_inverter(20.0, 8_333.3, 0.96), 0.0);
    assert!(pv::pvwatts_inverter(200.0, 8_333.3, 0.96) > 0.0);
}

// ── Settlement values are frozen ───────────────────────────────────────────────
// Erbs + Perez 1990 + physical IAM since 0.1.0. A change here is a major version.

/// (lat, lon, alt, tilt, azimuth, unix, ghi, t_air, wind) → (poa_global, ac_w)
const GOLDEN: &[([f64; 9], [f64; 2])] = &[
    (
        [52.52, 13.4, 34.0, 35.0, 180.0, 1782039600.0, 850.0, 24.0, 2.0],
        [989.0131438952441, 7362.236956508955],
    ),
    (
        [52.52, 13.4, 34.0, 35.0, 180.0, 1773997200.0, 300.0, 10.0, 5.0],
        [363.23972679603645, 3100.104738430098],
    ),
    (
        [52.52, 13.4, 34.0, 35.0, 180.0, 1766311200.0, 120.0, -2.0, 1.0],
        [183.97798563888048, 1624.3765854757526],
    ),
    (
        [52.52, 13.4, 34.0, 35.0, 180.0, 1790150400.0, 600.0, 18.0, 3.0],
        [928.5559800176146, 7161.914253743102],
    ),
    (
        [48.14, 11.58, 520.0, 30.0, 90.0, 1782039600.0, 850.0, 24.0, 2.0],
        [798.407960383571, 6063.1464588234385],
    ),
    (
        [48.14, 11.58, 520.0, 30.0, 90.0, 1773997200.0, 300.0, 10.0, 5.0],
        [328.43403426531137, 2806.1454871145356],
    ),
    (
        [48.14, 11.58, 520.0, 30.0, 90.0, 1766311200.0, 120.0, -2.0, 1.0],
        [116.28648412506293, 1013.8357376933996],
    ),
    (
        [48.14, 11.58, 520.0, 30.0, 90.0, 1790150400.0, 600.0, 18.0, 3.0],
        [974.1590849943807, 7529.058982228898],
    ),
    ([-33.86, 151.21, 58.0, 20.0, 0.0, 1782007200.0, 850.0, 24.0, 2.0], [1222.805671387475, 8000.0]),
    (
        [-33.86, 151.21, 58.0, 20.0, 0.0, 1773964800.0, 300.0, 10.0, 5.0],
        [297.2518369131248, 2545.1321970096064],
    ),
    (
        [-33.86, 151.21, 58.0, 20.0, 0.0, 1766278800.0, 120.0, -2.0, 1.0],
        [114.97578345507569, 1009.6775405063029],
    ),
    ([-33.86, 151.21, 58.0, 20.0, 0.0, 1790150400.0, 600.0, 18.0, 3.0], [0.0, 0.0]),
];

#[test]
fn settlement_values_are_frozen() {
    let mut out = String::new();
    for &(i, want) in GOLDEN {
        let [lat, lon, alt, tilt, az, unix, ghi, ta, ws] = i;
        let site = Site::new(lat, lon, alt).unwrap();
        #[allow(clippy::cast_possible_truncation)]
        let s = sun::position(site, UtcTime::from_unix(unix as i64));
        let b = plant(tilt, az).breakdown(s, pv::Weather::from_ghi(ghi, ta, ws), Grade::Settlement);
        let [a] = b.arrays;
        for (got, want) in [a.poa.total(), b.ac_w].into_iter().zip(want) {
            assert!((got - want).abs() <= 1e-12 * want.abs(), "{i:?}: {got:?} != {want:?}");
        }
        out.push_str(&format!("{:?}\n", (a.poa.total(), b.ac_w)));
    }
    assert!(GOLDEN.len() >= 12, "golden set incomplete:\n{out}");
}

// ── Trackers, back sides, nameplates ───────────────────────────────────────────────────────

fn seville() -> Site {
    Site::new(37.4, -6.0, 10.0).unwrap()
}

fn rows() -> pv::Rows {
    pv::Rows::new(2.0, 5.0, 1.5).unwrap()
}

fn on(mount: impl Into<pv::Mount>) -> pv::Array {
    pv::Array::new(mount, 10_000.0).unwrap()
}

fn behind_8_kw<const N: usize>(arrays: [pv::Array; N]) -> pv::System<N> {
    pv::System::new(arrays, pv::Inverter::pvwatts(8_000.0, 0.96).unwrap())
}

#[test]
fn a_tracker_faces_east_then_flat_then_west_and_turns_back_when_the_sun_is_low() {
    let plain = pv::Tracker::new(0.0, 180.0, 60.0).unwrap();
    let tracker = plain.with_backtracking(rows().gcr(), 0.0).unwrap();
    let sun = |h| sun::position(seville(), at(2026, 6, 21, h, 25));
    let (morning, noon, evening) =
        (tracker.surface(sun(9)), tracker.surface(sun(12)), tracker.surface(sun(16)));
    assert!((morning.azimuth_deg() - 90.0).abs() < 1e-9 && morning.tilt_deg() > 30.0, "{morning:?}");
    assert!(noon.tilt_deg() < 2.0, "{noon:?}");
    assert!((evening.azimuth_deg() - 270.0).abs() < 1e-9 && evening.tilt_deg() > 30.0, "{evening:?}");

    // Backtracking keeps every row out of its neighbour's shade, where true tracking does not.
    let sky = Components { ghi: 150.0, dni: 400.0, dhi: 80.0 };
    let low = sun::position(seville(), at(2026, 6, 21, 5, 50));
    let shaded = |t: pv::Tracker| pv::infinite_sheds(sky, low, t.surface(low), rows(), 0.2).front_shaded;
    assert!(low.is_up() && shaded(plain) > 0.2, "{}", shaded(plain));
    assert!(shaded(tracker) < 1e-9, "{}", shaded(tracker));
    assert!(tracker.surface(low).tilt_deg() < plain.surface(low).tilt_deg());
}

#[test]
fn each_array_uses_its_own_mount() {
    let (roof, tracker) = (Surface::new(30.0, 180.0).unwrap(), pv::Tracker::new(0.0, 180.0, 60.0).unwrap());
    let s = sun::position(seville(), at(2026, 6, 21, 8, 0));
    let w = pv::Weather::from_ghi(450.0, 22.0, 2.0);
    for grade in GRADES {
        let mixed = behind_8_kw([on(roof), on(tracker)]).breakdown(s, w, grade);
        let [r, t] = mixed.arrays;
        assert_eq!((r.surface, t.surface), (roof, tracker.surface(s)));
        assert_eq!([r], behind_8_kw([on(roof)]).breakdown(s, w, grade).arrays);
        // A tracker is the fixed plane it stands at.
        assert_eq!([t], behind_8_kw([on(tracker.surface(s))]).breakdown(s, w, grade).arrays);
    }
}

#[test]
fn the_back_adds_power_with_the_albedo_and_nothing_at_bifaciality_0() {
    let s = sun::position(seville(), at(2026, 3, 20, 11, 0));
    let w = pv::Weather::from_ghi(600.0, 18.0, 2.0);
    let roof = on(Surface::new(25.0, 180.0).unwrap());
    let power = |a: pv::Array, grade| behind_8_kw([a]).breakdown(s, w, grade);
    for grade in GRADES {
        let gain = |albedo: f64| {
            let a = roof.with_albedo(albedo).unwrap();
            power(a.with_bifacial(rows(), 0.7).unwrap(), grade).dc_w / power(a, grade).dc_w - 1.0
        };
        assert!((0.02..0.2).contains(&gain(0.2)), "{}", gain(0.2));
        assert!(gain(0.6) > 2.0 * gain(0.2));
        let none = power(roof.with_bifacial(rows(), 0.0).unwrap(), grade);
        assert_eq!(none, power(roof, grade));
        assert_eq!(none.ac_w.to_bits(), power(roof, grade).ac_w.to_bits());
    }
}

#[test]
fn a_horizon_hides_the_sun_from_the_back_too() {
    // A summer morning north of east: the sun shines on the back of a south rack.
    let s = sun::position(berlin(), at(2026, 6, 21, 4, 30));
    let sky = Components { ghi: 200.0, dni: 450.0, dhi: 70.0 };
    let w = pv::Weather::from_components(sky, 15.0, 1.0);
    let rack = Surface::new(60.0, 180.0).unwrap();
    let open = behind_8_kw([on(rack).with_bifacial(rows(), 0.7).unwrap()]);
    let hidden = open.with_horizon(pv::Horizon::new(&[80.0; 36]).unwrap());
    let back = |p: &pv::System| {
        let [a] = p.breakdown(s, w, Grade::Settlement).arrays;
        a.back_w_m2
    };
    let both = pv::infinite_sheds(sky, s, rack, rows(), 0.25).back;
    assert!(both.beam > 50.0, "{both:?}");
    assert!((back(&hidden) - 0.7 * (both.sky_diffuse + both.ground_diffuse)).abs() < 1e-9);
    assert!(back(&open) > back(&hidden) + 20.0);
}

#[test]
fn trackers_and_rows_keep_the_night_and_nan_policy() {
    let tracker = pv::Tracker::new(5.0, 190.0, 55.0).unwrap().with_backtracking(0.4, 0.0).unwrap();
    let plant = behind_8_kw([on(tracker).with_bifacial(rows(), 0.7).unwrap()]);
    let sky = Components { ghi: 500.0, dni: 500.0, dhi: 200.0 };
    let w = pv::Weather::from_ghi(500.0, 20.0, 2.0);
    let sheds = |s, c| pv::infinite_sheds(c, s, Surface::new(25.0, 180.0).unwrap(), rows(), 0.2);

    assert_eq!(tracker.rotation_deg(SunPosition::NIGHT), 0.0);
    assert_eq!(sheds(SunPosition::NIGHT, sky).back.total(), 0.0);
    assert!(tracker.rotation_deg(SunPosition::NAN).is_nan());
    assert!(sheds(SunPosition::NAN, sky).back.total().is_nan());
    let day = sun::position(seville(), at(2026, 3, 20, 11, 0));
    for c in [
        Components { ghi: f64::NAN, ..sky },
        Components { dni: f64::NAN, ..sky },
        Components { dhi: f64::NAN, ..sky },
    ] {
        assert!(sheds(day, c).back.total().is_nan(), "{c:?}");
    }
    for grade in GRADES {
        assert_eq!(plant.ac_power(SunPosition::NIGHT, w, grade), 0.0);
        assert!(plant.ac_power(SunPosition::NAN, w, grade).is_nan());
        assert!(plant.ac_power(day, pv::Weather::from_ghi(f64::NAN, 20.0, 2.0), grade).is_nan());
    }
}

#[test]
fn what_cannot_be_built_or_fitted_is_refused() {
    let says = |e: Error, words: &str| assert!(e.to_string().contains(words), "{e}");
    says(pv::Tracker::new(-1.0, 180.0, 60.0).unwrap_err(), "axis_tilt_deg");
    says(pv::Tracker::new(0.0, 360.0, 60.0).unwrap_err(), "axis_azimuth_deg");
    says(pv::Tracker::new(0.0, 180.0, 0.0).unwrap_err(), "max_angle_deg");
    let tracker = pv::Tracker::new(0.0, 180.0, 60.0).unwrap();
    says(tracker.with_backtracking(1.2, 0.0).unwrap_err(), "gcr");
    says(tracker.with_backtracking(0.4, 90.0).unwrap_err(), "cross_axis_tilt_deg");
    says(pv::Rows::new(6.0, 5.0, 1.5).unwrap_err(), "width_m");
    says(pv::Rows::new(2.0, 5.0, 0.0).unwrap_err(), "height_m");
    says(on(tracker).with_bifacial(rows(), 1.1).unwrap_err(), "bifaciality");

    let bifacial = on(Surface::new(30.0, 180.0).unwrap()).with_bifacial(rows(), 0.7).unwrap();
    for (array, what) in [(on(tracker), "tracker"), (bifacial, "bifacial")] {
        says(behind_8_kw([array]).fit(&[], 0.0..=90.0, 90.0..=270.0).unwrap_err(), what);
    }
}

#[test]
fn a_nameplate_gives_a_curve_or_a_refusal_that_names_the_range() {
    let curve = wind::PowerCurve::synthetic(3_050_000.0, 101.0, 25.0).unwrap();
    assert!((2.0..3.0).contains(&curve.cut_in_m_s()), "{}", curve.cut_in_m_s());
    assert_eq!((curve.power(25.0), curve.power(25.1), curve.power(1.0)), (3_050_000.0, 0.0, 0.0));
    for (rated, rotor) in [(3_050_000.0, 50.0), (3_050_000.0, 250.0), (3_050.0, 101.0)] {
        let e = wind::PowerCurve::synthetic(rated, rotor, 25.0).unwrap_err().to_string();
        assert!(e.contains("specific power") && e.contains("[100, 1000]"), "{e}");
    }
    assert!(wind::PowerCurve::synthetic(3_050_000.0, 0.0, 25.0).is_err());
    assert!(wind::PowerCurve::synthetic(3_050_000.0, 101.0, 8.0).is_err()); // stops before rated
    assert!(wind::PowerCurve::synthetic(f64::NAN, 101.0, 25.0).is_err());
}

// ── Performance (release mode: `cargo test --release --test behaviour -- --ignored`) ───

#[test]
#[ignore = "timing; run in release mode"]
fn a_year_of_quarter_hours_in_under_100_ms() {
    let site = berlin();
    let p = east_west().with_horizon(pv::Horizon::new(&[3.0; 48]).unwrap());
    for (label, interval) in [("instant", false), ("interval", true)] {
        let start = std::time::Instant::now();
        let mut energy = 0.0;
        for q in 0..35_040 {
            let (a, b) = (
                UtcTime::from_unix(1_767_225_600 + q * 900),
                UtcTime::from_unix(1_767_225_600 + (q + 1) * 900),
            );
            let s =
                if interval { sun::position_during(site, a, b) } else { sun::position(site, a.midpoint(b)) };
            energy += p.ac_power(
                s,
                pv::Weather::from_ghi(irradiance::clear_sky_haurwitz(s) * 0.7, 12.0, 2.0),
                Grade::Forecast,
            );
        }
        let took = start.elapsed();
        eprintln!(
            "{label}: 35,040 two-array forecast evaluations in {took:?} ({:?} each); {:.0} kWh",
            took / 35_040,
            energy / 4_000.0
        );
        assert!(!interval || took.as_secs_f64() < 0.5);
        assert!(interval || took.as_secs_f64() < 0.1);
    }
    // The forecast grade costs at most a quarter more than the settlement grade, sun included.
    let mut best = [f64::INFINITY; 2];
    for _ in 0..5 {
        for (grade, best) in [Grade::Settlement, Grade::Forecast].into_iter().zip(&mut best) {
            let start = std::time::Instant::now();
            for q in 0..35_040 {
                let s = sun::position(site, UtcTime::from_unix(1_767_225_600 + q * 900));
                let w = pv::Weather::from_ghi(s.cos_zenith().max(0.0) * 700.0, 12.0, 2.0)
                    .with_stability(Some(0.04));
                std::hint::black_box(p.ac_power(s, w, grade));
            }
            *best = best.min(start.elapsed().as_secs_f64());
        }
    }
    eprintln!("forecast / settlement: {:.3}", best[1] / best[0]);
    assert!(best[1] <= 1.25 * best[0]);
    // The same two arrays at capacity 8: unused slots cost nothing.
    let wide = pv::System::<8>::from_slice(p.arrays(), *p.inverter())
        .unwrap()
        .with_horizon(pv::Horizon::new(&[3.0; 48]).unwrap());
    let suns: Vec<SunPosition> =
        (0..35_040).map(|q| sun::position(site, UtcTime::from_unix(1_767_225_600 + q * 900 + 450))).collect();
    let (mut narrow_s, mut wide_s) = (f64::INFINITY, f64::INFINITY);
    for _ in 0..5 {
        for (plant_is_wide, best) in [(false, &mut narrow_s), (true, &mut wide_s)] {
            let start = std::time::Instant::now();
            let mut e = 0.0;
            for &s in &suns {
                let w = pv::Weather::from_ghi(irradiance::clear_sky_haurwitz(s) * 0.7, 12.0, 2.0);
                e += if plant_is_wide {
                    wide.ac_power(s, w, Grade::Forecast)
                } else {
                    p.ac_power(s, w, Grade::Forecast)
                };
            }
            std::hint::black_box(e);
            *best = best.min(start.elapsed().as_secs_f64());
        }
    }
    eprintln!("System<8>::from_slice / System<2>, two arrays: {:.3}", wide_s / narrow_s);
    assert!(wide_s < 1.25 * narrow_s);
    // A turbine's year of one-minute speeds through a 22-point curve.
    let curve = turbine();
    let start = std::time::Instant::now();
    let mut energy = 0.0;
    for m in 0..525_600u32 {
        energy += curve.power(std::hint::black_box(f64::from(m % 2_700) / 100.0));
    }
    let took = start.elapsed();
    eprintln!(
        "wind: 525,600 curve readings in {took:?} ({:?} each); {:.0} MWh",
        took / 525_600,
        energy / 60e6
    );
    assert!(took.as_secs_f64() / 525_600.0 < 50e-9);
    // Engerer2 and the quality check on a year of quarter hours, the sun precomputed.
    let start = std::time::Instant::now();
    let (mut dni, mut passed) = (0.0, 0u32);
    for &s in &suns {
        let clear = irradiance::clear_sky_haurwitz(s);
        let c = irradiance::engerer2(
            std::hint::black_box(0.7 * clear),
            clear,
            s,
            irradiance::Resolution::FifteenMinutes,
        );
        dni += c.dni;
        passed += u32::from(quality::check(c, s).passes());
    }
    let took = start.elapsed();
    eprintln!(
        "engerer2 + quality: 35,040 in {took:?} ({:?} each); {passed} pass, mean DNI {:.0}",
        took / 35_040,
        dni / 35_040.0
    );
    assert!(took.as_secs_f64() / 35_040.0 < 1e-6);
    // REST2 and YANG4 on the same suns.
    let atmosphere = irradiance::Rest2Atmosphere {
        pressure_pa: 101_000.0,
        albedo: 0.2,
        angstrom_alpha: 1.3,
        angstrom_beta: 0.06,
        ozone_atm_cm: 0.33,
        precipitable_water_cm: 2.0,
        no2_atm_cm: 0.0002,
    };
    let start = std::time::Instant::now();
    let (mut ghi, mut dhi) = (0.0, 0.0);
    for &s in &suns {
        let clear = irradiance::clear_sky_rest2(s, std::hint::black_box(atmosphere));
        ghi += clear.ghi;
        dhi += irradiance::yang4(0.7 * clear.ghi, clear.ghi, s, 0.4).dhi;
    }
    let took = start.elapsed();
    eprintln!(
        "rest2 + yang4: 35,040 in {took:?} ({:?} each); mean GHI {:.0}, DHI {:.0}",
        took / 35_040,
        ghi / 35_040.0,
        dhi / 35_040.0
    );
    assert!(took.as_secs_f64() / 35_040.0 < 2e-6);
    // Clear-sky detection on a year of one-minute GHI (clear mornings, cloudy afternoons).
    let model: Vec<f64> = (0..525_600)
        .map(|i| {
            irradiance::clear_sky_haurwitz(sun::position(site, UtcTime::from_unix(1_767_225_600 + i * 60)))
        })
        .collect();
    let measured: Vec<f64> =
        model.iter().enumerate().map(|(i, g)| if i % 1440 < 780 { 0.96 * g } else { 0.5 * g }).collect();
    let mut clear = vec![false; measured.len()];
    let start = std::time::Instant::now();
    let limits = quality::ClearSkyLimits::RENO_HANSEN;
    let d =
        quality::detect_clear_sky(&measured, &model, irradiance::Resolution::OneMinute, limits, &mut clear)
            .unwrap();
    let took = start.elapsed();
    eprintln!("clear-sky detection: a year of minutes in {took:?}; {d:?}");
    assert!(took.as_secs_f64() < 2.0);
    // The orientation fit on a year of clear-sky hours.
    let observations = clear_sky_year(&single(32.0, 205.0, 9_000.0), false);
    let start = std::time::Instant::now();
    let fit = single(30.0, 180.0, 1_000.0).fit(&observations, 0.0..=90.0, 0.0..=360.0).unwrap();
    let took = start.elapsed();
    eprintln!("fit: {} hours in {took:?}; {fit:?}", observations.len());
    assert!(took.as_secs_f64() < 1.0);
}

// ── Several arrays on one inverter ─────────────────────────────────────────────────────

fn east_west() -> pv::System<2> {
    pv::System::new(
        [
            pv::Array::new(Surface::new(30.0, 90.0).unwrap(), 5_000.0).unwrap(),
            pv::Array::new(Surface::new(30.0, 270.0).unwrap(), 5_000.0).unwrap(),
        ],
        pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
    )
}

#[test]
fn an_east_west_roof_shares_one_inverter() {
    let s = sun::position(berlin(), at(2026, 6, 21, 8, 0));
    for g in GRADES {
        let b = east_west().breakdown(s, pv::Weather::from_ghi(500.0, 20.0, 2.0), g);
        let [e, w] = b.arrays;
        assert!(e.dc_w > w.dc_w, "{b:?}");
        let sum = e.dc_after_losses_w + w.dc_after_losses_w;
        assert_eq!(b.dc_w, sum);
        assert_eq!(b.ac_inverter_w, pv::pvwatts_inverter(sum, 8_000.0 / 0.96, 0.96));
    }
}

#[test]
fn two_bright_arrays_clip_at_the_shared_rating() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let south = |kw: f64| pv::Array::new(Surface::new(35.0, 180.0).unwrap(), kw).unwrap();
    let plant =
        pv::System::new([south(6_000.0), south(6_000.0)], pv::Inverter::pvwatts(8_000.0, 0.96).unwrap());
    let b = plant.breakdown(s, pv::Weather::from_ghi(900.0, 15.0, 2.0), Grade::Forecast);
    assert!((b.ac_w - 8_000.0).abs() < 1e-6, "{b:?}");
    assert!(b.clipped_w > 1_000.0);
}

fn four_planes() -> [pv::Array; 4] {
    [
        pv::Array::new(Surface::new(30.0, 90.0).unwrap(), 5_000.0).unwrap(),
        pv::Array::new(Surface::new(30.0, 270.0).unwrap(), 4_000.0)
            .unwrap()
            .with_losses(pv::Losses::NONE)
            .unwrap(),
        pv::Array::new(Surface::new(45.0, 180.0).unwrap(), 3_000.0).unwrap(),
        pv::Array::new(Surface::new(10.0, 200.0).unwrap(), 2_000.0).unwrap(),
    ]
}

/// The plant `pv::System::<K>::new` builds from the first `K` planes, evaluated.
fn fixed<const K: usize>(
    planes: &[pv::Array; 4],
    inverter: pv::Inverter,
    limit_and_horizon: Option<pv::Horizon>,
    s: SunPosition,
    w: pv::Weather,
    g: Grade,
) -> pv::Breakdown<K> {
    let arrays: [pv::Array; K] = core::array::from_fn(|i| planes[i]);
    let mut plant = pv::System::new(arrays, inverter);
    if let Some(h) = limit_and_horizon {
        plant = plant.with_export_limit(4_000.0).unwrap().with_horizon(h);
    }
    plant.breakdown(s, w, g)
}

#[test]
fn from_slice_equals_the_fixed_plant_bit_for_bit() {
    let site = berlin();
    let planes = four_planes();
    let inverter = pv::Inverter::pvwatts(9_000.0, 0.96).unwrap();
    let horizon = pv::Horizon::new(&[4.0, 8.0, 12.0, 6.0]).unwrap();
    for k in 1..=4 {
        let runtime = pv::System::<4>::from_slice(&planes[..k], inverter).unwrap();
        assert_eq!(runtime.arrays(), &planes[..k]);
        for extras in [None, Some(horizon)] {
            let r = match extras {
                Some(h) => runtime.with_export_limit(4_000.0).unwrap().with_horizon(h),
                None => runtime,
            };
            // A year at hourly steps, interval means: nights, dawns and noons.
            for h in 0..8_760 {
                let (a, b) = (
                    UtcTime::from_unix(1_767_225_600 + h * 3_600),
                    UtcTime::from_unix(1_767_225_600 + (h + 1) * 3_600),
                );
                let s = sun::position_during(site, a, b);
                let clear = irradiance::clear_sky_ineichen(s, site, 3.0).ghi;
                let w = pv::Weather::from_ghi(0.8 * clear, 8.0, 2.0).with_stability(Some(0.02));
                for g in GRADES {
                    let got = r.breakdown(s, w, g);
                    let (ac, dc, used): (f64, f64, Vec<pv::ArrayBreakdown>) = match k {
                        1 => {
                            let b = fixed::<1>(&planes, inverter, extras, s, w, g);
                            (b.ac_w, b.dc_w, b.arrays.to_vec())
                        }
                        2 => {
                            let b = fixed::<2>(&planes, inverter, extras, s, w, g);
                            (b.ac_w, b.dc_w, b.arrays.to_vec())
                        }
                        3 => {
                            let b = fixed::<3>(&planes, inverter, extras, s, w, g);
                            (b.ac_w, b.dc_w, b.arrays.to_vec())
                        }
                        _ => {
                            let b = fixed::<4>(&planes, inverter, extras, s, w, g);
                            (b.ac_w, b.dc_w, b.arrays.to_vec())
                        }
                    };
                    assert_eq!(got.ac_w.to_bits(), ac.to_bits(), "k={k} h={h} {g:?}");
                    assert_eq!(got.dc_w.to_bits(), dc.to_bits(), "k={k} h={h} {g:?}");
                    assert_eq!(&got.arrays[..k], used.as_slice(), "k={k} h={h} {g:?}");
                    assert!(got.arrays[k..].iter().all(|a| *a == pv::ArrayBreakdown::UNUSED), "k={k} h={h}");
                    assert_eq!(r.ac_power(s, w, g).to_bits(), ac.to_bits());
                }
            }
        }
    }
}

#[test]
fn from_slice_refuses_no_arrays_and_too_many() {
    let planes = four_planes();
    let inverter = pv::Inverter::pvwatts(9_000.0, 0.96).unwrap();
    assert_eq!(
        pv::System::<4>::from_slice(&[], inverter),
        Err(Error::OutOfRange { what: "arrays", value: 0.0, min: 1.0, max: 4.0 })
    );
    assert_eq!(
        pv::System::<3>::from_slice(&planes, inverter),
        Err(Error::OutOfRange { what: "arrays", value: 4.0, min: 1.0, max: 3.0 })
    );
    let full = pv::System::<4>::from_slice(&planes, inverter).unwrap();
    assert_eq!(full, pv::System::new(planes, inverter));
}

#[test]
fn unused_slots_stay_zero_for_an_unknown_sunlit_fraction() {
    let planes = four_planes();
    let p = pv::System::<4>::from_slice(&planes[..2], pv::Inverter::pvwatts(9_000.0, 0.96).unwrap()).unwrap();
    let s = SunPosition { sunlit_fraction: f64::NAN, ..sun::position(berlin(), at(2026, 6, 21, 11, 0)) };
    let b = p.breakdown(s, pv::Weather::from_ghi(800.0, 20.0, 2.0), Grade::Forecast);
    assert!(b.ac_w.is_nan());
    assert_eq!(b.arrays[2..], [pv::ArrayBreakdown::UNUSED; 2]);
}

#[test]
fn the_night_sun_is_dark_and_the_unknown_sun_is_nan_everywhere() {
    let site = berlin();
    let flat = Surface::new(30.0, 180.0).unwrap();
    let c = Components { ghi: 600.0, dni: 500.0, dhi: 200.0 };
    let atmosphere = irradiance::Rest2Atmosphere {
        pressure_pa: 101_325.0,
        albedo: 0.2,
        angstrom_alpha: 1.3,
        angstrom_beta: 0.06,
        ozone_atm_cm: 0.33,
        precipitable_water_cm: 2.0,
        no2_atm_cm: 0.0002,
    };
    let plant = pv::System::<4>::from_slice(&four_planes(), pv::Inverter::pvwatts(9_000.0, 0.96).unwrap())
        .unwrap()
        .with_horizon(pv::Horizon::new(&[5.0; 8]).unwrap());
    let weather = [
        pv::Weather::from_ghi(600.0, 20.0, 2.0),
        pv::Weather::from_ghi(600.0, 20.0, 2.0).with_stability(Some(0.05)),
        pv::Weather::from_components(c, 20.0, 2.0),
    ];
    let values = |s: SunPosition| -> Vec<f64> {
        let poa = |p: irradiance::PlaneOfArray| [p.beam, p.circumsolar, p.sky_diffuse, p.ground_diffuse];
        let comp = |c: Components| [c.ghi, c.dni, c.dhi];
        let mut v = vec![irradiance::clear_sky_haurwitz(s)];
        v.extend(comp(irradiance::clear_sky_ineichen(s, site, 3.0)));
        v.extend(comp(irradiance::clear_sky_rest2(s, atmosphere)));
        v.extend(comp(irradiance::erbs(600.0, s)));
        v.extend(comp(irradiance::dirint(600.0, s, None)));
        v.extend(comp(irradiance::dirint(600.0, s, Some(0.05))));
        v.extend(comp(irradiance::engerer2(600.0, 800.0, s, irradiance::Resolution::Hourly)));
        v.extend(comp(irradiance::yang4(600.0, 800.0, s, 0.4)));
        for f in [irradiance::isotropic, irradiance::hay_davies, irradiance::hdkr, irradiance::perez] {
            v.extend(poa(f(c, s, flat, 0.2)));
        }
        for w in weather {
            for g in GRADES {
                let b = plant.breakdown(s, w, g);
                v.extend([b.ac_w, b.dc_w, b.ac_inverter_w, b.clipped_w, b.curtailed_w]);
                v.extend(comp(b.components));
                for a in b.arrays {
                    v.extend(poa(a.poa));
                    v.extend([a.effective_w_m2, a.dc_w, a.dc_after_losses_w]);
                }
            }
        }
        v
    };
    assert!(SunPosition::NIGHT.apparent_elevation_deg.is_finite() && !SunPosition::NIGHT.is_up());
    for (i, v) in values(SunPosition::NIGHT).into_iter().enumerate() {
        assert_eq!(v.to_bits(), 0f64.to_bits(), "value {i} at night: {v}");
    }
    for (i, v) in values(SunPosition::NAN).into_iter().enumerate() {
        assert!(v.is_nan(), "value {i} for an unknown sun: {v}");
    }
}

#[test]
fn one_array_is_a_list_of_one() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let w = pv::Weather::from_ghi(850.0, 24.0, 2.0);
    let one: pv::System = plant(35.0, 180.0);
    let a = one.arrays()[0];
    let again = pv::System::new([a], *one.inverter());
    for g in GRADES {
        assert_eq!(one.ac_power(s, w, g), again.ac_power(s, w, g));
    }
}

#[test]
fn each_array_keeps_its_own_parameters() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let base = pv::Array::new(Surface::new(35.0, 180.0).unwrap(), 5_000.0).unwrap();
    let dirty = base.with_losses(pv::Losses { soiling: 20.0, ..pv::Losses::PVWATTS }).unwrap();
    let plant = pv::System::new([base, dirty], pv::Inverter::pvwatts(20_000.0, 0.96).unwrap());
    let [clean, soiled] = plant.breakdown(s, pv::Weather::from_ghi(850.0, 24.0, 2.0), Grade::Forecast).arrays;
    assert_eq!(clean.dc_w, soiled.dc_w);
    assert!(soiled.dc_after_losses_w < 0.85 * clean.dc_after_losses_w);
}

// ── Grades ─────────────────────────────────────────────────────────────────────────────

#[test]
fn both_grades_run_perez_with_the_physical_modifier() {
    let s = sun::position(berlin(), at(2026, 6, 21, 7, 0));
    let w = pv::Weather::from_components(Components { ghi: 400.0, dni: 270.0, dhi: 244.0 }, 18.0, 2.0);
    let settlement = plant(35.0, 180.0).breakdown(s, w, Grade::Settlement);
    let forecast = plant(35.0, 180.0).breakdown(s, w, Grade::Forecast);
    assert_eq!(settlement, forecast);
    let [a] = settlement.arrays;
    let south = Surface::new(35.0, 180.0).unwrap();
    assert_eq!(a.poa, irradiance::perez(settlement.components, s, south, irradiance::ALBEDO_DEFAULT));
    assert!(a.iam < 1.0 && a.iam > 0.5, "{a:?}");
    assert!(a.effective_w_m2 < a.poa.total());
}

// ── Perez, Ineichen, airmass ───────────────────────────────────────────────────────────

#[test]
fn perez_keeps_nan_and_a_dark_sky_is_zero() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let south = Surface::new(35.0, 180.0).unwrap();
    let dark = irradiance::perez(Components { ghi: 0.0, dni: 0.0, dhi: 0.0 }, s, south, 0.25);
    assert_eq!(dark, irradiance::PlaneOfArray::NIGHT);
    let nan = irradiance::perez(Components { ghi: 100.0, dni: 50.0, dhi: f64::NAN }, s, south, 0.25);
    assert!(nan.sky_diffuse.is_nan() && nan.circumsolar.is_nan());
}

#[test]
fn ineichen_is_zero_at_night_and_brighter_on_a_mountain() {
    let night = sun::position(berlin(), at(2026, 6, 21, 23, 0));
    assert_eq!(irradiance::clear_sky_ineichen(night, berlin(), 3.0), Components::NIGHT);
    let t = at(2026, 6, 21, 11, 0);
    let low = Site::new(46.5, 8.0, 500.0).unwrap();
    let high = Site::new(46.5, 8.0, 3_500.0).unwrap();
    let (a, b) = (
        irradiance::clear_sky_ineichen(sun::position(low, t), low, 3.0),
        irradiance::clear_sky_ineichen(sun::position(high, t), high, 3.0),
    );
    assert!(b.ghi > a.ghi && b.dni > a.dni, "{a:?} {b:?}");
    assert!((a.ghi - (a.dhi + a.dni * sun::position(low, t).cos_zenith())).abs() < 1e-9);
}

#[test]
fn airmass_is_one_overhead_and_undefined_below_the_horizon() {
    assert!((renewables::atmosphere::airmass_relative(0.0) - 1.0).abs() < 1e-3);
    assert!(renewables::atmosphere::airmass_relative(90.5).is_nan());
}

// ── Interval means ─────────────────────────────────────────────────────────────────────

#[test]
fn a_daylight_interval_is_its_midpoint() {
    let (a, b) = (at(2026, 6, 21, 10, 0), at(2026, 6, 21, 11, 0));
    let during = sun::position_during(berlin(), a, b);
    let mid = sun::position(berlin(), a.midpoint(b));
    assert_eq!(during, mid);
    assert_eq!(during.sunlit_fraction, 1.0);
    assert_eq!(sun::position_during(berlin(), b, a), during);
}

#[test]
fn a_sunrise_interval_finds_the_sunlit_minutes() {
    // Find sunrise to the second, then ask for the hour that ends 20 minutes after it.
    let mut t = at(2026, 6, 21, 2, 0);
    while !sun::position(berlin(), t).is_up() {
        t = UtcTime::from_unix(t.unix_seconds() + 1);
    }
    let end = UtcTime::from_unix(t.unix_seconds() + 20 * 60);
    let start = UtcTime::from_unix(end.unix_seconds() - 3600);
    let s = sun::position_during(berlin(), start, end);
    assert!((s.sunlit_fraction - 1.0 / 3.0).abs() <= 2.0 / 3600.0, "{s:?}");
    let middle = sun::position(berlin(), UtcTime::from_unix(t.unix_seconds() + 10 * 60));
    assert!((s.apparent_elevation_deg - middle.apparent_elevation_deg).abs() < 0.01, "{s:?} {middle:?}");
}

#[test]
fn a_night_interval_gives_zero() {
    let s = sun::position_during(berlin(), at(2026, 12, 21, 20, 0), at(2026, 12, 21, 21, 0));
    assert_eq!(s.sunlit_fraction, 0.0);
    for g in GRADES {
        assert_eq!(plant(35.0, 180.0).ac_power(s, pv::Weather::from_ghi(50.0, 0.0, 1.0), g), 0.0);
    }
}

#[test]
fn the_widest_interval_terminates_in_either_order() {
    for (a, b) in [(i64::MIN, i64::MAX), (i64::MAX, i64::MIN), (i64::MIN, i64::MIN)] {
        let s = sun::position_during(berlin(), UtcTime::from_unix(a), UtcTime::from_unix(b));
        assert!(s.sunlit_fraction.is_nan() || (0.0..=1.0).contains(&s.sunlit_fraction), "{s:?}");
    }
}

#[test]
fn a_tiny_sunlit_fraction_stays_within_its_share_of_the_rating() {
    let s = SunPosition { sunlit_fraction: 1e-9, ..sun::position(berlin(), at(2026, 6, 21, 3, 0)) };
    for g in GRADES {
        let p = plant(90.0, 60.0).ac_power(s, pv::Weather::from_ghi(500.0, 15.0, 1.0), g);
        assert!(p.is_finite() && (0.0..=8_000.0 * 1e-9).contains(&p), "{p}");
    }
}

// ── Horizon ────────────────────────────────────────────────────────────────────────────

#[test]
fn a_horizon_hides_the_low_sun_from_beam_and_circumsolar_only() {
    let horizon = pv::Horizon::new(&[10.0; 36]).unwrap();
    let s = sun::position(berlin(), at(2026, 6, 21, 4, 0));
    assert!(s.apparent_elevation_deg > 0.0 && s.apparent_elevation_deg < 10.0, "{s:?}");
    let w = pv::Weather::from_ghi(150.0, 12.0, 1.0);
    for g in GRADES {
        let open = east_west().breakdown(s, w, g);
        let hidden = east_west().with_horizon(horizon).breakdown(s, w, g);
        assert!(hidden.horizon_hides_sun && !open.horizon_hides_sun);
        for (o, h) in open.arrays.iter().zip(&hidden.arrays) {
            assert_eq!((h.poa.beam, h.poa.circumsolar), (0.0, 0.0));
            assert_eq!((h.poa.sky_diffuse, h.poa.ground_diffuse), (o.poa.sky_diffuse, o.poa.ground_diffuse));
        }
        assert!(hidden.ac_w < open.ac_w);
    }
    // At noon the same horizon changes nothing.
    let noon = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let w = pv::Weather::from_ghi(850.0, 24.0, 2.0);
    assert_eq!(
        east_west().with_horizon(horizon).ac_power(noon, w, Grade::Forecast),
        east_west().ac_power(noon, w, Grade::Forecast)
    );
}

#[test]
fn the_horizon_interpolates_and_wraps_through_north() {
    let mut skyline = [0.0; 36];
    skyline[0] = 20.0; // north
    skyline[35] = 10.0; // 350°
    let h = pv::Horizon::new(&skyline).unwrap();
    assert!((h.elevation_deg(355.0) - 15.0).abs() < 1e-9);
    assert!((h.elevation_deg(5.0) - 10.0).abs() < 1e-9);
    assert!((h.elevation_deg(-5.0) - 15.0).abs() < 1e-9);
    assert_eq!(h.elevation_deg(180.0), 0.0);
}

#[test]
fn a_bad_horizon_is_refused_with_the_value_and_the_range() {
    let msg = |p: &[f64]| pv::Horizon::new(p).unwrap_err().to_string();
    assert!(msg(&[]).contains("horizon points = 0"), "{}", msg(&[]));
    assert!(msg(&[0.0; 361]).contains("horizon points = 361"));
    assert!(msg(&[5.0, -1.0]).contains("horizon_deg (below 90) = -1"), "{}", msg(&[5.0, -1.0]));
    assert!(msg(&[5.0, -1.0]).ends_with("is outside [0, 90]"));
    assert!(msg(&[0.0; 361]).ends_with("is outside [1, 360]"));
    assert!(msg(&[90.0]).contains("horizon_deg (below 90) = 90"));
    assert!(msg(&[f64::NAN]).contains("horizon_deg = NaN"));
    assert!(pv::Horizon::new(&[0.0; 360]).is_ok());
}

// ── Wind ───────────────────────────────────────────────────────────────────────────────

/// A 2 MW curve published in 0.5 m/s steps (kW), cut-in 3 m/s, cut-out 25 m/s.
fn turbine() -> wind::PowerCurve<Vec<(f64, f64)>> {
    let kw = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 40.0, 90.0, 160.0, 255.0, 380.0, 535.0, 720.0, 925.0, 1150.0, 1380.0,
        1600.0, 1770.0, 1900.0, 1970.0, 2000.0,
    ];
    let points: Vec<(f64, f64)> = kw
        .iter()
        .enumerate()
        .map(|(i, p)| (0.5 * i as f64, p * 1000.0))
        .chain([(25.0, 2_000_000.0)])
        .collect();
    wind::PowerCurve::new(points, 3.0, 25.0).unwrap()
}

#[test]
fn the_curve_on_the_tenth_grid_is_the_linear_interpolation() {
    let curve = turbine();
    for k in 0..=300 {
        let v = f64::from(k) / 10.0;
        let want = if v < 3.0 || v > 25.0 {
            0.0
        } else {
            // The bracketing published points, by hand: the 0.1 m/s grid.
            let (lo, hi) =
                curve.points().windows(2).map(|w| (w[0], w[1])).find(|(a, b)| a.0 <= v && v <= b.0).unwrap();
            lo.1 + (hi.1 - lo.1) * (v - lo.0) / (hi.0 - lo.0)
        };
        assert!((curve.power(v) - want).abs() <= 1e-9, "{v}: {} != {want}", curve.power(v));
    }
}

#[test]
fn the_curve_returns_published_points_exactly_and_stops_above_the_cut_out() {
    let curve = turbine();
    for &(v, p) in curve.points() {
        if v >= 3.0 {
            assert_eq!(curve.power(v), p, "{v}");
        }
    }
    assert_eq!(curve.power(2.999), 0.0);
    assert_eq!(curve.power(25.0), 2_000_000.0);
    assert_eq!(curve.power(25.000_001), 0.0);
    assert_eq!(curve.power(-4.0), 0.0);
    assert_eq!(curve.power(f64::INFINITY), 0.0);
    assert!(curve.power(f64::NAN).is_nan());
    assert_eq!(curve.rated_w(), 2_000_000.0);
    assert_eq!((curve.cut_in_m_s(), curve.cut_out_m_s()), (3.0, 25.0));
}

#[test]
fn a_curve_from_a_static_table_or_an_array_needs_no_allocation() {
    const TABLE: &[(f64, f64)] = &[(3.0, 0.0), (12.0, 2e6), (25.0, 2e6)];
    let borrowed = wind::PowerCurve::new(TABLE, 3.0, 25.0).unwrap();
    let owned = wind::PowerCurve::new([(3.0, 0.0), (12.0, 2e6), (25.0, 2e6)], 3.0, 25.0).unwrap();
    assert_eq!(borrowed.power(7.5), owned.power(7.5));
    assert_eq!(borrowed.power(7.5), 1e6);
}

#[test]
fn the_two_averagings_agree_on_a_straight_segment_and_differ_at_the_knee() {
    use wind::Averaging::{CurveAtMeanSpeed, MeanOfCurve};
    let curve = wind::PowerCurve::new([(3.0, 0.0), (12.0, 2e6), (25.0, 2e6)], 3.0, 25.0).unwrap();
    let straight = [5.0, 6.0, 7.5, 9.0, 10.0];
    let (a, b) =
        (curve.interval_mean(&straight, CurveAtMeanSpeed), curve.interval_mean(&straight, MeanOfCurve));
    assert!((a - b).abs() <= 1e-9 * a, "{a} {b}");
    // Across the rated knee the curve is concave: the mean of the curve is lower.
    let knee = [10.0, 11.0, 12.0, 13.0, 14.0];
    let at_mean = curve.interval_mean(&knee, CurveAtMeanSpeed);
    let of_curve = curve.interval_mean(&knee, MeanOfCurve);
    assert_eq!(at_mean, curve.power(12.0));
    assert_eq!(of_curve, knee.iter().map(|&v| curve.power(v)).sum::<f64>() / 5.0);
    assert!(of_curve < at_mean);
    // Minutes above the cut-out count as 0 in the mean of the curve only.
    let storm = [24.0, 24.5, 25.5, 26.0];
    assert_eq!(curve.interval_mean(&storm, CurveAtMeanSpeed), 2e6);
    assert_eq!(curve.interval_mean(&storm, MeanOfCurve), 1e6);
    for averaging in [CurveAtMeanSpeed, MeanOfCurve] {
        assert!(curve.interval_mean(&[], averaging).is_nan());
        assert!(curve.interval_mean(&[8.0, f64::NAN], averaging).is_nan());
        // Values near f64::MAX: the mean of finite values stays finite.
        let huge = wind::PowerCurve::new([(0.0, 1e308), (1e308, 1e308)], 0.0, 1e308).unwrap();
        assert_eq!(huge.interval_mean(&[1e308, 1e308], averaging), 1e308);
    }
}

#[test]
fn a_wrong_curve_is_refused_with_the_value() {
    let err = |p: &[(f64, f64)], cut_in: f64, cut_out: f64| {
        wind::PowerCurve::new(p, cut_in, cut_out).unwrap_err().to_string()
    };
    assert_eq!(err(&[(3.0, 0.0)], 3.0, 3.0), "power curve points = 1 is outside [2, inf]");
    assert_eq!(
        err(&[(3.0, 0.0), (2.0, 1.0)], 3.0, 3.0),
        "power curve speed_m_s = 2 must be above the previous value 3"
    );
    assert_eq!(err(&[(-1.0, 0.0), (2.0, 1.0)], 0.0, 2.0), "power curve speed_m_s = -1 is outside [0, inf]");
    assert_eq!(err(&[(1.0, -5.0), (2.0, 1.0)], 1.0, 2.0), "power curve power_w = -5 is outside [0, inf]");
    assert_eq!(
        err(&[(1.0, f64::NAN), (2.0, 1.0)], 1.0, 2.0),
        "power curve power_w = NaN is not a finite number"
    );
    assert_eq!(err(&[(3.0, 0.0), (25.0, 1.0)], 2.5, 25.0), "cut_in_m_s = 2.5 is outside [3, 25]");
    assert_eq!(err(&[(3.0, 0.0), (25.0, 1.0)], 3.0, 26.0), "cut_out_m_s = 26 is outside [3, 25]");
    assert_eq!(
        err(&[(3.0, 0.0), (25.0, 1.0)], 10.0, 10.0),
        "cut_out_m_s = 10 must be above the previous value 10"
    );
    assert_eq!(err(&[(3.0, 0.0), (25.0, 1.0)], f64::NAN, 25.0), "cut_in_m_s = NaN is not a finite number");
    assert!(matches!(
        wind::PowerCurve::new([(3.0, 0.0), (3.0, 1.0)], 3.0, 3.0),
        Err(Error::NotIncreasing { value: 3.0, previous: 3.0, .. })
    ));
}

#[test]
fn air_density_refuses_a_percentage_and_impossible_states() {
    use renewables::atmosphere::air_density;
    assert!((air_density(15.0, 101_325.0, 0.0) - 1.225).abs() < 1e-3);
    assert!(air_density(15.0, 101_325.0, 1.0) < air_density(15.0, 101_325.0, 0.0));
    assert!(air_density(-10.0, 101_325.0, 0.5) > air_density(30.0, 101_325.0, 0.5));
    for (t, p, rh) in [
        (15.0, 101_325.0, 80.0),
        (15.0, 101_325.0, -0.1),
        (-273.15, 101_325.0, 0.5),
        (15.0, -1.0, 0.5),
        (100.0, 50_000.0, 1.0),
    ] {
        assert!(air_density(t, p, rh).is_nan(), "{t} {p} {rh}");
    }
    assert!(air_density(f64::NAN, 101_325.0, 0.5).is_nan());
    assert!(wind::normalise_wind_speed(10.0, 0.0, 1.225).is_nan());
    assert!(wind::normalise_wind_speed(10.0, 1.2, -1.0).is_nan());
    assert!((wind::normalise_wind_speed(10.0, 1.225 * 8.0, 1.225) - 20.0).abs() < 1e-12);
}

// ── Engerer2, solar time, quality control ──────────────────────────────────────────────

const RESOLUTIONS: [irradiance::Resolution; 6] = [
    irradiance::Resolution::OneMinute,
    irradiance::Resolution::FiveMinutes,
    irradiance::Resolution::TenMinutes,
    irradiance::Resolution::FifteenMinutes,
    irradiance::Resolution::ThirtyMinutes,
    irradiance::Resolution::Hourly,
];

#[test]
fn solar_noon_is_twelve_within_a_minute_of_spa() {
    // Find the instant SPA puts the sun due south, to a second, on four days of the year.
    for (m, d) in [(1, 15), (4, 15), (6, 21), (11, 3)] {
        let (mut lo, mut hi) = (at(2026, m, d, 10, 30).unix_seconds(), at(2026, m, d, 11, 45).unix_seconds());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if sun::position(berlin(), UtcTime::from_unix(mid)).azimuth_deg < 180.0 {
                lo = mid
            } else {
                hi = mid
            }
        }
        let s = sun::position(berlin(), UtcTime::from_unix(lo));
        assert!((s.solar_time_h - 12.0).abs() < 1.0 / 60.0, "{m}-{d}: {s:?}");
    }
    let interval = sun::position_during(berlin(), at(2026, 6, 21, 11, 0), at(2026, 6, 21, 12, 0));
    assert_eq!(interval.solar_time_h, sun::solar_time_h(at(2026, 6, 21, 11, 30), 13.4));
}

#[test]
fn engerer2_follows_the_night_and_nan_policies() {
    let night = sun::position(berlin(), at(2026, 12, 21, 22, 0));
    let noon = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    for r in RESOLUTIONS {
        assert_eq!(irradiance::engerer2(500.0, 600.0, night, r), Components::NIGHT);
        let c = irradiance::engerer2(f64::NAN, 900.0, noon, r);
        assert!(c.ghi.is_nan() && c.dni.is_nan() && c.dhi.is_nan(), "{c:?}");
        let c = irradiance::engerer2(500.0, f64::NAN, noon, r);
        assert!(c.dni.is_nan() && c.dhi.is_nan(), "{c:?}");
    }
}

#[test]
fn yang4_and_rest2_follow_the_night_and_nan_policies() {
    let night = sun::position(berlin(), at(2026, 12, 21, 22, 0));
    let noon = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    assert_eq!(irradiance::yang4(500.0, 600.0, night, 0.3), Components::NIGHT);
    let c = irradiance::yang4(f64::NAN, 900.0, noon, 0.3);
    assert!(c.dni.is_nan() && c.dhi.is_nan(), "{c:?}");
    let c = irradiance::yang4(500.0, 900.0, noon, f64::NAN);
    assert!(c.dni.is_nan() && c.dhi.is_nan(), "{c:?}");
    // An hour mostly missing, or a night hour, has no Engerer2 input.
    assert!(irradiance::hourly_diffuse_fraction([(500.0, 900.0), (f64::NAN, 900.0)], noon).is_nan());
    assert!(irradiance::hourly_diffuse_fraction([(500.0, 900.0); 3], night).is_nan());
    assert!(irradiance::hourly_diffuse_fraction(std::iter::empty(), noon).is_nan());
    let atmosphere = irradiance::Rest2Atmosphere {
        pressure_pa: 101_325.0,
        albedo: 0.2,
        angstrom_alpha: 1.3,
        angstrom_beta: 0.05,
        ozone_atm_cm: 0.3,
        precipitable_water_cm: 1.5,
        no2_atm_cm: 0.0002,
    };
    assert_eq!(irradiance::clear_sky_rest2(night, atmosphere), Components::NIGHT);
    let c = irradiance::clear_sky_rest2(
        noon,
        irradiance::Rest2Atmosphere { angstrom_beta: f64::NAN, ..atmosphere },
    );
    assert!(c.ghi.is_nan(), "{c:?}");
}

#[test]
fn rest2_dims_with_aerosol_and_water_and_closes() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let clean = irradiance::Rest2Atmosphere {
        pressure_pa: 101_325.0,
        albedo: 0.2,
        angstrom_alpha: 1.3,
        angstrom_beta: 0.02,
        ozone_atm_cm: 0.3,
        precipitable_water_cm: 0.5,
        no2_atm_cm: 0.0002,
    };
    let a = irradiance::clear_sky_rest2(s, clean);
    let hazy = irradiance::clear_sky_rest2(s, irradiance::Rest2Atmosphere { angstrom_beta: 0.3, ..clean });
    let humid =
        irradiance::clear_sky_rest2(s, irradiance::Rest2Atmosphere { precipitable_water_cm: 4.0, ..clean });
    assert!(hazy.dni < 0.8 * a.dni && hazy.dhi > a.dhi, "{a:?} {hazy:?}");
    assert!(humid.ghi < a.ghi, "{a:?} {humid:?}");
    // Closure on the geometric zenith.
    let back = a.dni * s.zenith_deg().to_radians().cos() + a.dhi;
    assert!((back - a.ghi).abs() < 1e-9 * a.ghi);
    // Within 5 % of Ineichen at turbidity 2 on a very clean, dry day.
    let ineichen = irradiance::clear_sky_ineichen(s, berlin(), 2.0);
    assert!((a.ghi / ineichen.ghi - 1.0).abs() < 0.05, "{a:?} {ineichen:?}");
}

#[test]
fn engerer2_sees_a_clear_sky_and_an_overcast_one() {
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let clear = irradiance::clear_sky_ineichen(s, berlin(), 3.0).ghi;
    for r in RESOLUTIONS {
        let blue = irradiance::engerer2(clear, clear, s, r);
        let grey = irradiance::engerer2(0.15 * clear, clear, s, r);
        assert!(blue.dhi / blue.ghi < 0.25, "{r:?}: {blue:?}");
        assert!(grey.dhi / grey.ghi > 0.9, "{r:?}: {grey:?}");
        for c in [blue, grey] {
            // Closure on the geometric zenith the model uses.
            let back = c.dni * (s.zenith_deg().to_radians()).cos() + c.dhi;
            assert!((back - c.ghi).abs() < 1e-9 * c.ghi, "{r:?}: {c:?}");
        }
    }
    // Cloud enhancement: GHI above the clear sky is mostly diffuse light added by clouds.
    let enhanced = irradiance::engerer2(1.25 * clear, clear, s, irradiance::Resolution::OneMinute);
    assert!(
        enhanced.dhi / enhanced.ghi
            > irradiance::engerer2(clear, clear, s, irradiance::Resolution::OneMinute).dhi / clear
    );
}

#[test]
fn engerer2_puts_the_low_sun_and_a_negative_offset_in_the_diffuse() {
    let sunrise = SunPosition {
        elevation_deg: 2.0,
        apparent_elevation_deg: 2.3,
        ..sun::position(berlin(), at(2026, 6, 21, 3, 5))
    };
    let c = irradiance::engerer2(20.0, 25.0, sunrise, irradiance::Resolution::Hourly);
    assert_eq!((c.dni, c.dhi), (0.0, 20.0));
    let noon = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let c = irradiance::engerer2(-2.0, 900.0, noon, irradiance::Resolution::OneMinute);
    assert_eq!((c.dni, c.dhi), (0.0, -2.0));
}

#[test]
fn quality_flags_faults_and_keeps_the_weather() {
    let noon = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let night = sun::position(berlin(), at(2026, 12, 21, 22, 0));
    let good = Components { ghi: 820.0, dni: 790.0, dhi: 140.0 };
    assert!(quality::check(good, noon).passes());
    // A dark night with a pyranometer's small offset is fine; a bright one is a fault.
    assert!(quality::check(Components { ghi: -1.0, dni: 0.0, dhi: -1.0 }, night).passes());
    assert_eq!(quality::ghi(300.0, night), quality::Level::PhysicallyImpossible);
    assert_eq!(quality::ghi(-3.0, night), quality::Level::ExtremelyRare);
    assert_eq!(quality::ghi(f64::NAN, noon), quality::Level::Missing);
    // More direct light than arrives outside the atmosphere.
    assert_eq!(quality::dni(1_400.0, noon), quality::Level::PhysicallyImpossible);
    // Cloud enhancement above the clear sky: rare, still physically possible.
    assert_eq!(quality::ghi(1_500.0, noon), quality::Level::ExtremelyRare);
    // A shaded diffuse sensor that sees the sun: more diffuse than global.
    let shade_lost = Components { ghi: 400.0, dni: 0.0, dhi: 460.0 };
    assert!(!quality::diffuse_ratio_holds(shade_lost, noon));
    // A tracker that stopped: DNI far too low for the GHI and DHI.
    let stopped = Components { ghi: 820.0, dni: 150.0, dhi: 140.0 };
    assert!(!quality::closure_holds(stopped, noon));
    // A missing DNI fails the closure only where it is tested.
    let no_dni = Components { ghi: 820.0, dni: f64::NAN, dhi: 140.0 };
    assert!(!quality::closure_holds(no_dni, noon));
    assert!(quality::closure_holds(Components { ghi: 30.0, ..no_dni }, noon));
}

#[test]
fn quality_levels_order_from_plausible_to_missing() {
    use quality::Level::{ExtremelyRare, Missing, PhysicallyImpossible, Plausible};
    assert!(
        Plausible < ExtremelyRare && ExtremelyRare < PhysicallyImpossible && PhysicallyImpossible < Missing
    );
    let s = sun::position(berlin(), at(2026, 6, 21, 11, 0));
    let r = quality::check(Components { ghi: 1_500.0, dni: 1_400.0, dhi: f64::NAN }, s);
    assert_eq!(r.ghi.max(r.dni).max(r.dhi), Missing);
}

// ── Wind at the hub, the curve at the site's density ──────────────────────────────────

#[test]
fn the_density_curve_at_standard_air_is_the_published_curve() {
    let curve = turbine();
    for tenth in 0..=300 {
        let v = f64::from(tenth) / 10.0;
        assert_eq!(curve.power_at_density(v, 1.225), curve.power(v), "{v}");
    }
}

#[test]
fn the_density_curve_keeps_the_cut_in_and_cut_out_and_holds_rated_power() {
    let curve = turbine(); // cut-in 3, cut-out 25 m/s, rated from 10 m/s
    for rho in [0.9, 1.0, 1.1, 1.3, 1.4, 1.6] {
        assert_eq!(curve.power_at_density(2.9, rho), 0.0);
        assert_eq!(curve.power_at_density(25.1, rho), 0.0);
        // Dense air ends the scaled table below 25 m/s: the turbine stays at rated power.
        assert_eq!(curve.power_at_density(25.0, rho), curve.rated_w(), "{rho}");
        assert!(curve.power_at_density(9.0, rho) <= curve.rated_w());
    }
    // Thin air pushes a table that starts at the cut-in above it: nothing until the point.
    let from_cut_in = wind::PowerCurve::new([(3.0, 40e3), (10.0, 2e6), (25.0, 2e6)], 3.0, 25.0).unwrap();
    assert_eq!(from_cut_in.power_at_density(3.05, 0.9), 0.0);
    assert!(from_cut_in.power_at_density(3.5, 0.9) > 0.0);
    assert!(curve.power_at_density(9.0, 1.0) < curve.power(9.0));
    assert!(curve.power_at_density(9.0, 1.3) > curve.power(9.0));
    for rho in [0.0, -1.0, 4.1, f64::NAN, f64::INFINITY] {
        assert!(curve.power_at_density(9.0, rho).is_nan(), "{rho}");
    }
    assert!(curve.power_at_density(f64::NAN, 1.2).is_nan());
}

#[test]
fn wind_at_another_height() {
    use wind::Profile;
    let open = Profile::Logarithmic { roughness_m: 0.03, obstacle_height_m: 0.0 };
    let forest = Profile::Logarithmic { roughness_m: 1.0, obstacle_height_m: 20.0 };
    let v10 = 5.0;
    let up = wind::speed_at_height(v10, 10.0, 120.0, open);
    assert!(up > 6.5 && up < 7.5, "{up}");
    assert!(wind::speed_at_height(v10, 10.0, 120.0, Profile::ONE_SEVENTH) > v10);
    // Same height, same speed; down is slower; rough terrain shears more.
    assert!((wind::speed_at_height(v10, 100.0, 100.0, open) - v10).abs() < 1e-12);
    assert!(wind::speed_at_height(8.0, 100.0, 60.0, open) < 8.0);
    assert!(
        wind::speed_at_height(8.0, 100.0, 160.0, forest) > wind::speed_at_height(8.0, 100.0, 160.0, open)
    );
    // Data below the forest's displacement plus roughness cannot be extrapolated.
    assert!(wind::speed_at_height(v10, 10.0, 120.0, forest).is_nan());
    // Below the roughness length the log-law wind is calm.
    assert_eq!(wind::speed_at_height(v10, 10.0, 0.02, open), 0.0);
    for bad in [
        Profile::Logarithmic { roughness_m: 0.0, obstacle_height_m: 0.0 },
        Profile::Logarithmic { roughness_m: f64::NAN, obstacle_height_m: 0.0 },
    ] {
        assert!(wind::speed_at_height(v10, 10.0, 120.0, bad).is_nan());
    }
    assert!(wind::speed_at_height(v10, 0.0, 120.0, Profile::ONE_SEVENTH).is_nan());
    assert!(wind::speed_at_height(v10, 10.0, -5.0, Profile::ONE_SEVENTH).is_nan());
}

#[test]
fn hub_air_from_a_two_metre_forecast() {
    use renewables::atmosphere::{air_density, pressure_at_height, temperature_at_height};
    let t = temperature_at_height(10.0, 2.0, 152.0);
    assert!((t - 9.025).abs() < 1e-12);
    let p = pressure_at_height(100_000.0, 0.0, 152.0);
    assert!((p - 98_100.0).abs() < 1e-9);
    let rho = air_density(t, p, 0.6);
    assert!(rho > 1.19 && rho < 1.21, "{rho}");
    assert!(pressure_at_height(100_000.0, 0.0, 9_000.0).is_nan());
    assert!(pressure_at_height(f64::NAN, 0.0, 100.0).is_nan());
}

// ── DIRINT in the forecast grade ───────────────────────────────────────────────────────

#[test]
fn the_forecast_grade_splits_ghi_with_dirint() {
    let site = berlin();
    let plant = east_west();
    for (a, b) in
        [(at(2026, 6, 21, 10, 0), at(2026, 6, 21, 11, 0)), (at(2026, 6, 21, 2, 0), at(2026, 6, 21, 3, 0))]
    {
        let s = sun::position_during(site, a, b);
        let ghi = 0.55 * irradiance::clear_sky_ineichen(s, site, 3.0).ghi;
        for stability in [None, Some(0.01), Some(0.2)] {
            let weather = pv::Weather::from_ghi(ghi, 18.0, 3.0).with_stability(stability);
            let forecast = plant.breakdown(s, weather, Grade::Forecast);
            assert_eq!(forecast.decomposition, pv::Decomposition::Dirint);
            // The same as splitting by hand and passing the components (while the sun is up).
            let f = s.sunlit_fraction;
            let c = irradiance::dirint(ghi / f, s, stability);
            let by_hand = Components { ghi: c.ghi * f, dni: c.dni * f, dhi: c.dhi * f };
            let manual = plant.ac_power(s, pv::Weather::from_components(by_hand, 18.0, 3.0), Grade::Forecast);
            assert!((forecast.ac_w - manual).abs() <= 1e-9 * manual, "{} {manual}", forecast.ac_w);
            // Settlement ignores the stability: it stays Erbs, reproducible with pvlib.
            let settlement = plant.breakdown(s, weather, Grade::Settlement);
            assert_eq!(settlement.decomposition, pv::Decomposition::Erbs);
            let plain = plant.ac_power(s, pv::Weather::from_ghi(ghi, 18.0, 3.0), Grade::Settlement);
            assert_eq!(settlement.ac_w.to_bits(), plain.to_bits());
        }
    }
    let given = pv::Weather::from_components(Components { ghi: 500.0, dni: 400.0, dhi: 200.0 }, 18.0, 3.0);
    let s = sun::position(site, at(2026, 6, 21, 11, 0));
    let b = plant.breakdown(s, given.with_stability(Some(0.1)), Grade::Forecast);
    assert_eq!(b.decomposition, pv::Decomposition::Given);
    assert_eq!(b, plant.breakdown(s, given, Grade::Forecast));
}

#[test]
fn a_stability_index_skips_what_is_no_neighbour() {
    let site = berlin();
    let day = |hour, minute| sun::position(site, at(2026, 6, 21, hour, minute));
    let (now, before, after) = ((600.0, day(10, 0)), (500.0, day(9, 0)), (300.0, day(11, 0)));
    let index = irradiance::stability_index;
    let (left, right) = (index(now, Some(before), None).unwrap(), index(now, None, Some(after)).unwrap());
    let both = index(now, Some(before), Some(after)).unwrap();
    assert!((both - (left + right) / 2.0).abs() < 1e-15);
    // Unknown values, the night and a sun below 3° do not count.
    let low = sun::position(site, at(2026, 6, 21, 3, 5));
    assert!(low.is_up() && low.apparent_elevation_deg < 3.0, "{low:?}");
    for none in [(f64::NAN, day(9, 0)), (500.0, SunPosition::NAN), (0.0, SunPosition::NIGHT), (10.0, low)] {
        assert_eq!(index(now, Some(none), Some(after)), Some(right), "{none:?}");
        assert_eq!(index(now, Some(none), None), None, "{none:?}");
    }
    assert!(index((f64::NAN, day(10, 0)), Some(before), Some(after)).unwrap().is_nan());
    // An interval mean over the hour of sunrise counts as the light while the sun was up.
    let whole = SunPosition { sunlit_fraction: 0.5, ..day(9, 0) };
    assert_eq!(index(now, Some((250.0, whole)), None), Some(left));
}

#[test]
fn dirint_follows_the_sky() {
    let s = sun::position(berlin(), at(2026, 6, 21, 8, 0));
    let split = |ghi, stability| irradiance::dirint(ghi, s, stability);
    // Overcast: hardly any beam. Clear: mostly beam.
    assert!(split(80.0, Some(0.0)).dni < 1.0);
    let clear = split(620.0, Some(0.0));
    assert!(clear.dhi < 0.35 * clear.ghi, "{clear:?}");
    // Out of range stability is the nearest bin; more light than the sky holds still closes.
    assert_eq!(split(500.0, Some(-1.0)), split(500.0, Some(0.0)));
    assert_eq!(split(500.0, Some(7.0)), split(500.0, Some(1.0)));
    let enhanced = split(1_500.0, None);
    assert!((enhanced.dhi + enhanced.dni * s.cos_zenith() - 1_500.0).abs() < 1e-9);
    assert!(split(f64::NAN, None).dni.is_nan() && split(500.0, Some(f64::NAN)).dni.is_nan());
    assert_eq!(split(-3.0, None), Components { ghi: -3.0, dni: 0.0, dhi: -3.0 });
}

/// Papers cite the release they used.
#[test]
fn the_citation_file_names_this_version() {
    let citation = include_str!("../CITATION.cff");
    let line = concat!("version: ", env!("CARGO_PKG_VERSION"));
    assert!(citation.lines().any(|l| l == line), "update CITATION.cff to `{line}` and its date-released");
    let (minor, _) = env!("CARGO_PKG_VERSION").rsplit_once('.').unwrap();
    let guide = include_str!("../site/content/docs/getting-started.md");
    assert!(guide.contains(&format!("version = \"{minor}\"")), "getting-started.md names another version");
}

// ── Measured data: clear-sky detection, performance ratio, variability ──────────────────

fn clear_day(minutes: usize) -> (Vec<f64>, Vec<f64>) {
    let model: Vec<f64> =
        (0..minutes).map(|i| 900.0 * (std::f64::consts::PI * i as f64 / minutes as f64).sin()).collect();
    let measured = model.iter().map(|g| 0.95 * g).collect();
    (measured, model)
}

#[test]
fn clear_sky_detection_finds_the_clear_hours_and_the_scale() {
    let (mut measured, model) = clear_day(600);
    measured[280..320].iter_mut().for_each(|g| *g *= 0.4);
    measured[150] = f64::NAN;
    let mut clear = vec![false; 600];
    let limits = quality::ClearSkyLimits::RENO_HANSEN;
    let d =
        quality::detect_clear_sky(&measured, &model, irradiance::Resolution::OneMinute, limits, &mut clear)
            .unwrap();
    assert!(d.converged && (d.alpha - 0.95).abs() < 1e-3, "{d:?}");
    assert!(clear[100] && clear[450]);
    assert!(!clear[300], "the cloud");
    assert!(!clear[150], "a window with a gap is not clear");
    assert_eq!(d.clear_samples, clear.iter().filter(|f| **f).count());
    // At night the clear sky is 0: no window there is clear, whatever the sensor's offset.
    let night = vec![0.0; 30];
    let (m, c) = ([night.as_slice(), &measured].concat(), [night.as_slice(), &model].concat());
    let mut clear = vec![false; m.len()];
    let limits = quality::ClearSkyLimits::RENO_HANSEN;
    quality::detect_clear_sky(&m, &c, irradiance::Resolution::OneMinute, limits, &mut clear).unwrap();
    assert!(clear[..25].iter().all(|f| !f) && clear[130]);
}

#[test]
fn an_overcast_day_has_no_clear_sample_and_keeps_the_scale() {
    let (measured, model) = clear_day(600);
    let overcast: Vec<f64> =
        measured.iter().enumerate().map(|(i, g)| g * (0.3 + 0.2 * (i % 7) as f64 / 7.0)).collect();
    let mut clear = vec![true; 600];
    let limits = quality::ClearSkyLimits::RENO_HANSEN;
    let d =
        quality::detect_clear_sky(&overcast, &model, irradiance::Resolution::OneMinute, limits, &mut clear)
            .unwrap();
    assert_eq!(d, quality::Detection { alpha: 1.0, iterations: 1, converged: true, clear_samples: 0 });
    assert!(clear.iter().all(|f| !f), "the buffer is overwritten");
}

#[test]
fn clear_sky_detection_refuses_what_does_not_fit() {
    use irradiance::Resolution::{FiveMinutes, Hourly, OneMinute};
    use quality::ClearSkyLimits as L;
    let (m, c) = clear_day(100);
    let mut out = vec![false; 100];
    let run = |m: &[f64], c: &[f64], r, l, out: &mut [bool]| quality::detect_clear_sky(m, c, r, l, out);
    assert_eq!(
        run(&m, &c[..99], OneMinute, L::RENO_HANSEN, &mut out),
        Err(Error::LengthMismatch { what: "clear_sky_w_m2", expected: 100, found: 99 })
    );
    assert_eq!(
        run(&m, &c, OneMinute, L::RENO_HANSEN, &mut out[..10]),
        Err(Error::LengthMismatch { what: "clear", expected: 100, found: 10 })
    );
    // pvlib's defaults are for one-minute data: two five-minute samples are no window.
    assert!(matches!(
        run(&m, &c, FiveMinutes, L::RENO_HANSEN, &mut out),
        Err(Error::OutOfRange { what: "window_min", .. })
    ));
    assert!(matches!(
        run(&m, &c, Hourly, L::jordan_hansen(Hourly), &mut out),
        Err(Error::OutOfRange { what: "window_min", .. })
    ));
    assert!(matches!(
        run(&m[..5], &c[..5], OneMinute, L::RENO_HANSEN, &mut out[..5]),
        Err(Error::OutOfRange { what: "measured samples", .. })
    ));
    let none = L { max_iterations: 0, ..L::RENO_HANSEN };
    assert!(matches!(
        run(&m, &c, OneMinute, none, &mut out),
        Err(Error::OutOfRange { what: "max_iterations", .. })
    ));
    let nan = L { window_min: f64::NAN, ..L::RENO_HANSEN };
    assert!(matches!(
        run(&m, &c, OneMinute, nan, &mut out),
        Err(Error::NotFinite { what: "window_min", .. })
    ));
    assert_eq!(
        Error::LengthMismatch { what: "clear", expected: 100, found: 10 }.to_string(),
        "clear has 10 values, the measured series 100"
    );
}

#[test]
fn jordan_hansen_limits_follow_the_resolution() {
    use irradiance::Resolution;
    let one = quality::ClearSkyLimits::jordan_hansen(Resolution::OneMinute);
    let ten = quality::ClearSkyLimits::jordan_hansen(Resolution::TenMinutes);
    assert_eq!((one.window_min, one.max_diff_w_m2, one.var_diff), (50.0, 60.0, 0.005));
    assert_eq!((ten.window_min, ten.max_diff_w_m2, ten.slope_dev_w_m2), (75.0, 70.0, 67.5));
}

#[test]
fn performance_ratio_leaves_missing_intervals_out_of_both_sums() {
    let m = |ac_w, poa_w_m2, t_cell_c| pv::Measurement { ac_w, poa_w_m2, t_cell_c };
    let full = [m(800.0, 1000.0, 25.0), m(400.0, 500.0, 25.0)];
    let gappy =
        [m(800.0, 1000.0, 25.0), m(f64::NAN, 900.0, 25.0), m(400.0, f64::NAN, 25.0), m(400.0, 500.0, 25.0)];
    assert_eq!(pv::performance_ratio(full, 1000.0), 0.8);
    assert_eq!(pv::performance_ratio(gappy, 1000.0), 0.8);
    // A missing cell temperature only matters to the corrected ratio.
    let no_temperature = [m(800.0, 1000.0, 25.0), m(400.0, 500.0, f64::NAN)];
    assert_eq!(pv::performance_ratio(no_temperature, 1000.0), 0.8);
    assert_eq!(pv::performance_ratio_corrected(no_temperature, 1000.0, -0.004, 25.0), 0.8);
    assert!(pv::performance_ratio([m(f64::NAN, 1.0, 1.0)], 1000.0).is_nan());
    assert!(pv::performance_ratio(std::iter::empty(), 1000.0).is_nan());
    // At 25 °C reference and 25 °C cells the corrected ratio is the plain one.
    assert_eq!(pv::performance_ratio_corrected(full, 1000.0, -0.004, 25.0), 0.8);
}

#[test]
fn the_same_data_reference_temperature_cancels_the_correction() {
    let m = |ac_w, poa_w_m2, t_cell_c| pv::Measurement { ac_w, poa_w_m2, t_cell_c };
    let data = [m(700.0, 900.0, 55.0), m(300.0, 350.0, 30.0), m(90.0, 100.0, 12.0)];
    let same = pv::weighted_cell_temperature(data);
    let plain = pv::performance_ratio(data, 1000.0);
    assert!((pv::performance_ratio_corrected(data, 1000.0, -0.004, same) - plain).abs() < 1e-12);
    assert!((pv::performance_ratio_corrected(data, 1000.0, -0.004, 25.0) - plain).abs() > 0.05);
}

#[test]
fn variability_index_skips_gaps_and_is_one_on_the_clear_sky() {
    let clear = [0.0, 100.0, 250.0, 300.0, 280.0];
    let vi = quality::variability_index(clear.map(|c| (c, c)), irradiance::Resolution::FiveMinutes);
    assert_eq!(vi, 1.0);
    let gap = [(0.0, 0.0), (f64::NAN, 100.0), (250.0, 250.0), (300.0, 300.0)];
    assert_eq!(quality::variability_index(gap, irradiance::Resolution::OneMinute), 1.0);
    assert!(quality::variability_index([(1.0, 1.0)], irradiance::Resolution::OneMinute).is_nan());
}

// ── Orientation and size from measurements ────────────────────────────────────────────────

/// Clear-sky hours over 2026 at Berlin, the AC power `truth` delivers, with the sun at the
/// instant or as the mean over the hour.
fn clear_sky_year(truth: &pv::System, interval_mean: bool) -> Vec<pv::Observation> {
    let start = 1_767_225_600; // 2026-01-01
    (0..365 * 24)
        .map(|h| {
            let t = UtcTime::from_unix(start + 3_600 * h);
            if interval_mean {
                sun::position_during(berlin(), t, UtcTime::from_unix(start + 3_600 * (h + 1)))
            } else {
                sun::position(berlin(), t)
            }
        })
        .filter(|s| s.is_up())
        .map(|sun| {
            let weather =
                pv::Weather::from_components(irradiance::clear_sky_ineichen(sun, berlin(), 3.0), 12.0, 3.0);
            pv::Observation { sun, weather, ac_w: truth.ac_power(sun, weather, Grade::Forecast) }
        })
        .collect()
}

fn single(tilt: f64, azimuth: f64, p_dc0_w: f64) -> pv::System {
    pv::System::new(
        [pv::Array::new(Surface::new(tilt, azimuth).unwrap(), p_dc0_w).unwrap()],
        pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
    )
}

fn assert_fit(fit: pv::Fit, tilt: f64, azimuth: f64, p_dc0_w: f64) {
    assert!((fit.surface.tilt_deg() - tilt).abs() <= 0.1, "{fit:?}");
    assert!((fit.surface.azimuth_deg() - azimuth).abs() <= 0.1, "{fit:?}");
    assert!((fit.p_dc0_w / p_dc0_w - 1.0).abs() < 1e-3, "{fit:?}");
}

#[test]
fn fit_finds_an_orientation_across_north() {
    let guess = single(30.0, 180.0, 1_000.0);
    for (tilt, azimuth) in [(25.0, 340.0), (15.0, 10.0)] {
        let observations = clear_sky_year(&single(tilt, azimuth, 6_000.0), false);
        let fit = guess.fit(&observations, 0.0..=90.0, 300.0..=420.0).unwrap();
        assert_fit(fit, tilt, azimuth, 6_000.0);
        assert!(fit.rmse_w < 1.0, "{fit:?}");
    }
}

/// The angle between two planes' normals, degrees: what a wrong azimuth is worth.
fn between(a: Surface, b: Surface) -> f64 {
    let (ta, tb) = (a.tilt_deg().to_radians(), b.tilt_deg().to_radians());
    let turn = (a.azimuth_deg() - b.azimuth_deg()).to_radians();
    (ta.cos() * tb.cos() + ta.sin() * tb.sin() * turn.cos()).clamp(-1.0, 1.0).acos().to_degrees()
}

#[test]
fn fit_finds_every_roof_on_the_full_circle() {
    let guess = single(30.0, 180.0, 1_000.0);
    // Every fifth hour is plenty and keeps the grid of roofs quick.
    for tilt in [0.0, 1.0, 3.0, 5.0, 12.0, 30.0, 60.0] {
        for azimuth in [0.0, 3.0, 47.0, 90.0, 171.3, 200.0, 299.0, 340.0, 355.0, 359.6] {
            let truth = single(tilt, azimuth, 6_000.0);
            let observations: Vec<_> = clear_sky_year(&truth, false).into_iter().step_by(5).collect();
            let fit = guess.fit(&observations, 0.0..=90.0, 0.0..=360.0).unwrap();
            let truth = Surface::new(tilt, azimuth).unwrap();
            assert!((fit.surface.tilt_deg() - tilt).abs() <= 0.2, "{tilt}/{azimuth}: {fit:?}");
            assert!((fit.p_dc0_w / 6_000.0 - 1.0).abs() <= 2e-3, "{tilt}/{azimuth}: {fit:?}");
            assert!(between(fit.surface, truth) <= 0.2, "{tilt}/{azimuth}: {fit:?}");
        }
    }
}

#[test]
fn fit_stays_inside_a_partial_range() {
    let observations = clear_sky_year(&single(30.0, 200.0, 6_000.0), false);
    let fit = single(30.0, 180.0, 1_000.0).fit(&observations, 35.0..=60.0, 90.0..=180.0).unwrap();
    assert_eq!((fit.surface.tilt_deg(), fit.surface.azimuth_deg()), (35.0, 180.0), "{fit:?}");
}

#[test]
fn fit_leaves_out_clipping_curtailment_and_a_low_sun() {
    // 12 kWp behind an 8 kW inverter and a 5 kW export limit: the middle of every clear
    // day is cut off, and the fit has to work from the shoulders.
    let truth = single(35.0, 190.0, 12_000.0).with_export_limit(5_000.0).unwrap();
    let mut observations = clear_sky_year(&truth, false);
    let unlimited = single(35.0, 190.0, 12_000.0)
        .fit(&clear_sky_year(&single(35.0, 190.0, 12_000.0), false), 0.0..=90.0, 90.0..=270.0)
        .unwrap();
    // A low-sun sample a meter got wrong changes nothing.
    let low = observations.iter().position(|o| o.sun.apparent_elevation_deg < 5.0).unwrap();
    observations[low].ac_w = 4_000.0;
    let fit = single(30.0, 180.0, 1_000.0).with_export_limit(5_000.0).unwrap().fit(
        &observations,
        0.0..=90.0,
        90.0..=270.0,
    );
    let fit = fit.unwrap();
    assert_fit(fit, 35.0, 190.0, 12_000.0);
    assert!(fit.samples < unlimited.samples, "{} vs {}", fit.samples, unlimited.samples);
}

#[test]
fn fit_works_on_interval_means() {
    let truth = single(40.0, 160.0, 7_000.0);
    let observations = clear_sky_year(&truth, true);
    let fit = single(30.0, 180.0, 1_000.0).fit(&observations, 0.0..=90.0, 90.0..=270.0).unwrap();
    assert_fit(fit, 40.0, 160.0, 7_000.0);
}

#[test]
fn fit_refuses_bad_ranges_and_too_few_samples() {
    let guess = single(30.0, 180.0, 1_000.0);
    let observations = clear_sky_year(&single(30.0, 180.0, 5_000.0), false);
    let refused = |tilt: std::ops::RangeInclusive<f64>, azimuth: std::ops::RangeInclusive<f64>| match guess
        .fit(&observations, tilt, azimuth)
    {
        Err(Error::OutOfRange { what, .. } | Error::NotFinite { what, .. }) => what,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused(-1.0..=90.0, 0.0..=359.0), "tilt_deg start");
    assert_eq!(refused(40.0..=10.0, 0.0..=359.0), "tilt_deg end");
    assert_eq!(refused(0.0..=95.0, 0.0..=359.0), "tilt_deg end");
    assert_eq!(refused(f64::NAN..=90.0, 0.0..=359.0), "tilt_deg start");
    assert_eq!(refused(0.0..=90.0, 360.0..=400.0), "azimuth_deg start");
    assert_eq!(refused(0.0..=90.0, 200.0..=100.0), "azimuth_deg end");
    assert_eq!(refused(0.0..=90.0, 10.0..=371.0), "azimuth_deg end");
    let night: Vec<_> = observations
        .iter()
        .map(|o| pv::Observation { ac_w: 0.0, ..*o })
        .chain(observations.iter().take(2).copied())
        .collect();
    let few = guess.fit(&night, 0.0..=90.0, 0.0..=359.0);
    assert!(matches!(few, Err(Error::OutOfRange { what: "usable observations", .. })), "{few:?}");
}

#[test]
fn fit_is_repeatable_and_its_rmse_shows_clouds() {
    let truth = single(30.0, 200.0, 6_000.0);
    let clean = clear_sky_year(&truth, false);
    let guess = single(30.0, 180.0, 1_000.0);
    let first = guess.fit(&clean, 0.0..=90.0, 90.0..=270.0).unwrap();
    assert_eq!(first, guess.fit(&clean, 0.0..=90.0, 90.0..=270.0).unwrap());
    assert!(first.rmse_w < 1.0, "{first:?}");
    // Clouds on every third hour: the fit still answers, and says it fits badly.
    let cloudy: Vec<_> = clean
        .iter()
        .enumerate()
        .map(|(i, o)| pv::Observation { ac_w: if i % 3 == 0 { 0.4 * o.ac_w } else { o.ac_w }, ..*o })
        .collect();
    let fit = guess.fit(&cloudy, 0.0..=90.0, 90.0..=270.0).unwrap();
    assert!(fit.rmse_w > 300.0, "{fit:?}");
}
