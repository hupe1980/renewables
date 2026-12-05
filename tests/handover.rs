//! The handover to `bilarem`, the Redispatch settlement crate: the settlement grade's
//! module-plane irradiance `G_i` and the hub-height wind speed go in as decimals through
//! `bilarem::input`; the certified curve's `P_theo` is bilarem's.

use renewables::pv::{self, Grade};
use renewables::wind::{self, Profile};
use renewables::{Site, Surface, UtcTime, sun};

#[test]
fn module_plane_irradiance_goes_through_kw_per_m2() {
    let site = Site::new(52.52, 13.40, 34.0).unwrap();
    let plant = pv::System::new(
        [pv::Array::new(Surface::new(35.0, 180.0).unwrap(), 10_000.0).unwrap()],
        pv::Inverter::pvwatts(8_000.0, 0.96).unwrap(),
    );
    let t = UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0).unwrap();
    let b =
        plant.breakdown(sun::position(site, t), pv::Weather::from_ghi(850.0, 24.0, 2.0), Grade::Settlement);
    let [roof] = b.arrays;
    // W/m² to kW/m² before the call; bilarem rounds to 0.1 W/m².
    let g_i = bilarem::input::kw_per_m2(roof.poa.total() / 1000.0).unwrap();
    assert_eq!(g_i.scale(), 4);
    assert!((g_i.to_string().parse::<f64>().unwrap() * 1000.0 - roof.poa.total()).abs() <= 0.05);
    assert!(bilarem::input::kw_per_m2(f64::NAN).is_err()); // a NaN from the night policy is refused
}

#[test]
fn hub_wind_feeds_the_certified_curve() {
    let v = wind::speed_at_height(
        7.8,
        100.0,
        135.0,
        Profile::Logarithmic { roughness_m: 0.1, obstacle_height_m: 0.0 },
    );
    let curve = bilarem::wind::CertifiedCurve::new(
        &[("3".parse().unwrap(), "0".parse().unwrap()), ("12".parse().unwrap(), "3600".parse().unwrap())],
        "3".parse().unwrap(),
        "25".parse().unwrap(),
    )
    .unwrap();
    // bilarem has no speed conversion: the shortest decimal of the f64, as `input` does.
    let p_theo_kw = curve.theoretical_kw(v.to_string().parse().unwrap()).unwrap();
    let ours =
        renewables::wind::PowerCurve::new([(3.0, 0.0), (12.0, 3.6e6), (25.0, 3.6e6)], 3.0, 25.0).unwrap();
    // bilarem reads the speed at 0.1 m/s; renewables reads it as given, in binary floats
    // that miss the exact decimal by a few ulps (2040 kW against 2039.9999999999998): why
    // the settlement P_theo is bilarem's.
    let at_tenth = ours.power((v * 10.0).round() / 10.0) / 1000.0;
    assert!((p_theo_kw.to_string().parse::<f64>().unwrap() - at_tenth).abs() < 1e-9);
}
