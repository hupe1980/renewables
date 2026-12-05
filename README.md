# renewables

What PV and wind plants can produce from the weather, and what they lose when they are
curtailed. Plain numeric models with no I/O and no dependencies, in Rust.

This first release holds one function, the PV cell temperature by the NOCT model:

```rust
use renewables::cell_temperature_noct;

// 25 °C ambient, 1,000 W/m² on the module, NOCT 45 °C.
assert_eq!(cell_temperature_noct(25.0, 1000.0, 45.0), 56.25);
```

Next: sun position, clear-sky and plane-of-array irradiance and PV power, checked against
pvlib-python; then wind power curves and the energy lost to curtailment. Feed-in
remuneration is out of scope.

Dual-licensed under MIT or Apache-2.0.
