# renewables: the same commands as every sibling repository.
# CI sets this for every job; a local gate that allows warnings cannot reproduce CI.
export RUSTFLAGS := "-D warnings"

default: ci

# Everything CI gates on, runnable locally.
ci: test lint no-std panic-free deny python

# Report the tools this repository needs, and how to install what is missing.
doctor:
    #!/usr/bin/env bash
    set -uo pipefail
    missing=0
    need() { if command -v "$1" >/dev/null 2>&1; then echo "ok        $1"; else echo "MISSING   $1  →  $2"; missing=1; fi; }
    want() { if command -v "$1" >/dev/null 2>&1; then echo "ok        $1 (optional)"; else echo "optional  $1  →  $2  ($3)"; fi; }
    need cargo "https://rustup.rs"
    need just "cargo install just"
    need cargo-deny "cargo install cargo-deny --locked"
    for t in thumbv7em-none-eabihf wasm32-unknown-unknown; do
        if rustup target list --installed 2>/dev/null | grep -qx "$t"; then echo "ok        target $t"; else echo "MISSING   target $t  →  rustup target add $t"; missing=1; fi
    done
    if rustup toolchain list 2>/dev/null | grep -q '^1.85'; then echo "ok        toolchain 1.85 (MSRV)"; else echo "MISSING   toolchain 1.85  →  rustup toolchain install 1.85.0 --profile minimal"; missing=1; fi
    need uv "https://docs.astral.sh/uv/"
    want zola "https://www.getzola.org" "only to build the site"
    want cargo-mutants "cargo install cargo-mutants --locked" "mutation testing before 1.0"
    exit $missing

test:
    cargo test --all-features
    cargo test --no-default-features --features libm
    cargo test --test ems_migration -- --ignored
    tools/site-doctest.sh

lint:
    cargo fmt --all -- --check
    cargo clippy --all-targets --all-features
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
    just workflows

fmt:
    cargo fmt --all

deny:
    cargo deny check

# The Python package: build, lint, type-check, test against the fixtures.
python:
    tools/python-check.sh

# The default build has no dependencies; no_std builds for a Cortex-M and for wasm.
no-std:
    #!/usr/bin/env bash
    set -euo pipefail
    test "$(cargo tree -e normal --depth 1 --prefix none | sort -u | wc -l | tr -d ' ')" = 1 || { echo "the default build has dependencies"; cargo tree -e normal --depth 1; exit 1; }
    cargo build --lib --no-default-features --features libm --target thumbv7em-none-eabihf
    cargo build --lib --target wasm32-unknown-unknown
    if cargo build --lib --no-default-features 2>/tmp/renewables-nofeat.log; then echo "built with neither std nor libm"; exit 1; fi
    grep -q "enable the \`std\` feature" /tmp/renewables-nofeat.log
    # MSRV 1.85 for the default build, libm and jiff; `time` follows time's own MSRV (1.88).
    cargo +1.85.0 build --lib --features libm,jiff

# A release build for a Cortex-M contains no panic machinery.
panic-free:
    #!/usr/bin/env bash
    set -euo pipefail
    rm -f target/thumbv7em-none-eabihf/release/librenewables.rlib
    cargo build --release --lib --no-default-features --features libm --target thumbv7em-none-eabihf
    lib=target/thumbv7em-none-eabihf/release/librenewables.rlib
    if nm "$lib" 2>/dev/null | grep -iE 'panicking|panic_fmt|panic_bounds'; then
        echo "a panic path is reachable from the library"; exit 1
    fi
    echo "no panic symbols"

# Workflows: actions pinned to a full SHA, read-only by default, no pull_request_target.
workflows:
    #!/usr/bin/env bash
    set -euo pipefail
    bad=0
    for f in .github/workflows/*.yml; do
        if grep -nE '^\s*-?\s*uses:\s' "$f" | grep -vE 'uses:\s+\./|@[0-9a-f]{40}(\s|$)'; then echo "$f: action not pinned to a full commit SHA"; bad=1; fi
        if grep -nE '^\s*(-\s*)?pull_request_target\s*:?\s*$|^on:.*pull_request_target' "$f"; then echo "$f: pull_request_target is not allowed"; bad=1; fi
        if ! grep -qE '^permissions:' "$f"; then echo "$f: no top-level permissions block"; bad=1; fi
    done
    exit $bad

# Regenerate the reference fixtures and the SPA tables (needs uv), and check they are unchanged.
oracle:
    for s in spa_tables dirint solar_position irradiance pv system tracking p2 wind synthetic_curve separation_qc measured_data; do uv run -q tools/oracle/$s.py; done
    git diff --exit-code -- src/sun/spa_tables.rs src/dirint_table.rs src/synthetic_curve_table.rs
    python3 tools/oracle/unchanged.py

# The splits of GHI against ten measured German stations, and the synthetic wind curves against
# published ones (downloads about 17 MB once). uv would otherwise reuse an older build.
validate:
    uv run -q --reinstall-package renewables tools/validation/dwd_split.py
    uv run -q tools/validation/synthetic_curves.py

# The migration report for ems-forecast.
migration:
    cargo test --test ems_migration -- --ignored --nocapture report

# Timing: a year of quarter hours.
bench:
    cargo test --release --test behaviour -- --ignored --nocapture

docs:
    cargo doc --no-deps --all-features --open

site:
    zola --root site serve
