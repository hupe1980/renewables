//! The splits of GHI on measurements: one year of hourly global and diffuse irradiance of the
//! German weather service at Potsdam (`tests/measured/`, CC BY 4.0, written by
//! `tools/validation/dwd_split.py --extract`).
//!
//! The settlement grade's Erbs is the yardstick; the forecast grade's DIRINT has to beat it.
//! The ten-station comparison behind the choice is `tools/validation/dwd_split.py`.

use renewables::irradiance::{self, Components};
use renewables::sun::{self, SunPosition};
use renewables::{Site, Surface, UtcTime};

const YEAR: &str = include_str!("measured/dwd-03987-2024.csv");
const ROWS: usize = 4_831;
const HOUR: i64 = 3_600;

struct Hour {
    end: i64,
    sun: SunPosition,
    ghi: f64,
    dhi: f64,
}

fn year() -> Vec<Hour> {
    let mut lines = YEAR.lines();
    let header = lines.next().unwrap();
    for part in ["station=03987", "name=Potsdam", "year=2024", &format!("rows={ROWS}")] {
        assert!(header.split(' ').any(|p| p == part), "{header}: no {part}");
    }
    assert!(lines.next().unwrap().contains("Deutscher Wetterdienst") && YEAR.contains("licence=CC BY 4.0"));
    assert_eq!(lines.next(), Some("hour_end_unix,ghi,dhi"));
    let site = Site::new(52.3812, 13.0622, 81.0).unwrap();
    let hours: Vec<Hour> = lines
        .map(|l| {
            let v: Vec<&str> = l.split(',').collect();
            let end: i64 = v[0].parse().unwrap();
            Hour {
                end,
                sun: sun::position_during(site, UtcTime::from_unix(end - HOUR), UtcTime::from_unix(end)),
                ghi: v[1].parse().unwrap(),
                dhi: v[2].parse().unwrap(),
            }
        })
        .collect();
    assert_eq!(hours.len(), ROWS);
    hours
}

/// The sun well up for the whole hour, and values a pyranometer pair can have measured.
fn usable(h: &Hour) -> bool {
    let beam = (h.ghi - h.dhi) / h.sun.cos_zenith();
    h.sun.apparent_zenith_deg() < 85.0
        && h.sun.sunlit_fraction > 0.999
        && h.ghi > 20.0
        && (0.03..1.05).contains(&(h.dhi / h.ghi))
        && beam < 1_100.0
}

/// Beam, and the light on a 35° south, a 30° east and a 30° west roof.
fn light(c: Components, sun: SunPosition) -> [f64; 4] {
    let roof = |tilt, azimuth| irradiance::perez(c, sun, Surface::new(tilt, azimuth).unwrap(), 0.25).total();
    [c.dni, roof(35.0, 180.0), roof(30.0, 90.0), roof(30.0, 270.0)]
}

/// RMSE in % of the mean measured value, for [`light`]'s four.
fn rmse(hours: &[Hour], split: impl Fn(usize, &Hour) -> Components) -> [f64; 4] {
    let (mut squares, mut sums, mut n) = ([0.0; 4], [0.0; 4], 0.0);
    for (i, h) in hours.iter().enumerate().filter(|(_, h)| usable(h)) {
        let dni = (h.ghi - h.dhi).max(0.0) / h.sun.cos_zenith();
        let want = light(Components { ghi: h.ghi, dni, dhi: h.dhi }, h.sun);
        let got = light(split(i, h), h.sun);
        for k in 0..4 {
            squares[k] += (got[k] - want[k]).powi(2);
            sums[k] += want[k];
        }
        n += 1.0;
    }
    assert!(n > 3_000.0, "{n} usable hours");
    core::array::from_fn(|k| 100.0 * (squares[k] / n).sqrt() / (sums[k] / n))
}

#[test]
fn dirint_beats_erbs_on_a_measured_year() {
    let hours = year();
    let neighbour = |i: Option<usize>, end: i64| {
        i.and_then(|i| hours.get(i)).filter(|h| h.end == end).map(|h| (h.ghi, h.sun))
    };
    let erbs = rmse(&hours, |_, h| irradiance::erbs(h.ghi, h.sun));
    let alone = rmse(&hours, |_, h| irradiance::dirint(h.ghi, h.sun, None));
    let dirint = rmse(&hours, |i, h| {
        let before = neighbour(i.checked_sub(1), h.end - HOUR);
        let after = neighbour(Some(i + 1), h.end + HOUR);
        irradiance::dirint(h.ghi, h.sun, irradiance::stability_index((h.ghi, h.sun), before, after))
    });
    eprintln!("RMSE %, beam, S, E, W: Erbs {erbs:.1?}, DIRINT alone {alone:.1?}, DIRINT {dirint:.1?}");
    let [beam, south, east, west] = core::array::from_fn(|k| dirint[k] / erbs[k]);
    assert!(beam < 0.90 && south < 0.98 && east < 0.88 && west < 0.88, "{beam} {south} {east} {west}");
    // Without neighbours: better on the beam and on east and west roofs, no worse to the south.
    let [beam, south, east, west] = core::array::from_fn(|k| alone[k] / erbs[k]);
    assert!(beam < 0.97 && south < 1.05 && east < 0.96 && west < 0.96, "{beam} {south} {east} {west}");
}
