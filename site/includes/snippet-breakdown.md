```rust
let b = plant.breakdown(sun::position_during(site, from, to), w, pv::Grade::Forecast);
let [east, west] = b.arrays;
// east.poa (beam, circumsolar, sky, ground), east.iam, east.effective_w_m2,
// east.cell_temperature_c, east.dc_w, east.dc_after_losses_w, … the same for west
// b.sun, b.components (GHI, DNI, DHI), b.horizon_hides_sun,
// b.dc_w (into the inverter), b.inverter_efficiency, b.clipped_w,
// b.ac_inverter_w, b.curtailed_w (export limit), b.ac_w == p
```
