+++
title = "renewables"
template = "index.html"

[[extra.faq]]
q = "How accurate is renewables compared with pvlib?"
a = "Every model is checked against its reference on 41,617 committed rows (pvlib 0.16.1, bsrn 0.2.1, pvanalytics 0.2.2, windpowerlib 0.2.2, OpenOA 3.2): the sun position to 5e-11°, the plant chain to 3e-9 W, every quality and clear-sky flag exactly. CI regenerates the fixtures on every push: every flag identical, every number within 1e-12."

[[extra.faq]]
q = "Does it run on a microcontroller?"
a = "Yes. With default-features = false and the libm feature it is no_std, allocates nothing and contains no panic path; it builds for thumbv7em-none-eabihf and wasm32."

[[extra.faq]]
q = "Where does the weather come from?"
a = "From you. renewables does no I/O: pass GHI, air temperature and wind from any forecast service, satellite product or pyranometer, or DNI and DHI if you have them. The weather guide maps Open-Meteo and DWD ICON fields to the inputs."

[[extra.faq]]
q = "Does it handle east-west roofs and hourly forecasts?"
a = "Yes. A pv::System takes several arrays behind one inverter, an optional horizon profile and an export limit; System::from_slice builds it from a list read at run time (1 to N planes, one type). For forecast values that are means over an interval, sun::position_during places the sun in the sunlit part of the interval, so the sunrise and sunset hours are not lost; a clear day's energy stays within 1 % of a one-minute simulation."

[[extra.faq]]
q = "Which decomposition model does it use?"
a = "Erbs when all you have is GHI, as pvlib does. With a clear-sky GHI, Engerer2 (Bright and Engerer 2019, one-minute to hourly coefficients) splits better: Weather::from_ghi(..).with_clear_sky(clear, resolution) makes the forecast grade use it, with the site's clear sky (Ineichen with a Linke turbidity, REST2 or the provider's), not Haurwitz; the settlement grade stays with Erbs. On one-minute data, yang4 splits better still, and clear_sky_rest2 gives the clear sky from aerosols and water vapour instead of one turbidity number."

[[extra.faq]]
q = "Can it check measured irradiance?"
a = "Yes. quality::check runs the BSRN tests of Long and Shi (2008) on measured GHI, DNI and DHI: physically possible and extremely rare limits for the sun's height, the closure of the three, and the diffuse ratio. Every flag equals the bsrn package's. Use it before a measurement settles a claim or trains a model."

[[extra.faq]]
q = "Can it calibrate a plant from its measurements?"
a = "It finds the samples taken under a clear sky, flag for flag as pvlib's detect_clearsky: a year of one-minute data in about 35 ms without allocating. System::fit turns them into the roof's real tilt, azimuth and kWp, to 0.1° on pvanalytics' test plants. pv::performance_ratio gives the IEC 61724-1 ratio, performance_ratio_corrected NREL's weather-corrected one."

[[extra.faq]]
q = "Does it do wind?"
a = "Yes. wind::PowerCurve reads a published curve with an explicit cut-in and cut-out and quarter-hour means, for forecasts and plausibility checks; the settlement P_theo of a Redispatch claim is bilarem's, fed with renewables' hub-height wind. For forecasts, speed_at_height takes a weather model's wind to the hub, atmosphere gives the hub's air density, and power_at_density reads the curve at it."

[[extra.faq]]
q = "How fast is it?"
a = "About 1.4 microseconds per evaluation of a two-array plant, including the full NREL SPA sun position: a year of quarter hours in about 50 ms on a laptop (about 110 ms with interval-mean sun positions). A wind power curve reading takes about 3 nanoseconds."

[[extra.faq]]
q = "Is it a replacement for pvlib?"
a = "For the PV chain it covers, yes, with the same numbers. pvlib has many more models; renewables is the validated core for Rust services, embedded energy managers and WebAssembly, and a fast, typed package for Python services that need only this chain."

[[extra.faq]]
q = "Can I use it from Python?"
a = "Yes: pip install renewables. The same models over numpy arrays and pandas time indexes, typed, with the GIL released; results become data frames with .to_pandas(). One wheel per platform for CPython 3.11 and later, free-threaded builds included; its tests run against the same reference fixtures as the crate."
+++
