# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["renewables", "numpy", "pandas>=2.2"]
# [tool.uv]
# exclude-newer = "2026-12-28T00:00:00Z"
# [tool.uv.sources]
# renewables = { path = "../../python" }
# ///
"""How far is a synthetic wind power curve from a published one? The curves of NREL's
turbine-models (BSD-3), which the model was not fitted to.

For each turbine: the energy of a year with Rayleigh-distributed wind, from the curve built from
rated power and rotor diameter, against the energy from the published curve.

    uv run --reinstall-package renewables tools/validation/synthetic_curves.py    # the table; a small download, kept

The archive is kept in the user's cache directory, read in memory and never unpacked or run.
"""

import csv
import io
import os
import re
import tarfile
import urllib.request
from pathlib import Path

import numpy as np
from renewables import wind

COMMIT = "e9e4ccc6a87f50c0c65d236154a2897e752c47c9"
URL = f"https://codeload.github.com/NREL/turbine-models/tar.gz/{COMMIT}"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "renewables-validation"
MAX_DOWNLOAD = 50_000_000
MAX_MEMBER = 1_000_000
NAME = re.compile(r"/data/(?:Onshore|Offshore)/[^/]*_([\d.]+)(MW|kW)_([\d.]+)\.csv$")
MEAN_WINDS = (6.0, 7.5, 9.0)


def archive():
    path = CACHE / f"turbine-models-{COMMIT}.tar.gz"
    if not path.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(URL, timeout=60) as r:  # noqa: S310 (https, pinned)
            data = r.read(MAX_DOWNLOAD + 1)
        if len(data) > MAX_DOWNLOAD:
            raise SystemExit(f"{URL}: larger than {MAX_DOWNLOAD} bytes")
        partial = path.with_suffix(".part")
        partial.write_bytes(data)
        partial.replace(path)
    return path.read_bytes()


def published():
    """(name, rated W, rotor m, speeds, share of the rated power) of every curve."""
    with tarfile.open(fileobj=io.BytesIO(archive()), mode="r:gz") as tar:
        for member in tar:
            found = NAME.search(member.name)
            if not found or not member.isfile() or member.size > MAX_MEMBER:
                continue
            rows = list(csv.DictReader(io.StringIO(tar.extractfile(member).read().decode("utf-8-sig"))))
            speed = next(c for c in rows[0] if "speed" in c.lower())
            power = next(c for c in rows[0] if c.lower().startswith("power"))
            points = np.array([(float(r[speed]), float(r[power])) for r in rows if r[speed] and r[power]])
            rated = float(found[1]) * (1e6 if found[2] == "MW" else 1e3)
            yield Path(member.name).stem, rated, float(found[3]), points[:, 0], points[:, 1] / points[:, 1].max()


def main():
    v = np.arange(0.05, 40, 0.1)
    errors = []
    for name, rated, rotor, speeds, share in sorted(published()):
        curve = wind.PowerCurve.synthetic(rated, rotor, cut_out_m_s=speeds[share > 0].max())
        synthetic = curve.power(v) / rated
        maker = np.interp(v, speeds, share, left=0, right=0)
        row = []
        for mean in MEAN_WINDS:
            weight = v * np.exp(-np.pi / 4 * (v / mean) ** 2)
            row.append(100 * ((synthetic * weight).sum() / (maker * weight).sum() - 1))
        errors.append(row)
        print(f"{name:45}" + "".join(f"{e:8.1f}" for e in row))
    e = np.array(errors)
    print(f"\n{len(e)} turbines, energy of a year in %, mean wind in m/s")
    print(f"{'':12}" + "".join(f"{m:8}" for m in MEAN_WINDS))
    for label, values in [("bias", e.mean(0)), ("mean error", abs(e).mean(0)), ("worst", abs(e).max(0))]:
        print(f"{label:12}" + "".join(f"{x:8.1f}" for x in values))


if __name__ == "__main__":
    main()
