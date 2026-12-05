"""The crate's reference fixtures (tests/fixtures), read for the Python tests."""

from __future__ import annotations

from pathlib import Path

import pandas as pd

FIXTURES = Path(__file__).resolve().parents[2] / "tests" / "fixtures"


def fixture(reference: str, name: str) -> tuple[pd.DataFrame, float, float]:
    """The rows and the fixture's own tolerances (relative, absolute)."""
    path = FIXTURES / reference / f"{name}.csv"
    with path.open() as f:
        header = dict(kv.split("=", 1) for kv in f.readline()[2:].split() if "=" in kv)
    return pd.read_csv(path, comment="#"), float(header["rel"]), float(header["abs"])
