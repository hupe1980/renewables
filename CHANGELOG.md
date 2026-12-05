# Changelog

## 0.4.0 (2026-12-05)

### Added

- `pv::System::from_slice`: a plant of 1 to `N` arrays known only at run time, one type
  for every count; refuses 0 or more than `N`. Unused slots are never evaluated; their
  breakdown is `pv::ArrayBreakdown::UNUSED`.
- `sun::SunPosition::NIGHT` (every night-policy function returns 0) and
  `SunPosition::NAN` (they return NaN).

### Changed

- `pv::System::arrays` returns `&[Array]`, the arrays in use (was `&[Array; N]`).
- `Weather::with_clear_sky` and `clear_sky_haurwitz` say which clear sky Engerer2 needs.
- Python: `System` takes 1 to 8 arrays through `from_slice`; the refusal reads
  `arrays = 9 is outside [1, 8]`. Results are unchanged.

## 0.3.0 (2026-12-05)

### Added

- The Python package `renewables` (`pip install renewables`): every model of the crate
  over numpy arrays and pandas time indexes, `sun.from_angles` for solar positions from
  elsewhere, picklable values; typed; one abi3 wheel per platform for CPython 3.11 and
  later and wheels for free-threaded 3.14t and 3.15t; tested against the crate's
  reference fixtures. The crate's API is unchanged.

## 0.2.0 (2026-12-05)

### Added

- `pv::System::fit`, `Observation`, `Fit`: a plant's tilt, azimuth and DC size from
  clear-sky measurements; deterministic; checked against pvanalytics.
- `irradiance::clear_sky_rest2`, `Rest2Atmosphere`: REST2 clear sky from aerosols, water
  vapour, ozone and NO₂; checked against bsrn.
- `irradiance::yang4`, `hourly_diffuse_fraction`: YANG4 separation of one-minute GHI;
  checked against bsrn.
- 41,617 reference rows.

### Changed

- `wind::PowerCurve` is documented for forecasts and plausibility; the settlement `P_theo`
  of a Redispatch claim is `bilarem::wind::CertifiedCurve`. No API change.

## 0.1.0 (2026-12-05)

A hard cut from 0.0.1, which only reserved the name.

### Added

- `UtcTime`, `Site`, `Surface`, `Error`: validated values; errors name the value and the
  range. `From` jiff and time behind the `jiff` and `time` features.
- `sun`: NREL SPA with refraction, ΔT, incidence, apparent solar time, and
  `position_during` for interval means.
- `irradiance`: extraterrestrial, Haurwitz and Ineichen clear sky, Erbs and Engerer2
  (with a required `Resolution`), isotropic, Hay–Davies, HDKR and Perez, ground reflection.
- `atmosphere`: pressure, Kasten–Young airmass, IEC humid-air density, temperature and
  pressure at hub height.
- `pv`: Ross, Faiman and SAPM cell temperature; physical and Martin–Ruiz IAM; PVWatts DC,
  losses and inverter; `System` with several arrays, a horizon, an export limit and a
  required `Grade` (`Settlement` frozen within a major version, `Forecast`);
  `Weather::with_clear_sky` for Engerer2 in the forecast grade; `breakdown` for every step.
- `pv::performance_ratio`, `performance_ratio_corrected`, `weighted_cell_temperature`
  (IEC 61724-1, NREL weather-corrected).
- `quality`: BSRN limits, closure and diffuse ratio; `detect_clear_sky` (Reno–Hansen,
  Jordan–Hansen limits); `variability_index`.
- `wind`: `PowerCurve` with explicit cut-in and cut-out, interval means with a required
  `Averaging`, `power_at_density`; `speed_at_height` with `Profile`;
  `normalise_wind_speed`.
- Features `std` (default) and `libm` (`no_std`).
- 31,781 reference rows from pvlib 0.16.1, bsrn 0.2.1, pvanalytics 0.2.2, windpowerlib 0.2.2
  and OpenOA 3.2, checked on every `cargo test`.

### Removed

- `cell_temperature_noct`: use `pv::temperature::ross(poa_w_m2, t_air_c, noct_c)`.

## 0.0.1 (2026-12-05)

- `cell_temperature_noct`: PV cell temperature by the NOCT model.
