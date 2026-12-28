+++
title = "Accuracy"
description = "How close renewables comes to measured irradiance: DIRINT, Erbs and Engerer2 at ten German weather stations, on the beam and on south, east and west roofs."
weight = 18
+++

A model can equal its reference to the last digit and still be the wrong model.
[Verification](@/docs/verification.md) shows the first; this page shows how the choices
compare with measurements.

## Splitting GHI

Most weather data gives only GHI. The chain has to guess how much of it was beam, and that
guess is its largest error. We compared the candidates with the German weather service's
measurements: global and diffuse irradiance at ten stations, 2023 to 2025.

Hourly values, bias / RMSE in % of the mean, averaged over the stations:

| Split | Beam | South 35° | East 30° | West 30° | South 35°, Nov–Feb |
|---|---|---|---|---|---|
| **DIRINT** with the hours before and after | −5.0 / **21.3** | −0.9 / **5.0** | +0.4 / **5.7** | −1.0 / **6.2** | +0.1 / **12.0** |
| DIRINT, one value alone | −2.2 / 22.9 | −0.4 / 5.4 | +0.5 / 6.1 | −0.8 / 6.5 | +1.9 / 13.6 |
| Erbs | −8.7 / 25.3 | −0.9 / 5.4 | −0.1 / 7.1 | −1.4 / 7.9 | −3.3 / 13.4 |
| Engerer2, Ineichen clear sky, Linke turbidity 3 | −9.7 / 25.5 | −1.5 / 5.8 | −0.2 / 7.0 | −1.0 / 7.5 | −1.7 / 12.5 |

- **DIRINT with its neighbours had the lowest RMSE in every column**, and also at 10 and 30
  minutes. That is why the forecast grade uses it.
- The gain is largest on **east and west roofs**, where morning and evening beam counts: the
  error falls by 12 to 24 %, depending on the station. On a south roof it falls by 2 to 11 %.
- **Without neighbours** DIRINT equals Erbs on a south roof and is slightly worse there in
  winter. Pass the hours before and after when you have them.
- The settlement grade keeps Erbs. Its promise is a number the other side can reproduce, not
  the smallest error.

## Onto the roof

Against tilted pyranometers at NREL's station in Golden, Colorado, with the beam, the diffuse
light and the albedo measured, hourly RMSE on a 40° south plane:

| Transposition | RMSE |
|---|---|
| **Perez 1990** (both grades) | 2.9 % |
| HDKR | 4.0 % |
| Hay–Davies | 4.2 % |
| isotropic | 6.4 % |

## What these numbers do not say

- They start from **measured** GHI. A forecast's own error comes on top and is usually larger.
- The German stations have no tilted sensors. "South 35°" compares the roof's irradiance from
  the split with that from the measured components, both through Perez.
- Ten stations in one country. At four stations in the United States DIRINT also beat Erbs.
  None is in the tropics.
- Kept: sun at least 5° up for the whole interval, diffuse between 3 and 105 % of GHI, beam
  below 1,100 W/m².
- Temperature, inverter and losses are not covered: public plants with known parameters are
  rare. `System::fit` and the performance ratio compare your own plant with its meter
  ([Measured data](@/docs/measured-data.md)).

## Reproduce it

`just validate` downloads the DWD files (CC BY 4.0) once, runs the splits and prints the
table. One station's year is in the test suite: `cargo test` fails if DIRINT stops beating
Erbs on it.

## Sources

- Deutscher Wetterdienst, Climate Data Center, *10-minute station observations of solar radiation*, [opendata.dwd.de](https://opendata.dwd.de/climate_environment/CDC/observations_germany/climate/10_minutes/solar/), CC BY 4.0.
- R. Perez, P. Ineichen, E. Maxwell, R. Seals, A. Zelenka (1992), *Dynamic global-to-direct irradiance conversion models*, ASHRAE Transactions 98(1), 354–369.
