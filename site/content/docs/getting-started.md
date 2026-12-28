+++
title = "Getting started"
description = "Compute the AC power of a PV roof in Rust: add renewables, model the plant, read the breakdown and run an hourly forecast."
weight = 10
+++

```sh
cargo add renewables
```

The default build has no dependencies. For a microcontroller, take float math from
`libm` instead of the standard library:

```toml
renewables = { version = "0.5", default-features = false, features = ["libm"] }
```

## A roof

A plant is one or more arrays (each a plane with its DC rating) behind one inverter,
optionally with an export limit and a horizon. Arrays can also stand on
[trackers or be bifacial](@/docs/trackers.md). The physics never fails; only the
constructors do, and their error names the value and the allowed range.

```rust,hide_lines=11 12
use renewables::{Site, Surface, UtcTime, pv, sun};

let site = Site::new(52.52, 13.40, 34.0)?;                   // latitude °, longitude °, altitude m
let roof = pv::Array::new(Surface::new(35.0, 180.0)?, 10_000.0)? // tilt °, azimuth ° from north; W DC
    .with_gamma_pdc(-0.0035)?;                               // datasheet: −0.35 %/K
let plant = pv::System::new([roof], pv::Inverter::pvwatts(8_000.0, 0.96)?)
    .with_export_limit(6_000.0)?;                            // feed-in limit: 60 % of 10 kWp

let t = UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?;
let p = plant.ac_power(sun::position(site, t), pv::Weather::from_ghi(850.0, 24.0, 2.0), pv::Grade::Forecast);
# assert!(p > 0.0 && p <= 6_000.0);
# Ok::<(), renewables::Error>(())
```

`Grade` is required. `Settlement` (Erbs, Perez, the physical IAM) is frozen within a major
version, so a counterparty can reproduce it with pvlib; `Forecast` splits GHI with DIRINT, which
[measured best](@/docs/accuracy.md), and may improve in a minor version.

For a Redispatch lost-energy claim, hand the settlement grade's module-plane irradiance
(`poa.total()`, divided by 1,000 for kW/m²) to [bilarem](https://docs.rs/bilarem).

## East and west, a horizon

```rust,hide_lines=1 2 3 4 11 12
# use renewables::{Site, Surface, UtcTime, pv, sun};
# let sun = sun::position(Site::new(52.52, 13.40, 34.0)?, UtcTime::from_ymd_hms(2026, 6, 21, 7, 0, 0)?);
# let weather = pv::Weather::from_ghi(500.0, 18.0, 2.0);
# let pvgis_horizon_48_points = [3.0; 48];
let east = pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?;
let west = pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?;
let plant = pv::System::new([east, west], pv::Inverter::pvwatts(8_000.0, 0.96)?)
    .with_horizon(pv::Horizon::new(&pvgis_horizon_48_points)?);
let b = plant.breakdown(sun, weather, pv::Grade::Forecast);
let [e, w] = b.arrays; // each array's irradiance, temperature and DC
# assert!(e.dc_w > w.dc_w);
# Ok::<(), renewables::Error>(())
```

The arrays share the inverter: their DC adds up before it clips. The horizon removes the
direct sun while it is behind hills, trees or houses (`b.horizon_hides_sun`).

## A plant from a configuration file

When the number of planes is known only at run time, give a capacity and a slice: one
type for 1 to `N` arrays, no allocation.

```rust,hide_lines=1 2 3 4 5 9 10
# use renewables::{Site, Surface, UtcTime, pv, sun};
# let sun = sun::position(Site::new(52.52, 13.40, 34.0)?, UtcTime::from_ymd_hms(2026, 6, 21, 7, 0, 0)?);
# let weather = pv::Weather::from_ghi(500.0, 18.0, 2.0);
# let inverter = pv::Inverter::pvwatts(8_000.0, 0.96)?;
# let planes_from_config = vec![pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?, pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?];
let plant = pv::System::<4>::from_slice(&planes_from_config, inverter)?; // 1 to 4, else an Error
let b = plant.breakdown(sun, weather, pv::Grade::Forecast);
let used = &b.arrays[..plant.arrays().len()]; // the rest are ArrayBreakdown::UNUSED
# assert_eq!(used.len(), 2);
# Ok::<(), renewables::Error>(())
```

If the site itself is invalid, `sun::SunPosition::NIGHT` stands for a sun that is nowhere:
every irradiance and power is 0.

## Why is my forecast low?

`breakdown` returns every intermediate value: the sun, the irradiance components, the
plane-of-array beam, sky and ground parts, the cell temperature, DC before and after
losses, the inverter efficiency, what the inverter clipped, what the export limit
curtailed, and the AC power. [How it works](@/docs/how-it-works.md) explains each step.

```rust,hide_lines=1 2 3 4 8
# use renewables::{Site, Surface, UtcTime, pv, sun};
# let site = Site::new(52.52, 13.40, 34.0)?;
# let t = UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?;
# let plant = pv::System::new([pv::Array::new(Surface::new(35.0, 180.0)?, 10_000.0)?], pv::Inverter::pvwatts(8_000.0, 0.96)?);
let b = plant.breakdown(sun::position(site, t), pv::Weather::from_ghi(850.0, 24.0, 2.0), pv::Grade::Forecast);
let [roof] = b.arrays;
println!("POA {:.0} W/m², cell {:.1} °C, clipped {:.0} W", roof.poa.total(), roof.cell_temperature_c, b.clipped_w);
# Ok::<(), renewables::Error>(())
```

## A series

There is no series type: you own the loop and the storage. Forecast values are usually
means over an interval: ask for the sun **during** the interval.

```rust,hide_lines=1 2 3 4 11 12
# use renewables::{Site, Surface, UtcTime, pv, sun};
# let site = Site::new(52.52, 13.40, 34.0)?;
# let plant = pv::System::new([pv::Array::new(Surface::new(35.0, 180.0)?, 10_000.0)?], pv::Inverter::pvwatts(8_000.0, 0.96)?);
# let ghi_hourly = [0.0, 0.0, 0.0, 5.0, 60.0, 180.0, 320.0, 450.0, 560.0, 640.0, 690.0, 700.0];
let start = UtcTime::from_ymd_hms(2026, 6, 21, 0, 0, 0)?.unix_seconds();
let day: Vec<f64> = ghi_hourly.iter().enumerate().map(|(h, &ghi)| {
    let from = UtcTime::from_unix(start + 3600 * h as i64);
    let to = UtcTime::from_unix(start + 3600 * (h as i64 + 1));
    plant.ac_power(sun::position_during(site, from, to), pv::Weather::from_ghi(ghi, 20.0, 2.0), pv::Grade::Forecast)
}).collect(); // mean W per hour = Wh per hour
# assert_eq!(day[0], 0.0);
# Ok::<(), renewables::Error>(())
```

One evaluation of a two-array plant, sun position included, takes about 1.2 µs (3.3 µs with
the interval sun): a year of quarter hours in 40 to 120 ms.

## Each step alone

Every step of the chain is a plain function you can call with your own data:
`sun::position`, `irradiance::erbs` (or `engerer2`), `irradiance::hay_davies` (or `isotropic`, `hdkr`),
`irradiance::perez`, `irradiance::clear_sky_ineichen`, `atmosphere::airmass_relative`,
`pv::iam::physical` (or `martin_ruiz`), `pv::temperature::faiman` (or `ross`),
`pv::pvwatts_dc`, `pv::pvwatts_losses`, `pv::pvwatts_inverter`. Measured DNI and DHI skip the decomposition:
`pv::Weather::from_components`; check them first with `quality::check`
([Engerer2 and quality control](@/docs/irradiance-quality.md)).
