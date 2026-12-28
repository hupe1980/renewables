//! The interval sun against one-minute sub-sampling.
//!
//! For a clear day, one-minute Haurwitz GHI drives the plant minute by minute; the mean of
//! those powers over each hour is the reference. The same minutes averaged to hourly GHI,
//! with the sun from `position_during`, must keep the day's energy within 1 % (settlement
//! grade; 1.25 % for the forecast grade, whose split has steps) and the sunrise and sunset
//! hours closer than the interval midpoint does (which loses an hour whose midpoint is below
//! the horizon). Measured, settlement and forecast: worst day 0.86 % and 1.15 %; worst edge
//! hour 14.6 % and 24.6 % of the mean hourly energy, the midpoint's 17.3 % and 27.4 %. The
//! rest is the chain's non-linearity at the low sun (both splits send all light to diffuse
//! above 87° zenith), which no single sun position removes.

use renewables::{Site, Surface, UtcTime, irradiance, pv, sun};

const SITES: [(f64, f64, f64); 3] = [(52.52, 13.40, 34.0), (48.14, 11.58, 520.0), (-33.86, 151.21, 58.0)];
const DAYS: [(i32, u32, u32); 3] = [(2026, 6, 21), (2026, 12, 21), (2026, 3, 20)];

fn plant() -> pv::System<2> {
    pv::System::new(
        [
            pv::Array::new(Surface::new(30.0, 90.0).unwrap(), 5_000.0).unwrap(),
            pv::Array::new(Surface::new(30.0, 270.0).unwrap(), 5_000.0).unwrap(),
        ],
        pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
    )
}

struct Day {
    /// (reference, interval sun, midpoint sun) energy in Wh for each edge hour.
    edge_hours: Vec<(f64, f64, f64)>,
    /// Daily energy in Wh: reference, interval sun, midpoint sun.
    totals: (f64, f64, f64),
}

fn day(site: Site, (y, m, d): (i32, u32, u32), g: pv::Grade) -> Day {
    let plant = plant();
    let start = UtcTime::from_ymd_hms(y, m, d, 0, 0, 0).unwrap().unix_seconds();
    let mut out = Day { edge_hours: Vec::new(), totals: (0.0, 0.0, 0.0) };
    for h in 0..24 {
        let (a, b) = (start + h * 3600, start + (h + 1) * 3600);
        let (mut ghi_sum, mut p_sum) = (0.0, 0.0);
        for minute in 0..60 {
            let t = UtcTime::from_unix(a + minute * 60 + 30);
            let s = sun::position(site, t);
            let ghi = irradiance::clear_sky_haurwitz(s);
            ghi_sum += ghi;
            p_sum += plant.ac_power(s, pv::Weather::from_ghi(ghi, 20.0, 2.0), g);
        }
        let (reference, ghi_mean) = (p_sum / 60.0, ghi_sum / 60.0);
        let w = pv::Weather::from_ghi(ghi_mean, 20.0, 2.0);
        let during = sun::position_during(site, UtcTime::from_unix(a), UtcTime::from_unix(b));
        let interval = plant.ac_power(during, w, g);
        let midpoint = plant.ac_power(sun::position(site, UtcTime::from_unix((a + b) / 2)), w, g);
        out.totals.0 += reference;
        out.totals.1 += interval;
        out.totals.2 += midpoint;
        if during.sunlit_fraction > 0.0 && during.sunlit_fraction < 1.0 {
            out.edge_hours.push((reference, interval, midpoint));
        }
    }
    out
}

#[test]
fn the_interval_sun_keeps_each_day_and_each_edge_hour() {
    check(pv::Grade::Settlement, 0.01);
    check(pv::Grade::Forecast, 0.0125);
}

fn check(grade: pv::Grade, day_limit: f64) {
    let (mut worst_day, mut worst_day_mid, mut worst_edge, mut worst_edge_mid) =
        (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for &(lat, lon, alt) in &SITES {
        let site = Site::new(lat, lon, alt).unwrap();
        for &date in &DAYS {
            let d = day(site, date, grade);
            let (r, i, m) = d.totals;
            let (ei, em) = ((i - r).abs() / r, (m - r).abs() / r);
            eprintln!(
                "{lat:>7} {date:?}: day {r:8.0} Wh, interval {:+.3} %, midpoint {:+.3} %",
                100.0 * (i - r) / r,
                100.0 * (m - r) / r
            );
            worst_day = worst_day.max(ei);
            worst_day_mid = worst_day_mid.max(em);
            for (r, i, m) in d.edge_hours {
                // Errors of an edge hour relative to the day's mean hourly energy.
                let scale = d.totals.0 / 24.0;
                worst_edge = worst_edge.max((i - r).abs() / scale);
                worst_edge_mid = worst_edge_mid.max((m - r).abs() / scale);
            }
        }
    }
    eprintln!(
        "{grade:?}: worst day: interval {:.3} %, midpoint {:.3} %; worst edge hour (of the mean hour): interval {:.2} %, midpoint {:.2} %",
        100.0 * worst_day,
        100.0 * worst_day_mid,
        100.0 * worst_edge,
        100.0 * worst_edge_mid
    );
    assert!(worst_day < day_limit, "day error {worst_day}");
    assert!(worst_edge < worst_edge_mid, "the interval sun must beat the midpoint at the edges");
}
