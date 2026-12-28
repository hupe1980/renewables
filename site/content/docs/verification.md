+++
title = "Verification"
description = "How renewables is checked: pvlib, windpowerlib, OpenOA, bsrn, pvanalytics and RESKit fixtures, the SPA test case, property tests, golden values."
weight = 50
+++

## Reference fixtures

`tools/oracle/*.py` are self-contained `uv` scripts pinned to `pvlib==0.16.2`,
`windpowerlib==0.2.2`, `openoa==3.3.1`, `bsrn==0.2.1` and `pvanalytics==0.2.2` (and a package index date, so NumPy
and pandas cannot drift). RESKit 0.5.0 needs GDAL to install, so its script loads the one source
file it needs from a pinned commit and checks its SHA-256 before running it. They write `tests/fixtures/<library>-<version>/*.csv`, which are committed;
`cargo test` reads them with no Python. Each file's first line states the reference
library and version, the tolerance and the row count;
the test suite holds the ceiling for each, so a loosened, re-versioned or truncated
fixture fails. CI regenerates the fixtures and requires every flag, row count and header to
be identical and every number to agree within 1e-12 relative: NumPy's last digits differ
between platforms (up to 3e-13).

| Fixture | Rows | Tolerance | Largest difference |
|---|---|---|---|
| sun position (9 sites incl. ±89.9°, the date line, polar day/night; 1700 to 2100) | 720 | 1e-9° | 5e-11° |
| ΔT | 105 | 1e-12 relative | — |
| extraterrestrial | 1,256 | 1e-12 relative | — |
| Haurwitz | 12 | 1e-12 relative | — |
| Erbs (incl. negative GHI, GHI above extraterrestrial, zenith past 87°) | 648 | 1e-12 relative | — |
| DIRINT (all 252 bins of the table; both neighbours, one, none; two pressures) | 282 | 1e-11 relative | — |
| angle of incidence | 560 | 1e-9 | — |
| isotropic, Hay–Davies, HDKR, beam, ground (incl. components that do not close) | 700 | 1e-12 relative | — |
| Ross, Faiman | 288 | 1e-12 relative | — |
| PVWatts DC (with and without Marion) | 96 | 1e-12 relative | — |
| PVWatts inverter (incl. negative and zero DC, clipping) | 60 | 1e-12 relative | — |
| PVWatts losses | 5 | 1e-12 relative | — |
| the whole `System` chain, 5 plants, 4 weathers, each grade | 2 × 736 | 1e-9 relative | 2.5e-9 W |
| two arrays on one inverter, each grade | 2 × 312 | 1e-9 relative | 9e-10 W |
| single-axis trackers (nine axes in all quadrants, with and without backtracking and slope) | 1,008 | 1e-9° | — |
| both sides of long rows (five layouts, five planes, front and back shade, low sun) | 500 | 1e-9 relative | — |
| the `System` chain on a backtracking tracker, with and without a back side, each grade | 576 | 1e-9 relative | — |
| Perez 1990 with components (overcast to clear bins, zero DHI, low sun) | 1,344 | 1e-12 relative | — |
| Ineichen (3 altitudes, 5 turbidities) | 540 | 1e-12 relative | — |
| Kasten–Young and absolute airmass | 51 | 1e-12 relative | — |
| physical and Martin–Ruiz IAM | 162 | 1e-12 relative | — |
| wind power curve (windpowerlib; three curves, the 0.1 m/s grid, points, both ends) | 1,134 | 1e-12 relative | — |
| IEC humid air density (OpenOA; −40 to 40 °C, 70 to 105 kPa, dry to saturated) | 120 | 1e-12 relative | — |
| density-normalised wind speed (OpenOA) | 25 | 1e-12 relative | — |
| density-corrected power curve (windpowerlib, Svenningsen; three curves, 0.9 to 1.6 kg/m³) | 4,592 | 1e-12 relative | — |
| synthetic power curve (RESKit; eight turbines from 101 to 999 W/m²) | 415 | 1e-12 relative | — |
| wind at hub height (windpowerlib; log law with roughness and obstacles, power law) | 500 | 1e-12 relative | — |
| hub temperature and dry-air density (windpowerlib `linear_gradient`, `ideal_gas`) | 48 | 1e-12 relative | — |
| Engerer2 (bsrn; six resolutions, four sites, four days, overcast to cloud enhancement, negative GHI) | 3,456 | 1e-9 W/m² | 4e-13 W/m² (0 with std) |
| YANG4 (bsrn; one-minute days at three sites, clouds, cloud enhancement, gaps; the hourly input from the minutes) | 8,640 | 1e-9 W/m² | 6e-13 W/m² |
| REST2 (bsrn; seven atmospheres, clipped inputs, zenith 0 to 95°) | 392 | 1e-12 relative | 1e-15 relative |
| apparent solar time (bsrn; a year, ten longitudes from −180° to 180°) | 1,800 | 1e-12 h | — |
| BSRN quality flags (bsrn; 0.01 W/m² either side of every limit, NaN) | 1,736 | exact | — |
| clear-sky detection (pvlib; two days at 1, 5, 10, 15, 30 minutes, both sets of limits, clouds, overcast, a gap, the night) | 6,912 | every flag exact; alpha 1e-12 relative | — |
| SAPM cell temperature (pvlib; four mounting sets) | 384 | 1e-12 relative | — |
| performance ratio (plain, same-data and typical-year corrected) and variability index (pvanalytics, pvlib `pvwatts_dc`; five series) | 3,479 | 1e-12 relative | — |
| orientation and kWp fit (pvanalytics `infer_orientation_fit_pvwatts`; seven plants: east, west, steep, flat, clipped, a 2 % ripple) | 804 | 0.1°, 0.1 % and never further from the truth than pvanalytics | exact; pvanalytics up to 1° off |

45,446 rows in all. The same fixtures pass with the `libm` math path. A fixture file the
test suite does not list fails the tests.

## Where renewables differs from the references

| Reference | renewables | Why |
|---|---|---|
| Night rows may carry diffuse light from bad data (`erbs` sets DHI = GHI; bsrn's `engerer2_separation` too) | 0 | Night policy |
| `perez` gives NaN for a daytime sky with DHI = DNI = 0, and 0 for a NaN airmass | 0, and NaN | A dark sky is dark; NaN is never hidden |
| `spa_python` defaults ΔT to 67 s for every date | ΔT from `sun::delta_t` (pvlib's `calculate_deltat`) | tracks ΔT across centuries (fixtures from 1700 to 2100); `position_with` takes an observed value |
| `ross(poa_global, temp_air, noct)` | `ross(poa_w_m2, t_air_c, noct_c)` | Same order; units in the names |
| `ModelChain` infers models from parameters | `Grade` names the set | No inference |
| `singleaxis` gives NaN when the sun is down | rotation 0 | Night policy |
| `infinite_sheds` sums the row's view of the ground over 20 rows on a 100-point grid | the exact integral of the same formula; the fixture integrates it with SciPy | the published result is within 0.2 % of GHI and is checked too |
| windpowerlib `power_curve` is 0 outside the table | 0 below the cut-in and above the cut-out you state | the datasheet's limits, not the table's ends |
| bsrn `qc` tests fail a NaN value silently | `quality::Level::Missing` | a missing value is not a bad one |
| bsrn `engerer2_separation` takes times and a site and computes the sun itself | takes a `SunPosition` | one sun for the whole chain; the fixtures feed bsrn's zenith and E0n through it |
| bsrn `yang4_separation` resamples to hours itself; an hour with too little data takes the next hour's input | `hourly_diffuse_fraction` per hour, NaN for such an hour | no allocation; a gap is not borrowed from the future |
| bsrn uses a solar constant of 1361.1 W/m² for E0n | `SunPosition::dni_extra_w_m2` (1366.1, as pvlib) | one E0n for the whole chain; REST2 and Engerer2 come out 0.37 % higher |
| bsrn `rest2_model` gives 0 for a NaN zenith | NaN | a missing sun is not night |
| windpowerlib `power_curve_density_correction` is 0 outside the scaled table | 0 outside your cut-in and cut-out; the last power above the last scaled point | a dense-air curve ends early; the turbine does not stop there |
| windpowerlib `logarithmic_profile` raises for a high obstacle and turns negative below the roughness length | NaN, and 0 | physics never raises; calm is 0 m/s |
| OpenOA `compute_air_density`: kelvin, humidity defaults to 0.5, raises on negatives | °C, humidity required, NaN for impossible states | the crate's units; no hidden default; physics never raises |
| pvanalytics `performance_ratio_nrel` takes the reference cell temperature from the same data | `performance_ratio_corrected` takes `t_ref_c` (from a typical year, `weighted_cell_temperature`) | from the same data the correction cancels exactly |
| pandas skips a NaN in each sum on its own | an interval with a NaN is left out of both sums | IEC 61724-1; numerator and denominator cover the same time |
| pvlib `detect_clearsky` returns a new array | writes into a `&mut [bool]` you own | no allocation; a year of minutes in about 35 ms |
| pvanalytics `infer_orientation_fit_pvwatts` fits tilt and azimuth by local least squares from a start, with its own PVWatts chain, and returns no size | `System::fit`: a deterministic coarse-to-fine grid with the plant's own chain; the kWp in closed form | no start to get stuck at; the same data gives the same answer; size comes with orientation |

## Measurements

Equal to the reference says nothing about right. `tests/measured.rs` runs the splits on a
year of measured irradiance and fails if the forecast grade's stops beating the settlement
grade's. `just validate` compares the synthetic wind curves with published ones
([result](@/docs/wind.md#a-turbine-without-a-curve)). [Accuracy](@/docs/accuracy.md) has the results for ten stations.

## The interval sun

`tests/interval.rs` drives a two-array plant with one-minute clear-sky weather for three
sites and three seasons, averages the minutes to hours, and compares. With
`sun::position_during` each day's energy is within 1 % of the one-minute reference (worst
0.86 %; 1.15 % in the forecast grade, whose split has steps), and no sunrise or sunset hour is lost; the remaining error of those hours comes
from the chain's non-linearity at the low sun, which no single position removes.

## The SPA test case

Reda and Andreas's example (17 October 2003, 12:30:30 local, Golden, Colorado) gives a
zenith of 50.111622° and an azimuth of 194.340241° to six decimals.

## Property tests

Every public function is fed 10,000 cases of arbitrary `f64`, including NaN, ±∞,
subnormals and ±1e308: none panics. The plant's AC power is always NaN or within
[0, f · min(AC rating, export limit)] for a sunlit fraction f. `position_during`
terminates for any two instants. `UtcTime` never overflows (its midpoint is exact even
for `i64::MIN` and `i64::MAX` seconds). Engerer2 keeps DHI within [0, GHI] and DNI
non-negative for any non-negative GHI; the density-corrected curve stays within
[0, rated]. Clear-sky detection on any series and any limits either refuses with an
`Error` or flags whole windows of at least three samples. A tracker never leaves its range, and
rows never return more diffuse or reflected light than the sky and the ground send. A Cortex-M release build contains no panic
symbols.

## Golden settlement values

Twelve settlement-grade results (three sites, four instants, Erbs + Perez + physical
IAM) are frozen to 1e-12. A change
fails the tests and needs a major version: a counterparty reproducing a lost-energy claim
gets the same number from every 0.x/1.x release.
