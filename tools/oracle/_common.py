"""Shared fixture writer for the oracle scripts.

Each fixture is a CSV whose first line is a comment naming the generator, the reference
library and version and the tolerance; values are written with repr() (shortest round
trip), so the Rust side parses them exactly. Inputs are deterministic grids: no randomness.
"""

import csv
import importlib.metadata
import io
import math
from pathlib import Path

FIXTURES = Path(__file__).resolve().parents[2] / "tests" / "fixtures"
PINNED = {"pvlib": "0.16.2", "windpowerlib": "0.2.2", "openoa": "3.3.1", "bsrn": "0.2.1", "pvanalytics": "0.2.2", "reskit": "0.5.0"}


def fmt(v):
    if isinstance(v, bool):
        return "1" if v else "0"
    if isinstance(v, int):
        return str(v)
    v = float(v)
    if math.isnan(v):
        return "NaN"
    if math.isinf(v):
        return "inf" if v > 0 else "-inf"
    return repr(v)


def write(name, generator, columns, rows, rel, abs_, library="pvlib", version=None):
    """Write tests/fixtures/<library>-<version>/<name>.csv; `version` for a library that is not installed."""
    version = version or importlib.metadata.version(library)
    assert version == PINNED[library], (library, version)
    reference = f"{library}-{version}"
    out_dir = FIXTURES / reference
    out_dir.mkdir(parents=True, exist_ok=True)
    out = io.StringIO()
    out.write(
        f"# generator=tools/oracle/{generator} reference={reference} "
        f"rel={fmt(rel)} abs={fmt(abs_)} rows={len(rows)}\n"
    )
    w = csv.writer(out, lineterminator="\n")
    w.writerow(columns)
    for r in rows:
        assert len(r) == len(columns)
        w.writerow([fmt(v) for v in r])
    (out_dir / f"{name}.csv").write_text(out.getvalue())
    print(f"{name}.csv: {len(rows)} rows")
