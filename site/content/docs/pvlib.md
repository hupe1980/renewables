+++
title = "Coming from pvlib"
description = "The pvlib-python function for every renewables function, in Rust and Python, and where they differ."
weight = 40
+++

| pvlib | Rust | Python |
|---|---|---|
| `solarposition.spa_python(t, lat, lon, alt, pressure, temperature, delta_t)` | `sun::position_with(site, t, Atmosphere { pressure_pa, t_air_c }, delta_t_s)` | `sun.position(site, times, pressure_pa=…, temperature_c=…, delta_t_s=…)` |
| `Location.get_solarposition(t)` (pressure from altitude) | `sun::position(site, t)` | `sun.position(site, times)`; pvlib's angles: `sun.from_angles` |
| `spa.calculate_deltat(year, month)` | `sun::delta_t(t)` | `sun.delta_t(times)` |
| `irradiance.aoi_projection`, `aoi` | `sun::cos_incidence`, `sun::incidence_deg` | `sun.incidence_deg(sun, surface)` |
| `irradiance.get_extra_radiation(t)` (Spencer, 1366.1) | `irradiance::extraterrestrial(t)`, also `SunPosition::dni_extra_w_m2` | `sun.extraterrestrial(times)`, `SolarPosition.dni_extra_w_m2` |
| `clearsky.haurwitz(apparent_zenith)` | `irradiance::clear_sky_haurwitz(sun)` | `irradiance.clear_sky_haurwitz(sun)` |
| `irradiance.erbs(ghi, zenith, doy)` | `irradiance::erbs(ghi_w_m2, sun)` → `Components` | `irradiance.erbs(ghi, sun)` |
| `irradiance.dirint(ghi, zenith, times, pressure)` | `irradiance::dirint(ghi_w_m2, sun, irradiance::stability_index(…))` | `irradiance.dirint(ghi, sun)` |
| `irradiance.isotropic`, `haydavies`, `reindl` + `beam_component` + `get_ground_diffuse` | `irradiance::isotropic`, `hay_davies`, `hdkr(components, sun, surface, albedo)` → `PlaneOfArray` | `irradiance.transpose(components, sun, surface, model="isotropic")`, `"hay_davies"`, `"hdkr"` |
| `irradiance.perez(..., airmass=get_relative_airmass(apparent_zenith), return_components=True)` | `irradiance::perez(components, sun, surface, albedo)`: `circumsolar` is `poa_circumsolar`, `sky_diffuse` is `poa_isotropic + poa_horizon` | `irradiance.transpose(components, sun, surface)` |
| `Location.get_clearsky(times, model='ineichen', linke_turbidity=tl)` | `irradiance::clear_sky_ineichen(sun, site, tl)` | `irradiance.clear_sky_ineichen(sun, tl)` |
| `atmosphere.get_relative_airmass(z)` (Kasten–Young), `get_absolute_airmass(am, p)` | `atmosphere::airmass_relative`, `airmass_absolute` | `atmosphere.airmass_relative`, `airmass_absolute` |
| `iam.physical(aoi, n, K, L)`, `iam.martin_ruiz(aoi, a_r)` | `pv::iam::physical`, `pv::iam::martin_ruiz` | `pv.iam_physical`, `pv.iam_martin_ruiz` |
| `temperature.ross(poa, temp_air, noct)` | `pv::temperature::ross(poa_w_m2, t_air_c, noct_c)` | `pv.ross(poa_w_m2, t_air_c, noct_c)` |
| `temperature.faiman(poa, temp_air, wind_speed, u0, u1)` | `pv::temperature::faiman(poa_w_m2, t_air_c, wind_m_s, u0, u1)` | `pv.faiman(poa_w_m2, t_air_c, wind_m_s, u0, u1)` |
| `temperature.sapm_cell(poa, temp_air, wind_speed, **TEMPERATURE_MODEL_PARAMETERS['sapm'][...])` | `pv::temperature::sapm(poa_w_m2, t_air_c, wind_m_s, Sapm::OPEN_RACK_GLASS_POLYMER)` | `pv.sapm(poa_w_m2, t_air_c, wind_m_s, a, b, delta_t_c)` |
| `clearsky.detect_clearsky(measured, clearsky, times, infer_limits=..., return_components=True)` | `quality::detect_clear_sky(&measured, &clear_sky, resolution, ClearSkyLimits::jordan_hansen(resolution), &mut flags)` → `Detection { alpha, .. }` | `quality.detect_clear_sky(measured, clear_sky, resolution=…, limits="jordan_hansen")` |
| `pvsystem.pvwatts_dc(g, t, pdc0, gamma)` | `pv::pvwatts_dc(effective_w_m2, t_cell_c, p_dc0_w, gamma_pdc)` | `pv.pvwatts_dc(effective_w_m2, t_cell_c, p_dc0_w, gamma_pdc)` |
| `pvsystem.pvwatts_dc(..., k, cap_adjustment)` | `pv::pvwatts_dc_marion(..., k, cap_adjustment)` | `pv.pvwatts_dc_marion(..., k=…, cap_adjustment=…)` |
| `pvsystem.pvwatts_losses(...)` | `pv::pvwatts_losses(Losses { .. })`, `Losses::PVWATTS` | `pv.Losses(...).total_percent` |
| `inverter.pvwatts(pdc, pdc0, eta_inv_nom)`, `pvwatts_multi` | `pv::pvwatts_inverter(p_dc_w, p_dc0_w, eta_nom)`; `pv::System` sums its arrays | `pv.pvwatts_inverter(p_dc_w, p_dc0_w, eta_nom)` |
| `ModelChain` with several `Array`s | `pv::System::new([array, …], inverter)` with a `Grade`: the models are named, not inferred | `pv.System([array, …], inverter).ac_power(sun, …, grade=…)` |
| `tracking.singleaxis(zenith, azimuth, axis_tilt, axis_azimuth, max_angle, backtrack, gcr, cross_axis_tilt)` | `pv::Tracker::new(axis_tilt, axis_azimuth, max_angle)?.with_backtracking(gcr, cross_axis_tilt)?`, then `rotation_deg(sun)`, `surface(sun)` | `pv.track(pv.Tracker(…, backtracking=(gcr, cross_axis_tilt)), sun)` |
| `bifacial.infinite_sheds.get_irradiance(…, model='haydavies')` | `pv::infinite_sheds(components, sun, surface, pv::Rows::new(width, pitch, height)?, albedo)` | `pv.infinite_sheds(components, sun, surface, pv.Rows(width, pitch, height), albedo=…)` |
| `pvlib.iotools.get_pvgis_horizon` (data) | `pv::Horizon::new(&elevations)` | `pv.Horizon(elevations)` |

`pv::System` is exactly this pvlib composition, per array: `spa_python` (ΔT from
`calculate_deltat`, pressure from `alt2pres`) → `erbs` (settlement) or `dirint` (forecast)
with the apparent zenith →
`perez` with Kasten–Young airmass + `beam_component` + `get_ground_diffuse` → effective
irradiance `poa_direct · iam.physical(aoi) + poa_diffuse`, as `ModelChain` → `faiman` on
`poa_global` → `pvwatts_dc` → × (1 − `pvwatts_losses()` / 100); then
`inverter.pvwatts_multi` with `pdc0 = pac0 / eta` → `min(export limit)`. A tracker's plane comes from
`singleaxis`. For bifacial modules the back of `infinite_sheds`, times `iam.physical` on its direct
part and the bifaciality, joins both the effective irradiance and `poa_global`. The horizon and
the interval sun have no pvlib counterpart; they are checked with hand-built cases and
one-minute sub-sampling.

## Differences

| pvlib | renewables | Why |
|---|---|---|
| bad night data can give diffuse light (`erbs` sets DHI = GHI) | 0 when the sun is down | night policy |
| `perez` gives NaN for a daytime sky with DHI = DNI = 0 | 0 | a dark sky is dark |
| `perez` gives 0 for a NaN airmass | NaN | NaN is never hidden |
| `iam.martin_ruiz` raises for `a_r ≤ 0` | NaN | physics never fails |
| `spa_python` defaults ΔT to 67 s for every date | `sun::position` uses `delta_t(t)`, pvlib's `calculate_deltat` (75.4 s for 2026) | tracks ΔT across centuries; pass an observed value to `position_with` |
| `detect_clearsky` infers the step from the index and raises for unequal steps | the step is the `Resolution` you name; resample first, NaN for gaps | no time index in a numeric crate |
| `singleaxis` gives NaN at night | the rows lie flat | power is exactly 0 at night, not NaN |
| `infinite_sheds` adds up the row's view of the ground over 20 rows | the exact integral | less than 0.2 % of GHI apart |
| `backtrack=True` with `gcr=2/7` by default | no backtracking until you give the `gcr` | no hidden default |
| scalars, arrays, Series | one instant per call in Rust; arrays and Series in Python | the crate allocates nothing |
