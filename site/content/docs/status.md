+++
title = "Status"
description = "Every PV, irradiance and wind model in renewables, with its reference implementation and how closely the two agree."
weight = 80
+++

**Experimental**: the API may change before 1.0.

## Implemented

| Model | Function | Reference | State |
|---|---|---|---|
| Sun position, NREL SPA with refraction | `sun::position`, `position_with` | pvlib `spa_python`; Reda & Andreas test case | ✅ 1e-9° |
| ΔT, Espenak–Meeus | `sun::delta_t` | pvlib `calculate_deltat` | ✅ |
| Angle of incidence | `sun::cos_incidence`, `incidence_deg` | pvlib `aoi_projection`, `aoi` | ✅ |
| Extraterrestrial irradiance, Spencer | `irradiance::extraterrestrial` | pvlib `get_extra_radiation` | ✅ |
| Clear sky, Haurwitz | `irradiance::clear_sky_haurwitz` | pvlib `clearsky.haurwitz` | ✅ |
| Decomposition, Erbs | `irradiance::erbs` | pvlib `erbs` | ✅ |
| Decomposition, DIRINT, with the hours before and after | `irradiance::dirint`, `stability_index`, `pv::Weather::with_stability` | pvlib `dirint` | ✅ 1e-11 relative |
| Decomposition, Engerer2 (six resolutions) | `irradiance::engerer2` | bsrn `engerer2_separation` | ✅ 4e-13 W/m² |
| Decomposition, YANG4 (one minute, with the hour's Engerer2) | `irradiance::yang4`, `hourly_diffuse_fraction` | bsrn `yang4_separation` | ✅ 6e-13 W/m² |
| Apparent solar time, Ridley | `sun::solar_time_h`, `SunPosition::solar_time_h` | bsrn `_apparent_solar_time` | ✅ |
| BSRN quality control: limits, closure, diffuse ratio | `quality::check`, `ghi`, `dni`, `dhi`, `closure_holds`, `diffuse_ratio_holds` | bsrn `qc` | ✅ every flag |
| Transposition: isotropic, Hay–Davies, HDKR; ground | `irradiance::isotropic`, `hay_davies`, `hdkr`, `ground_diffuse` | pvlib `isotropic`, `haydavies`, `reindl`, `get_ground_diffuse` | ✅ |
| Cell temperature: Ross, Faiman | `pv::temperature::ross`, `faiman` | pvlib `temperature` | ✅ |
| PVWatts DC, Marion correction, losses, inverter | `pv::pvwatts_dc`, `pvwatts_dc_marion`, `pvwatts_losses`, `pvwatts_inverter` | pvlib `pvsystem`, `inverter` | ✅ |
| Transposition: Perez 1990 | `irradiance::perez` | pvlib `perez` | ✅ |
| Clear sky, Ineichen–Perez | `irradiance::clear_sky_ineichen` | pvlib `clearsky.ineichen` | ✅ |
| Clear sky, REST2 (aerosols, water, ozone, NO₂) | `irradiance::clear_sky_rest2`, `Rest2Atmosphere` | bsrn `rest2_model` | ✅ 1e-15 relative |
| Airmass, Kasten–Young; pressure | `atmosphere::airmass_relative`, `airmass_absolute`, `pressure_at_altitude` | pvlib `atmosphere` | ✅ |
| Incidence-angle modifiers: physical, Martin–Ruiz | `pv::iam::physical`, `martin_ruiz` | pvlib `iam` | ✅ |
| Plant chain: several arrays (a fixed or run-time count), export limit, horizon, two grades | `pv::System`, `System::from_slice` | pvlib composition (`pvwatts_multi`) | ✅ 1e-9 relative |
| Single-axis tracker with backtracking | `pv::Tracker` | pvlib `tracking.singleaxis` | ✅ 1e-9° |
| Bifacial rows: front and back irradiance, shade | `pv::infinite_sheds`, `Rows`, `Array::with_bifacial` | pvlib `bifacial.infinite_sheds` | ✅ 1e-9 relative |
| Interval-mean sun position | `sun::position_during` | one-minute sub-sampling | ✅ day within 1 % (forecast grade 1.2 %) |
| Horizon profile | `pv::Horizon` | hand-built cases | ✅ |
| Wind power curve: linear, cut-in, cut-out, interval means | `wind::PowerCurve`, `Averaging` | windpowerlib `power_curve`; the 0.1 m/s grid by hand | ✅ 1e-12 relative |
| Synthetic power curve from rated power and rotor diameter | `wind::PowerCurve::synthetic` | RESKit `PowerCurve.from_specific_power` | ✅ 1e-12 relative; forecasts only |
| Air density, IEC 61400-12-1 humid air | `atmosphere::air_density` | OpenOA `compute_air_density` | ✅ |
| Density-normalised wind speed (pitch-regulated) | `wind::normalise_wind_speed` | OpenOA `air_density_adjusted_wind_speed` | ✅ |
| Power curve at the site's air density (Svenningsen) | `wind::PowerCurve::power_at_density` | windpowerlib `power_curve_density_correction` | ✅ 1e-12 relative |
| Wind at hub height: log law, power law | `wind::speed_at_height`, `wind::Profile` | windpowerlib `logarithmic_profile`, `hellman` | ✅ |
| Temperature and pressure at hub height | `atmosphere::temperature_at_height`, `pressure_at_height` | windpowerlib `linear_gradient`, `ideal_gas` | ✅ |
| Clear-sky detection, Reno–Hansen with Jordan–Hansen limits | `quality::detect_clear_sky`, `ClearSkyLimits` | pvlib `detect_clearsky` | ✅ every flag |
| Cell temperature: SAPM | `pv::temperature::sapm`, `Sapm` | pvlib `temperature.sapm_cell` | ✅ |
| Performance ratio: IEC 61724-1, temperature-corrected (NREL) | `pv::performance_ratio`, `performance_ratio_corrected`, `weighted_cell_temperature` | pvanalytics `performance_ratio_nrel`; pvlib `pvwatts_dc(temp_ref)` | ✅ |
| Variability index | `quality::variability_index` | pvanalytics `variability_index` | ✅ |
| Orientation and kWp from clear-sky measurements | `pv::System::fit`, `Observation`, `Fit` | pvanalytics `infer_orientation_fit_pvwatts` | ✅ 0.1°, 0.1 % |

A two-array plant evaluation, SPA included, takes about 1.2 µs on a laptop (release
build); with the interval sun about 3.3 µs. A power curve reading takes about 3 ns; Engerer2
with a quality check about 30 ns; REST2 with YANG4 about 90 ns.

## Not in scope

Weather downloads and forecasting services (bring your own data), plant control, the
settlement of lost-energy claims (renewables supplies their physical inputs), and feed-in
remuneration.
