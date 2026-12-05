+++
title = "Measured data"
description = "Find the clear-sky periods in measured irradiance, compute the IEC 61724-1 and weather-corrected performance ratio, and score how variable the sky was."
weight = 37
+++

A plant with a pyranometer and a meter has a record: irradiance, power, temperature. Three
questions come up again and again. Which samples were under a clear sky? How well did the
plant perform? How much did clouds make the light jump?

## Clear-sky periods

`quality::detect_clear_sky` flags the clear samples of a measured series by Reno and
Hansen (2016), as pvlib's `detect_clearsky`. Bring a clear-sky model's series for the same
instants and the same plane:

```rust,hide_lines=18 19
use renewables::irradiance::{self, Resolution};
use renewables::quality::{self, ClearSkyLimits};
use renewables::{Site, UtcTime, sun};

let site = Site::new(52.52, 13.40, 34.0)?;
let start = UtcTime::from_ymd_hms(2026, 6, 21, 4, 0, 0)?.unix_seconds();
let instants = (0..900).map(|m| UtcTime::from_unix(start + 60 * m));
let model: Vec<f64> = instants.map(|t| irradiance::clear_sky_ineichen(sun::position(site, t), site, 3.0).ghi).collect();

// The pyranometer: 4 % below the model all day, and a cloud at noon.
let mut measured: Vec<f64> = model.iter().map(|g| 0.96 * g).collect();
measured[450..480].iter_mut().for_each(|g| *g *= 0.5);

let mut clear = vec![false; measured.len()];
let found = quality::detect_clear_sky(&measured, &model, Resolution::OneMinute, ClearSkyLimits::RENO_HANSEN, &mut clear)?;
assert!(clear[300] && !clear[465]);
println!("{} clear minutes; the model is {:.1} % too bright", found.clear_samples, 100.0 * (1.0 / found.alpha - 1.0));
# assert!((found.alpha - 0.96).abs() < 1e-3);
# Ok::<(), renewables::Error>(())
```

A window of samples is clear when its mean, its maximum, its line length, the variability
of its slopes and its largest jump all agree with the clear sky. A sample is clear when any
clear window holds it. The clear sky is then scaled to fit the clear samples
(`Detection::alpha`) and the test repeated until the scale settles.

| Limits | Use them for |
|---|---|
| `ClearSkyLimits::RENO_HANSEN` | one-minute data (pvlib's defaults: a 10-minute window) |
| `ClearSkyLimits::jordan_hansen(resolution)` | 1 to 30 minutes, GHI or POA (Jordan and Hansen 2023; pvlib's `infer_limits=True`) |

To change one threshold, keep the rest:
`ClearSkyLimits { window_min: 15.0, ..ClearSkyLimits::RENO_HANSEN }`.

Details:

- The flags go into a buffer you own (`&mut [bool]`, the length of the series): nothing is
  allocated, and a year of one-minute data takes about 35 ms.
- A window with a NaN is not clear. At night the clear sky is 0, so nothing is clear.
- Series of different lengths, a window under three samples, a series shorter than a
  window and `max_iterations: 0` are refused with an `Error` naming the value. Hourly data
  is too coarse: the Jordan–Hansen window holds only two hours.
- Resample to equal steps first; put NaN where data is missing.
- A clear flag is a statistical judgement, not proof. Use the clear samples to calibrate
  peak power, orientation or soiling, or to judge a clear-sky model; `alpha` far from 1
  says the clear-sky model's turbidity does not fit the site.

## Performance ratio

The performance ratio of IEC 61724-1 is the energy delivered over the energy the nameplate
would deliver at the measured irradiance:

```rust,hide_lines=1 2 3 4 5 6 7
# use renewables::pv::{self, Measurement};
# let p_dc0_w = 10_000.0;
# let august = [
#     Measurement { ac_w: 6_000.0, poa_w_m2: 800.0, t_cell_c: 55.0 },
#     Measurement { ac_w: 2_400.0, poa_w_m2: 300.0, t_cell_c: 38.0 },
# ];
# let january = [Measurement { ac_w: 7_040.0, poa_w_m2: 800.0, t_cell_c: 15.0 }];
let pr_august = pv::performance_ratio(august, p_dc0_w);
let pr_january = pv::performance_ratio(january, p_dc0_w);
assert!(pr_january > pr_august + 0.08); // the heat, not a fault
```

Each `Measurement` is one interval: AC power (or energy, if all intervals are equally
long), plane-of-array irradiance and cell temperature. The ratios take any iterator, so a
`Vec`, an array or a database cursor's `map` all work, in one pass and without allocating.
An interval with a missing value is left out of both sums, as IEC 61724-1 asks.

The plain ratio falls every summer: hot cells deliver less. The **weather-corrected**
ratio of NREL (Dierauf et al. 2013) expects less in the heat:

```rust,hide_lines=1 2 3 4 5 6 7
# use renewables::pv::{self, Measurement};
# let p_dc0_w = 10_000.0;
# let august = [
#     Measurement { ac_w: 6_000.0, poa_w_m2: 800.0, t_cell_c: 55.0 },
#     Measurement { ac_w: 2_400.0, poa_w_m2: 300.0, t_cell_c: 38.0 },
# ];
# let january = [Measurement { ac_w: 7_040.0, poa_w_m2: 800.0, t_cell_c: 15.0 }];
let t_ref_c = 35.0; // from a typical year, see below
let corrected = |m: &[Measurement]| pv::performance_ratio_corrected(m.iter().copied(), p_dc0_w, -0.004, t_ref_c);
assert!((corrected(&january) - corrected(&august)).abs() < 0.01);
```

The reference temperature `t_ref_c` must come from a **typical year**, not from the
period you rate: simulate the plant on a TMY (with `pv::System::breakdown`, which reports
each array's irradiance and cell temperature) and take `pv::weighted_cell_temperature` of
it. From the same data the correction cancels exactly and you get the plain ratio back.
pvanalytics' `performance_ratio_nrel` does just that. For IEC 61724-1's STC-corrected ratio,
use `t_ref_c = 25.0`.

The cell temperature comes from a back-sheet sensor (plus a few kelvin), or from a model:
`pv::temperature::sapm` is the Sandia model NREL's method uses, with four mounting sets
(`Sapm::OPEN_RACK_GLASS_POLYMER` is NREL's default).

## Variability index

The variability index of Stein, Hansen and Reno (2012) is the line length of the measured
series over that of the clear sky. It is 1 on a clear day; broken clouds give 5 to 20 on
one-minute data.

```rust,hide_lines=1 2 3
# use renewables::{irradiance::Resolution, quality};
# let measured = [0.0, 100.0, 10.0, 300.0, 20.0, 400.0];
# let clear_sky = [0.0, 100.0, 200.0, 300.0, 400.0, 500.0];
let vi = quality::variability_index(measured.into_iter().zip(clear_sky), Resolution::OneMinute);
assert!(vi > 2.0);
```

## Verification

Against pvlib 0.16.1 and pvanalytics 0.2.2 on 10,775 rows:

- every clear-sky flag, at 1 to 30 minutes with both sets of limits, including cloud
  passages, an overcast afternoon, a gap and the night, and the scale `alpha` to 1e-12;
- the SAPM cell temperature for the four mounting sets;
- the plain, same-data and typical-year performance ratios, and the variability index, on
  five series.

See [Verification](@/docs/verification.md).

## References

- M. J. Reno, C. W. Hansen (2016), *Identification of periods of clear sky irradiance in time series of GHI measurements*, Renewable Energy 90, 520–531.
- D. C. Jordan, C. Hansen (2023), *Clear-sky detection for PV degradation analysis using multiple regression*, Renewable Energy 209, 393–400.
- T. Dierauf, A. Growitz, S. Kurtz, J. L. B. Cruz, E. Riley, C. Hansen (2013), *Weather-Corrected Performance Ratio*, NREL/TP-5200-57991.
- IEC 61724-1:2021, *Photovoltaic system performance – Part 1: Monitoring*.
- J. S. Stein, C. W. Hansen, M. J. Reno (2012), *The variability index: a new and novel metric for quantifying irradiance and PV output variability*, World Renewable Energy Forum.
- D. L. King, W. E. Boyson, J. A. Kratochvil (2004), *Photovoltaic Array Performance Model*, SAND2004-3535.
