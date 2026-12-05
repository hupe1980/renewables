# AGENTS.md

Guidance for coding agents (and people) working in this repository.

## What this is

`renewables`: PV and wind power from weather and plant data, as plain functions checked
against pvlib-python (PV), bsrn (Engerer2, quality control), pvanalytics (performance
ratio, variability), windpowerlib and OpenOA (wind). A numeric library: no I/O, no
clock, no allocation, `no_std` with `libm`, no dependencies by default. Lost-energy claims
(BilAReM), including the certified-curve `P_theo`, are the `bilarem` crate's: renewables
supplies `G_i` (settlement grade) and the hub-height wind speed; `tests/handover.rs`
compiles the handover.

## Commands

| Command | What it does |
|---|---|
| `just doctor` | lists missing tools with the command that installs them |
| `just test` | all tests with std and with libm, the ems migration check, every site example |
| `just python` | the Python package: build, ruff, mypy --strict, stubtest, pytest, the Python examples |
| `just lint` | fmt, clippy, rustdoc with warnings denied, the workflow policy |
| `just ci` | everything CI gates on |
| `just oracle` | regenerates the reference fixtures and SPA tables (needs `uv`) and checks them: flags, counts and headers identical, floats within 1e-12 |
| `just migration` | prints the ems-forecast migration table |
| `just bench` | times a year of quarter hours in release mode |
| `just site` | serves the docs site (needs `zola`) |

## Rules

- **Every model has a reference oracle**: pvlib 0.16.1 for PV and clear-sky detection,
  bsrn 0.2.1 for Engerer2, solar time and quality control, pvanalytics 0.2.2 for the
  performance ratio and variability index, windpowerlib 0.2.2 or OpenOA 3.2 for wind. A script must
  not share a name with the package it imports (`bsrn.py` shadows `bsrn`). Add the call to a `tools/oracle/*.py` script (PEP 723, pinned
  versions, `exclude-newer` pinned), run `just oracle`, commit the CSV, add the fixture's
  reference, ceiling and row count to `EXPECTED` in `tests/oracle.rs`. A model without a
  fixture is not claimed.
- **Port the reference's arithmetic, not its API.** Same guards and clamps, same order of
  operations, NaN-propagating clamps from `src/math.rs` (`maximum`, `minimum`, `clip`),
  never `f64::max`/`min` on a value that may be NaN.
- **Night policy.** Apparent elevation ≤ 0 → every irradiance and power is exactly 0.
  NaN in → NaN out. Physics functions never panic and never return `Result`; only
  constructors validate, and their `Error` names the value and the range.
- **No panics in `src/`.** `unwrap`, `expect`, indexing and `panic!` are denied by
  Cargo.toml lints; `just panic-free` checks the Cortex-M release build has no panic
  symbols.
- **Units in names** (`_w`, `_w_m2`, `_c`, `_deg`, `_m_s`); azimuth from north,
  clockwise; generation positive.
- **Settlement values are frozen** within a major version: `tests/behaviour.rs`
  `GOLDEN` fails on any change; a change needs a CHANGELOG entry and a major bump.
- **Licences.** pvlib is BSD-3 and may be read and cited. Never copy code from GPL/AGPL
  sources (Open-Meteo, solaR2, open-MaStR); reading them for ideas is fine.
- **Python** wraps the crate and adds no model: arrays in, arrays out, `.to_pandas()`.
  A new public model gets its Python function, stub, docstring and a fixture test in
  `python/tests`. The crate and the package share the version in `[workspace.package]`.
- **CI** runs only this crate's own checks; actions are pinned to full commit SHAs.
  Releases go only through `release.yml` on a `v*` tag (trusted publishing, environments
  `crates-io` and `pypi`).

## Layout

```
src/math.rs          std/libm seam and NaN-propagating clamps
src/time.rs          UtcTime
src/site.rs          Site, Surface
src/sun/             SPA port (spa.rs), generated tables (spa_tables.rs), position, ΔT, incidence
src/atmosphere.rs    pressure, Kasten–Young airmass, IEC air density, temperature and pressure at hub height
src/irradiance.rs    extraterrestrial, Haurwitz, Ineichen, Erbs, Engerer2, transpositions (Perez included)
src/quality.rs       BSRN limits, closure and diffuse ratio, clear-sky detection, variability index
src/pv/              temperature (Faiman, Ross, SAPM), iam, horizon, PVWatts, System/Array/Inverter/Weather/Grade/Breakdown, performance ratio
src/wind.rs          PowerCurve (published and density-corrected), Averaging, Profile, speed_at_height, normalise_wind_speed
tests/oracle.rs      every model against tests/fixtures/<library>-<version>/*.csv
tests/properties.rs  no panics, bounded output (proptest)
tests/behaviour.rs   spec scenarios, NaN/night policy, refusals, golden values, ems expectations
tests/interval.rs    interval means against one-minute sub-sampling
tests/ems_migration.rs  ems-forecast's former model, the attribution ladder
python/              the Python package (maturin, abi3): src/lib.rs the native module, renewables/ the typed API, tests/ against tests/fixtures
tools/oracle/        uv scripts that write the fixtures
tools/site-doctest.sh  runs every Rust example on the site
tools/python-*       `just python`, the Python examples, the sdist rebuild check
site/                Zola landing page and docs (published by .github/workflows/site.yml)
```
