+++
title = "renewables"
template = "index.html"

[[extra.faq]]
q = "How accurate is renewables compared with pvlib?"
a = "Every model is checked against its reference on 45,446 committed rows (pvlib 0.16.2, bsrn 0.2.1, pvanalytics 0.2.2, windpowerlib 0.2.2, OpenOA 3.3.1, RESKit 0.5.0): the sun position to 5e-11°, the plant chain to 3e-9 W, every quality and clear-sky flag exactly. CI regenerates the fixtures on every push: every flag identical, every number within 1e-12."

[[extra.faq]]
q = "How accurate is it compared with measurements?"
a = "At ten German weather stations over three years, the forecast grade's hourly irradiance on a roof, computed from measured GHI alone, is within 5.0 % RMSE facing south, 5.7 % facing east and 6.2 % facing west (Erbs, pvlib's usual choice: 5.4, 7.1 and 7.9 %). The weather forecast's own error comes on top."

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
q = "Does it model trackers and bifacial modules?"
a = "Yes. pv::Tracker is a single-axis tracker with backtracking, equal to pvlib's singleaxis to 1e-9°. Array::with_bifacial adds the light on the back of the modules from the rows' length, spacing, height and the ground's albedo, equal to pvlib's infinite_sheds. One plant can mix trackers and fixed roofs."

[[extra.faq]]
q = "What if I have no power curve for a wind turbine?"
a = "PowerCurve::synthetic builds a typical one from rated power and rotor diameter, both in Germany's Marktstammdatenregister. Against 34 published NREL curves its yearly energy at a mean wind of 7.5 m/s was off by 2.6 % on average and 5.3 % at worst. It is for forecasts over many turbines, never for settlement."

[[extra.faq]]
q = "Which decomposition model does it use?"
a = "DIRINT for forecasts and Erbs for settlement. DIRINT also reads the hours before and after, and had the lower error on east and west roofs at all ten German weather stations we tested. Erbs is the simplest to reproduce in pvlib, so the frozen settlement grade keeps it. Engerer2 and YANG4 (for one-minute data) are there as plain functions."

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
a = "About 1.2 microseconds per evaluation of a two-array plant, including the full NREL SPA sun position: a year of quarter hours in about 40 ms on a laptop (about 120 ms with interval-mean sun positions). A wind power curve reading takes about 3 nanoseconds."

[[extra.faq]]
q = "Is it a replacement for pvlib?"
a = "For the PV chain it covers, yes, with the same numbers. pvlib has many more models; renewables is the validated core for Rust services, embedded energy managers and WebAssembly, and a fast, typed package for Python services that need only this chain."

[[extra.faq]]
q = "Can I use it from Python?"
a = "Yes: pip install renewables. The same models over numpy arrays and pandas time indexes, typed, with the GIL released; results become data frames with .to_pandas(). One wheel per platform for CPython 3.11 and later, free-threaded builds included; its tests run against the same reference fixtures as the crate."
+++
