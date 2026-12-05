+++
title = "How it works"
description = "From the sun's position to AC watts: the physics of a PV yield model (SPA, Erbs, Engerer2, Perez, IAM, Faiman, PVWatts, horizon, interval means), each step with its equation, assumptions and the renewables function."
weight = 15
+++

A PV yield model answers one question: given the weather and the plant, how much AC power
comes out? It does that in six steps. Each step below is a plain function in renewables;
`pv::System` runs them in this order.

```text
 weather: GHI, air temperature, wind          plant: site, arrays, inverter, horizon
        │                                              │
        ▼                                              ▼
 1 sun position ──► 2 decomposition ──► 3 transposition ──► 4 cell temperature
   (instant or        GHI → DNI + DHI     onto each array       (how hot?)
    interval)                             (POA, horizon, IAM)
                                                │
                    6 inverter, export limit ◄── 5 DC power, losses
                      AC watts (sum of arrays)     (PVWatts, per array)
```

## Words you will meet

| Term | Meaning |
|---|---|
| **GHI** | global horizontal irradiance: all sunlight on a flat horizontal surface, W/m². What most weather services and pyranometers deliver |
| **DNI** | direct normal irradiance: the beam from the sun's disc, measured facing the sun |
| **DHI** | diffuse horizontal irradiance: light scattered by the sky and clouds, on the horizontal. GHI = DNI · cos z + DHI |
| **POA** | plane-of-array irradiance: what reaches the tilted module (beam + sky diffuse + ground reflection) |
| **z, θ** | solar zenith angle (0° overhead, 90° on the horizon); angle of incidence between the sun and the module's normal |
| **kWp, `P_dc0`** | the DC rating at standard test conditions: 1000 W/m², 25 °C cell temperature |
| **γ** | the power temperature coefficient, about −0.3 to −0.45 %/K for crystalline silicon |
| **clearness index `kt`** | GHI divided by what would arrive on a horizontal surface without an atmosphere: 0 under heavy cloud, about 0.75 on a clear day |

## 1. Where is the sun?

[`sun::position`](https://docs.rs/renewables/latest/renewables/sun/fn.position.html)
implements the NREL Solar Position Algorithm (Reda and Andreas, 2004), accurate to
±0.0003° from the year −2000 to 6000. It needs ΔT, the difference between the uniform time
of the ephemeris and clock time (about 69 s in 2026), which `sun::delta_t` estimates with
Espenak and Meeus's 2006 polynomials, as pvlib does (75.4 s for 2026; the 6 s difference
moves the sun by under 0.03°).

Near the horizon the atmosphere bends light: the sun appears up to about 0.6° higher than
it geometrically is, and it rises a few minutes earlier. renewables feeds the **apparent**
(refracted) elevation to every model, as pvlib's `ModelChain` does; the pressure comes
from the site's altitude. A cheap Fourier-series position (Spencer, Cooper) is off by up to
0.4°, which moves a day's energy on an east or west roof by several percent.

## 2. Decomposition: GHI into beam and diffuse

The beam and the diffuse light reach a tilted plane differently, so a single GHI value must
be split. [`irradiance::erbs`](https://docs.rs/renewables/latest/renewables/irradiance/fn.erbs.html)
does it from the clearness index `kt = GHI / (E₀ · cos z)`, where `E₀` is the
extraterrestrial irradiance (1366.1 W/m² varied ±3.4 % over the year by the Earth's
orbit, Spencer 1971). Erbs, Klein and Duffie (1982) fitted the diffuse fraction to `kt`:

| `kt` | diffuse fraction DHI / GHI |
|---|---|
| ≤ 0.22 (overcast) | 1 − 0.09 kt |
| 0.22 to 0.80 | 0.9511 − 0.1604 kt + 4.388 kt² − 16.638 kt³ + 12.336 kt⁴ |
| > 0.80 (clear) | 0.165 |

Then `DNI = (GHI − DHI) / cos z`. Decomposition is the largest modelling error in the
chain: one number cannot tell a thin veil from broken clouds, and hourly DNI errors of
20 % or more are common. If you have measured or forecast DNI and DHI, give them
directly with `pv::Weather::from_components` and this step is skipped.

With a clear-sky GHI, [`irradiance::engerer2`](@/docs/irradiance-quality.md) does better:
besides `kt` it reads how far the sky is from clear, the zenith, the solar time and cloud
enhancement, with coefficients fitted for the data's averaging period (Bright and Engerer
2019). Give the weather its clear sky (`Weather::from_ghi(…).with_clear_sky(clear,
Resolution::Hourly)`) and the forecast grade splits with Engerer2; the settlement grade
stays with Erbs, which pvlib reproduces. `breakdown(…).decomposition` says which ran.
The clear sky should be the site's: Ineichen with the site's Linke turbidity, REST2, or the
weather provider's clear-sky field. Haurwitz ignores altitude and turbidity. Under a
clear, low winter sun Engerer2 finds more beam than Erbs, which overstates the diffuse
share there, so a south roof's clear January day comes out about 8 % higher.

## 3. Transposition: onto the module

The plane of array receives three parts:

- **beam**: `DNI · cos θ`, zero when the sun is behind the plane;
- **ground reflection**: `GHI · ρ · (1 − cos β) / 2`, with tilt β and albedo ρ (0.25 by
  default; 0.2 for grass, up to 0.8 for fresh snow);
- **sky diffuse**, which depends on how the sky's brightness is distributed.

The isotropic model assumes a uniformly bright sky: `DHI · (1 + cos β) / 2`. Real skies
are brighter around the sun. Hay and Davies (1980) send a share `A = DNI / E₀` of the
diffuse light along the beam (the circumsolar part) and treat the rest as isotropic;
HDKR (Reindl) adds the brighter band at the horizon. Perez et al. (1990) describe the sky
as a dome, a circumsolar disc and a horizon band whose weights depend on the sky's
clearness `ε` (eight bins from overcast to clear) and brightness `Δ = DHI · AM / E₀`,
with the airmass AM from Kasten and Young (1989). It is the most validated transposition
for tilted planes and what NREL's PVWatts uses.

Both grades use Perez; they differ in what they promise:

| Grade | Promise |
|---|---|
| `Settlement` | a fixed pvlib composition (Erbs + Perez + physical IAM) a counterparty can reproduce; frozen within a major version |
| `Forecast` | the most accurate set available for the input (Engerer2 when the weather carries a clear-sky GHI); may improve in a minor version |

Hay–Davies and HDKR stay available as plain functions.

`PlaneOfArray` reports the circumsolar part separately: a horizon hides it together with
the sun.

### Reflection at the glass

At steep angles of incidence the module's glass reflects part of the beam: about 5 % at
60°, all of it at 90°. The forecast grade multiplies the beam by the physical
incidence-angle modifier ([`pv::iam::physical`](https://docs.rs/renewables/latest/renewables/pv/iam/fn.physical.html),
Fresnel's equations with absorption in 2 mm of glass, n = 1.526), as pvlib's `ModelChain`
does; the diffuse light is left alone. The cells convert this **effective irradiance**;
the temperature model still sees the whole plane-of-array irradiance.

## 4. Cell temperature

Modules lose power as they warm. [`pv::temperature::faiman`](https://docs.rs/renewables/latest/renewables/pv/temperature/fn.faiman.html)
(Faiman 2008, IEC 61853-2) balances absorbed sunlight against heat carried off by the air
and the wind:

```text
T_cell = T_air + POA / (U₀ + U₁ · wind)      U₀ = 25 W/(m²·K), U₁ = 6.84 W·s/(m³·K)
```

At 1000 W/m², 25 °C and 1 m/s that is 56.4 °C. `ross` is the datasheet alternative with the
module's NOCT and no wind.

## 5. DC power and losses

PVWatts (Dobos 2014) scales the DC rating linearly with irradiance and corrects for
temperature:

```text
P_dc = POA / 1000 · P_dc0 · (1 + γ · (T_cell − 25))
```

The linear model slightly overestimates at low light; `pv::pvwatts_dc_marion` adds Marion's
correction as PVWatts version 8 does. Then the system losses multiply: soiling 2 %, shading
3 %, snow 0 %, mismatch 2 %, wiring 2 %, connections 0.5 %, light-induced degradation 1.5 %,
nameplate 1 %, age 0 %, availability 3 %, together 14.08 % (`pv::Losses::PVWATTS`). Set
each to what you know about your plant.

## 6. Inverter and export limit

The PVWatts inverter curve gives the efficiency as a function of the load `ζ = P_dc / P_dc0`:

```text
η = η_nom / 0.9637 · (−0.0162 ζ − 0.0059 / ζ + 0.9858)
```

It drops at part load and is clipped at the AC rating. A DC/AC ratio above 1 (a 10 kWp
roof on an 8 kW inverter) is normal: the clipped energy is small and the inverter is busy
more hours. Last, `System::with_export_limit` caps what reaches the grid, for example a
feed-in limit of 60 % of the rating.

Several arrays (an east and a west roof, a garage, a façade) each run steps 3 to 5 with
their own plane, rating, losses and coefficients; their DC power adds up at the one
inverter, as pvlib's `pvwatts_multi`. The inverter clips the sum, not each roof.

`pv::System::breakdown` returns every intermediate value, so a low number can be traced to
the step that caused it: a cloudy hour (step 2), a roof facing away from the sun (3), a hot
afternoon (4), or clipping (6).

## The horizon

Hills, trees and houses hide the low sun. A `pv::Horizon` holds the skyline's elevation at
evenly spaced azimuths (PVGIS exports 48 points, one per 7.5°), interpolated linearly.
While the sun's apparent elevation is at or below the skyline at its azimuth, the beam and
the circumsolar light are 0 on every array. The rest of the sky's diffuse light and the
ground reflection stay: the obstacles block a small part of the sky dome, which PVGIS
ignores too.

## Interval means

Most forecasts give the **mean** irradiance over an interval, not a value at an instant.
In daylight the sun at the interval's middle is a good stand-in. At sunrise and sunset it
is not: an hour whose middle is still dark would yield 0 W although the forecast reports
light. [`sun::position_during`](https://docs.rs/renewables/latest/renewables/sun/fn.position_during.html)
finds the sunrise or sunset inside the interval to one second, places the sun in the
middle of the sunlit minutes, and records their share `f`. The plant divides the mean
irradiance by `f` (the irradiance while the sun is up), runs the chain, and multiplies the
power by `f`: the interval's mean power. NREL's SAM treats sunrise and sunset hours the
same way. Against a one-minute simulation of clear days this keeps each day within 1 %.

## What the chain ignores

Diffuse light blocked by the horizon; spectral effects; snow cover; soiling beyond the
loss factor; bifacial gain; degradation over the years beyond the loss factor; mismatch
between arrays on one MPP tracker. For most rooftop forecasts the weather input dominates:
a 10 % error in forecast GHI is a 10 % error in power, larger than every modelling choice
above.

## Sources

- I. Reda, A. Andreas (2004), *Solar position algorithm for solar radiation applications*, Solar Energy 76(5).
- J. W. Spencer (1971), *Fourier series representation of the position of the sun*, Search 2(5).
- D. G. Erbs, S. A. Klein, J. A. Duffie (1982), *Estimation of the diffuse radiation fraction for hourly, daily and monthly-average global radiation*, Solar Energy 28(4).
- J. M. Bright, N. A. Engerer (2019), *Engerer2: Global re-parameterisation, update, and validation of an irradiance separation model at different temporal resolutions*, Journal of Renewable and Sustainable Energy 11(3).
- J. E. Hay, J. A. Davies (1980), *Calculation of the solar radiation incident on an inclined surface*.
- D. T. Reindl, W. A. Beckman, J. A. Duffie (1990), *Evaluation of hourly tilted surface radiation models*, Solar Energy 45(1).
- R. Perez, P. Ineichen, R. Seals, J. Michalsky, R. Stewart (1990), *Modeling daylight availability and irradiance components from direct and global irradiance*, Solar Energy 44(5).
- F. Kasten, A. T. Young (1989), *Revised optical air mass tables and approximation formula*, Applied Optics 28(22).
- W. De Soto, S. A. Klein, W. A. Beckman (2006), *Improvement and validation of a model for photovoltaic array performance*, Solar Energy 80(1).
- P. Ineichen, R. Perez (2002), *A new airmass independent formulation for the Linke turbidity coefficient*, Solar Energy 73(3).
- D. Faiman (2008), *Assessing the outdoor operating temperature of photovoltaic modules*, Progress in Photovoltaics 16(4).
- A. P. Dobos (2014), *PVWatts Version 5 Manual*, NREL/TP-6A20-62641.
- W. F. Holmgren, C. W. Hansen, M. A. Mikofski (2018), *pvlib python: a python package for modeling solar energy systems*, Journal of Open Source Software 3(29).
