//! ems-forecast's former solar model against this library.
//!
//! `ems` below is a frozen, test-only copy of `ems-forecast/src/solar.rs` (same author,
//! MIT OR Apache-2.0), cut down to plain `f64`. The ladder swaps one piece at a time from
//! ems's model to the library's, so every difference has a named cause:
//!
//! 1. sun position: Spencer's series → NREL SPA (apparent elevation);
//! 2. solar constant: 1367 → 1366.1 W/m²;
//! 3. irradiance: ems's Erbs (5° floor, DNI capped) + HDKR, albedo 0.2 →
//!    pvlib's Erbs + Perez, albedo 0.25 (the settlement grade's plane of array);
//! 4. cell temperature: NOCT 45 °C (Ross) → Faiman with 1 m/s wind;
//! 5. modifier, losses and inverter: none, 14 % and a clamped efficiency → the physical
//!    incidence-angle modifier, PVWatts 14.08 % and pvlib's inverter.
//!
//! Sign: ems returns production as a negative load; the library returns it positive.
//! `cargo test --test ems_migration -- --ignored --nocapture` prints the report.

use renewables::irradiance;
use renewables::pv::{self, Grade};
use renewables::sun::{self, SunPosition};
use renewables::{Site, Surface, UtcTime};

mod ems {
    //! Frozen from ems-forecast `solar.rs` (2026-12). Do not change.
    use std::f64::consts::PI;

    pub const SOLAR_CONSTANT: f64 = 1367.0;
    const MIN_DECOMPOSITION_ELEVATION_DEG: f64 = 5.0;
    const GROUND_ALBEDO: f64 = 0.2;
    const ETA_REF: f64 = 0.9637;

    #[derive(Clone, Copy)]
    pub struct Sun {
        pub elevation_deg: f64,
        pub azimuth_deg: f64,
        pub dni_extra: f64,
    }

    impl Sun {
        fn is_up(self) -> bool {
            self.elevation_deg > 0.0
        }
        fn cos_zenith(self) -> f64 {
            self.elevation_deg.to_radians().sin().max(0.0)
        }
        fn clearness_index(self, ghi: f64) -> f64 {
            let e = self.dni_extra * self.cos_zenith();
            if self.elevation_deg < MIN_DECOMPOSITION_ELEVATION_DEG || e <= 0.0 {
                return 0.0;
            }
            (ghi / e).clamp(0.0, 1.0)
        }
    }

    fn erbs_diffuse_fraction(kt: f64) -> f64 {
        let kt = kt.clamp(0.0, 1.0);
        let kd = if kt <= 0.22 {
            1.0 - 0.09 * kt
        } else if kt <= 0.80 {
            0.9511 - 0.1604 * kt + 4.388 * kt.powi(2) - 16.638 * kt.powi(3) + 12.336 * kt.powi(4)
        } else {
            0.165
        };
        kd.clamp(0.0, 1.0)
    }

    /// `sun_position` at an instant (ems takes the slot's middle; the caller does here).
    pub fn sun_position(lat: f64, lon: f64, day_of_year: f64, hour_utc: f64) -> Sun {
        let gamma = 2.0 * PI * (day_of_year - 1.0) / 365.0;
        let eccentricity = 1.000_110
            + 0.034_221 * gamma.cos()
            + 0.001_280 * gamma.sin()
            + 0.000_719 * (2.0 * gamma).cos()
            + 0.000_077 * (2.0 * gamma).sin();
        let eot = 229.18
            * (0.000_075 + 0.001_868 * gamma.cos()
                - 0.032_077 * gamma.sin()
                - 0.014_615 * (2.0 * gamma).cos()
                - 0.040_849 * (2.0 * gamma).sin());
        let declination = 0.006_918 - 0.399_912 * gamma.cos() + 0.070_257 * gamma.sin()
            - 0.006_758 * (2.0 * gamma).cos()
            + 0.000_907 * (2.0 * gamma).sin()
            - 0.002_697 * (3.0 * gamma).cos()
            + 0.001_480 * (3.0 * gamma).sin();
        let solar_time = hour_utc + lon / 15.0 + eot / 60.0;
        let hour_angle = ((solar_time - 12.0) * 15.0).to_radians();
        let lat = lat.to_radians();
        let sin_el = lat.sin() * declination.sin() + lat.cos() * declination.cos() * hour_angle.cos();
        let elevation = sin_el.clamp(-1.0, 1.0).asin();
        let cos_az = (declination.sin() * lat.cos() - declination.cos() * lat.sin() * hour_angle.cos())
            / elevation.cos().max(1e-9);
        let az = cos_az.clamp(-1.0, 1.0).acos();
        let azimuth_deg = if hour_angle > 0.0 { 360.0 - az.to_degrees() } else { az.to_degrees() };
        Sun { elevation_deg: elevation.to_degrees(), azimuth_deg, dni_extra: SOLAR_CONSTANT * eccentricity }
    }

    pub fn clear_sky_ghi(sun: Sun) -> f64 {
        let cz = sun.cos_zenith();
        if cz <= 0.0 {
            return 0.0;
        }
        (1098.0 * cz * (-0.059 / cz).exp()).max(0.0)
    }

    fn cos_incidence(sun: Sun, tilt_deg: f64, azimuth_deg: f64) -> f64 {
        let tilt = tilt_deg.to_radians();
        let el = sun.elevation_deg.to_radians();
        let daz = (sun.azimuth_deg - azimuth_deg).to_radians();
        el.sin() * tilt.cos() + el.cos() * tilt.sin() * daz.cos()
    }

    pub fn plane_of_array(sun: Sun, ghi: f64, tilt_deg: f64, azimuth_deg: f64) -> f64 {
        if ghi <= 0.0 || !sun.is_up() {
            return 0.0;
        }
        let cz = sun.cos_zenith();
        if cz <= 0.0 {
            return 0.0;
        }
        let dhi = ghi * erbs_diffuse_fraction(sun.clearness_index(ghi));
        let bhi = ghi - dhi;
        let dni = (bhi / cz).min(sun.dni_extra);
        let bhi = dni * cz;
        let tilt = tilt_deg.to_radians();
        let ci = cos_incidence(sun, tilt_deg, azimuth_deg).max(0.0);
        let rb = ci / cz;
        let ai = (dni / sun.dni_extra).clamp(0.0, 1.0);
        let horizon = (bhi / ghi).max(0.0).sqrt();
        let sky_view = f64::midpoint(1.0, tilt.cos());
        let ground_view = f64::midpoint(1.0, -tilt.cos());
        dni * ci
            + dhi * ai * rb
            + dhi * (1.0 - ai) * sky_view * (1.0 + horizon * (tilt / 2.0).sin().powi(3))
            + ghi * GROUND_ALBEDO * ground_view
    }

    fn inverter_efficiency(load_ratio: f64, eta_nom: f64) -> f64 {
        if !load_ratio.is_finite() || load_ratio <= 0.0 {
            return 0.0;
        }
        ((eta_nom / ETA_REF) * (0.9858 - 0.0162 * load_ratio - 0.0059 / load_ratio)).clamp(0.0, 1.0)
    }

    /// `ArrayModel::ac_power` with `ArrayModel::new`'s defaults, as a positive number, the
    /// cell temperature as a parameter so the ladder can swap it.
    pub fn ac_power(kwp_dc_w: f64, ac_nominal_w: f64, poa: f64, cell_c: f64) -> f64 {
        if poa <= 0.0 {
            return 0.0;
        }
        let dc = (kwp_dc_w * (poa / 1000.0) * (1.0 + -0.004 * (cell_c - 25.0)) * (1.0 - 0.14)).max(0.0);
        let eff = inverter_efficiency(dc / (ac_nominal_w / 0.96), 0.96);
        (dc * eff).min(ac_nominal_w)
    }

    /// ems's NOCT cell temperature: 25 K above ambient at 800 W/m².
    pub fn cell_temperature(ambient_c: f64, poa: f64) -> f64 {
        ambient_c + poa / 800.0 * 25.0
    }
}

const BERLIN: (f64, f64, f64) = (52.52, 13.40, 34.0);
const DAYS: [(&str, i32, u32, u32); 7] = [
    ("1 February", 2026, 2, 1),
    ("March equinox", 2026, 3, 20),
    ("DST start", 2026, 3, 29),
    ("June solstice", 2026, 6, 21),
    ("September equinox", 2026, 9, 23),
    ("DST end", 2026, 10, 25),
    ("December solstice", 2026, 12, 21),
];
const ROOFS: [(&str, f64, f64); 2] = [("south 35°", 35.0, 180.0), ("east 30°", 30.0, 90.0)];
const AMBIENT_C: f64 = 15.0;
const WIND_M_S: f64 = 1.0;
const KWP: f64 = 10_000.0;
const AC: f64 = 8_000.0;

/// Daily energy in kWh at each rung of the ladder: [ems, +SPA, +1366.1, +irradiance,
/// +temperature, library].
fn ladder(y: i32, m: u32, d: u32, tilt: f64, az: f64) -> [f64; 6] {
    let site = Site::new(BERLIN.0, BERLIN.1, BERLIN.2).unwrap();
    let surface = Surface::new(tilt, az).unwrap();
    let plant =
        pv::System::new([pv::Array::new(surface, KWP).unwrap()], pv::Inverter::pvwatts(AC, 0.96).unwrap());
    let mut e = [0.0; 6];
    let start = UtcTime::from_ymd_hms(y, m, d, 0, 0, 0).unwrap().unix_seconds();
    for q in 0..96 {
        let t0 = start + q * 900;
        let mid = UtcTime::from_unix(t0).midpoint(UtcTime::from_unix(t0 + 900));
        let (_, _, _, hh, mm, ss) = mid.ymd_hms();
        let hour = f64::from(hh) + f64::from(mm) / 60.0 + f64::from(ss) / 3600.0;
        let doy = f64::from(mid.day_of_year());

        // 0: ems as it was.
        let s0 = ems::sun_position(BERLIN.0, BERLIN.1, doy, hour);
        let poa0 = ems::plane_of_array(s0, ems::clear_sky_ghi(s0), tilt, az);
        e[0] += ems::ac_power(KWP, AC, poa0, ems::cell_temperature(AMBIENT_C, poa0));

        // 1: SPA position (apparent elevation), ems's 1367 W/m².
        let lib = sun::position(site, mid);
        let s1 = ems::Sun {
            elevation_deg: lib.apparent_elevation_deg,
            azimuth_deg: lib.azimuth_deg,
            dni_extra: s0.dni_extra,
        };
        let poa1 = ems::plane_of_array(s1, ems::clear_sky_ghi(s1), tilt, az);
        e[1] += ems::ac_power(KWP, AC, poa1, ems::cell_temperature(AMBIENT_C, poa1));

        // 2: + pvlib's extraterrestrial irradiance (1366.1 W/m²).
        let s2 = ems::Sun { dni_extra: lib.dni_extra_w_m2, ..s1 };
        let poa2 = ems::plane_of_array(s2, ems::clear_sky_ghi(s2), tilt, az);
        e[2] += ems::ac_power(KWP, AC, poa2, ems::cell_temperature(AMBIENT_C, poa2));

        // 3: + the library's irradiance chain (the settlement grade: Erbs + Perez, albedo 0.25).
        let ghi = irradiance::clear_sky_haurwitz(lib);
        let b = plant.breakdown(lib, pv::Weather::from_ghi(ghi, AMBIENT_C, WIND_M_S), Grade::Settlement);
        let [a] = b.arrays;
        let poa3 = a.poa.total();
        e[3] += ems::ac_power(KWP, AC, poa3, ems::cell_temperature(AMBIENT_C, poa3));

        // 4: + Faiman cell temperature.
        e[4] += ems::ac_power(KWP, AC, poa3, a.cell_temperature_c);

        // 5: the library: + the incidence-angle modifier, PVWatts losses (14.08 %) and pvlib's inverter.
        e[5] += b.ac_w;
    }
    e.map(|w| w / 4.0 / 1000.0)
}

fn pct(a: f64, b: f64) -> f64 {
    if b == 0.0 { 0.0 } else { (a / b - 1.0) * 100.0 }
}

#[test]
fn every_difference_has_a_named_cause_and_the_total_stays_small() {
    for (_, y, m, d) in DAYS {
        for (_, tilt, az) in ROOFS {
            let e = ladder(y, m, d, tilt, az);
            // The ladder telescopes: the steps add up to the total by construction.
            let total = pct(e[5], e[0]);
            assert!(total.abs() < 15.0, "{y}-{m}-{d} {tilt}/{az}: {total:.2} % ({e:?})");
            // The sun position step is small: Spencer is good to about 0.5°.
            assert!(pct(e[1], e[0]).abs() < 3.0, "sun step {y}-{m}-{d}: {e:?}");
            // The solar constant step is the 0.07 % ratio, diluted by the curve.
            assert!(pct(e[2], e[1]).abs() < 0.2, "constant step {y}-{m}-{d}: {e:?}");
        }
    }
}

#[test]
#[ignore = "prints the migration report"]
fn report() {
    println!(
        "| Day | Roof | ems kWh | library kWh | total | sun position | solar constant | irradiance | temperature | IAM+losses+inverter |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for (name, y, m, d) in DAYS {
        for (roof, tilt, az) in ROOFS {
            let e = ladder(y, m, d, tilt, az);
            println!(
                "| {name} | {roof} | {:.2} | {:.2} | {:+.2} % | {:+.2} % | {:+.2} % | {:+.2} % | {:+.2} % | {:+.2} % |",
                e[0],
                e[5],
                pct(e[5], e[0]),
                pct(e[1], e[0]),
                pct(e[2], e[1]),
                pct(e[3], e[2]),
                pct(e[4], e[3]),
                pct(e[5], e[4])
            );
        }
    }
    // Sun position: the largest elevation difference over the reference days.
    let site = Site::new(BERLIN.0, BERLIN.1, BERLIN.2).unwrap();
    let mut worst: (f64, String) = (0.0, String::new());
    for (_, y, m, d) in DAYS {
        let start = UtcTime::from_ymd_hms(y, m, d, 0, 0, 0).unwrap().unix_seconds();
        for q in 0..96 {
            let mid = UtcTime::from_unix(start + q * 900 + 450);
            let (_, _, _, hh, mm, ss) = mid.ymd_hms();
            let s0 = ems::sun_position(
                BERLIN.0,
                BERLIN.1,
                f64::from(mid.day_of_year()),
                f64::from(hh) + f64::from(mm) / 60.0 + f64::from(ss) / 3600.0,
            );
            let s1: SunPosition = sun::position(site, mid);
            if s1.elevation_deg > 0.0 {
                let diff = (s0.elevation_deg - s1.elevation_deg).abs();
                if diff > worst.0 {
                    worst = (diff, mid.to_string());
                }
            }
        }
    }
    println!("\nLargest geometric elevation difference, sun up: {:.3}° at {}", worst.0, worst.1);
}
