```rust
use renewables::{Site, Surface, UtcTime, pv, sun};

let site = Site::new(52.52, 13.40, 34.0)?;
let plant = pv::System::new(
    [pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?,   // east
     pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?], // west
    pv::Inverter::pvwatts(8_000.0, 0.96)?,
);
// Open-Meteo: GHI averaged over 07:00–08:00 UTC
let (from, to) = (UtcTime::from_ymd_hms(2026, 6, 21, 7, 0, 0)?, UtcTime::from_ymd_hms(2026, 6, 21, 8, 0, 0)?);
let w = pv::Weather::from_ghi(420.0, 17.0, 2.0);
let p = plant.ac_power(sun::position_during(site, from, to), w, pv::Grade::Forecast);
```
