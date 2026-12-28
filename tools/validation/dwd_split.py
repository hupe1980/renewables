# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["renewables", "numpy", "pandas>=2.2"]
# [tool.uv]
# exclude-newer = "2026-12-28T00:00:00Z"
# [tool.uv.sources]
# renewables = { path = "../../python" }
# ///
"""Which split of GHI is best on measurements? Ten German stations, 2023 to 2025.

Downloads the ten-minute global and diffuse irradiance of the German weather service (DWD,
opendata.dwd.de, CC BY 4.0), splits the measured global irradiance with every model, and
compares the beam and the light on tilted roofs with the same from the measured diffuse
irradiance (transposed with Perez: the stations have no tilted sensors).

    uv run --reinstall-package renewables tools/validation/dwd_split.py             # the table; about 20 MB of downloads
    uv run --reinstall-package renewables tools/validation/dwd_split.py --extract   # rewrites tests/measured/*.csv

Archives are kept in the user's cache directory, read in memory and never unpacked.
"""

import argparse
import io
import os
import re
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import pandas as pd
import renewables as rn
from renewables import irradiance

URL = "https://opendata.dwd.de/climate_environment/CDC/observations_germany/climate/10_minutes/solar/historical/"
PERIOD = "20200101_20251231"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "renewables-validation"
MAX_DOWNLOAD = 20_000_000
MAX_MEMBER = 100_000_000
STATIONS = {  # id: (latitude, longitude, altitude, name)
    "00662": (52.2915, 10.4464, 81, "Braunschweig"),
    "01048": (51.1278, 13.7543, 228, "Dresden-Klotzsche"),
    "01975": (53.6332, 9.9881, 11, "Hamburg-Fuhlsbüttel"),
    "02290": (47.8009, 11.0108, 977, "Hohenpeißenberg"),
    "03631": (53.7123, 7.1519, 12, "Norderney"),
    "03668": (49.5030, 11.0549, 314, "Nürnberg"),
    "03987": (52.3812, 13.0622, 81, "Potsdam"),
    "04336": (49.2128, 7.1077, 319, "Saarbrücken-Ensheim"),
    "05100": (49.7479, 6.6583, 261, "Trier-Petrisberg"),
    "05705": (49.7704, 9.9576, 268, "Würzburg"),
}
ROOFS = {"S 35°": (35, 180), "E 30°": (30, 90), "W 30°": (30, 270)}
EXTRACT = ("03987", 2024)


def download(station):
    path = CACHE / f"10minutenwerte_SOLAR_{station}_{PERIOD}_hist.zip"
    if not path.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(URL + path.name, timeout=60) as r:
            data = r.read(MAX_DOWNLOAD + 1)
        if len(data) > MAX_DOWNLOAD:
            raise SystemExit(f"{path.name}: larger than {MAX_DOWNLOAD} bytes")
        partial = path.with_suffix(".part")
        partial.write_bytes(data)
        partial.replace(path)
    return path


def read_member(path):
    """The archive's one data file as text; refuses one that would unpack too large."""
    with zipfile.ZipFile(path) as z:
        members = [m for m in z.infolist() if re.fullmatch(r"produkt_zehn_min_sd_\d+_\d+_\d+\.txt", m.filename)]
        if len(members) != 1 or members[0].file_size > MAX_MEMBER:
            raise SystemExit(f"{path.name}: expected one data file of at most {MAX_MEMBER} bytes")
        with z.open(members[0]) as f:
            data = f.read(MAX_MEMBER + 1)
    if len(data) > MAX_MEMBER:
        raise SystemExit(f"{path.name}: unpacks to more than it declares")
    return data


def load(station, first, last):
    """Ten-minute means of global and diffuse irradiance, W/m², labelled by their end, UTC."""
    raw = pd.read_csv(io.BytesIO(read_member(download(station))), sep=";", skipinitialspace=True,
                      usecols=["MESS_DATUM", "DS_10", "GS_10"])
    t = pd.to_datetime(raw["MESS_DATUM"].astype(str), format="%Y%m%d%H%M", utc=True)
    d = pd.DataFrame({"ghi": raw["GS_10"].to_numpy(float), "dhi": raw["DS_10"].to_numpy(float)}, index=t)
    d = d.where(d >= 0) * 1e4 / 600  # −999 is missing; J/cm² in ten minutes → W/m²
    # (first, last]: the interval that ends at the first midnight belongs to the year before.
    return d[(d.index > pd.Timestamp(f"{first}-01-01", tz="UTC"))
             & (d.index <= pd.Timestamp(f"{last + 1}-01-01", tz="UTC"))]


def means(d, interval):
    """Means over complete intervals, labelled by their end."""
    groups = d.resample(interval, label="right", closed="right")
    return groups.mean().where(groups.count() == pd.Timedelta(interval) // pd.Timedelta("10min"))


def splits(ghi, sun, resolution):
    clear = irradiance.clear_sky_ineichen(sun, 3.0).ghi
    return {
        "Erbs": irradiance.erbs(ghi, sun),
        "Engerer2, Ineichen TL 3": irradiance.engerer2(ghi, clear, sun, resolution=resolution),
        "DIRINT, no neighbours": irradiance.dirint(ghi, sun, neighbours=False),
        "DIRINT": irradiance.dirint(ghi, sun),
    }


def usable(m, sun):
    """High enough sun, up all the time, and plausible measurements."""
    cos_z = np.cos(np.radians(sun.apparent_zenith_deg))
    with np.errstate(all="ignore"):
        ratio, beam = m["dhi"] / m["ghi"], (m["ghi"] - m["dhi"]) / cos_z
    ok = (sun.apparent_zenith_deg < 85) & (sun.sunlit_fraction > 0.999) & (m["ghi"] > 20) & m.notna().all(axis=1)
    return (ok & (ratio > 0.03) & (ratio < 1.05) & (beam < 1100)).to_numpy()


def errors(station, interval, resolution):
    lat, lon, alt, _ = STATIONS[station]
    m = means(load(station, 2023, 2025), interval)
    sun = rn.sun.position(rn.Site(lat, lon, alt), m.index, interval=interval)
    ok = usable(m, sun)
    ghi, dhi = m["ghi"].to_numpy(), m["dhi"].to_numpy()
    dni = np.maximum(ghi - dhi, 0) / np.cos(np.radians(sun.apparent_zenith_deg))
    truth = light(irradiance.Components(ghi, dni, dhi), sun)
    winter = np.isin(m.index.month, [11, 12, 1, 2])
    out = {}
    for name, c in splits(ghi, sun, resolution).items():
        got = light(c, sun)
        out[name] = [stat(got[k][ok], truth[k][ok]) for k in truth]
        out[name].append(stat(got["S 35°"][ok & winter], truth["S 35°"][ok & winter]))
    return out


def light(c, sun):
    roofs = {k: irradiance.transpose(c, sun, rn.Surface(*s)).total for k, s in ROOFS.items()}
    return {"beam": c.dni, **roofs}


def stat(got, want):
    d = got - want
    assert np.isfinite(d).all()
    return 100 * d.mean() / want.mean(), 100 * np.sqrt((d**2).mean()) / want.mean()


def table():
    for interval, resolution in (("10min", "10min"), ("30min", "30min"), ("1h", "1h")):
        by_station = list(map(lambda k: errors(k, interval, resolution), STATIONS))
        print(f"\n{interval}: bias / RMSE in % of the mean, average of {len(STATIONS)} stations")
        print(f"{'':25}" + "".join(f"{c:>14}" for c in ["beam", *ROOFS, "S, Nov–Feb"]))
        for name in by_station[0]:
            avg = np.mean([e[name] for e in by_station], axis=0)
            print(f"{name:25}" + "".join(f"{f'{b:+.1f}/{r:.1f}':>14}" for b, r in avg))
        rmse = {n: np.array([[r for _, r in e[n]] for e in by_station]) for n in by_station[0]}
        for name in ("DIRINT, no neighbours", "DIRINT"):
            ratio = rmse[name] / rmse["Erbs"]
            print(f"{name} / Erbs, best and worst station: "
                  + ", ".join(f"{a:.2f}–{b:.2f}" for a, b in zip(ratio.min(axis=0), ratio.max(axis=0))))


def extract():
    station, year = EXTRACT
    lat, lon, alt, name = STATIONS[station]
    m = means(load(station, year, year), "1h")
    sun = rn.sun.position(rn.Site(lat, lon, alt), m.index, interval="1h")
    m = m[sun.is_up & (sun.sunlit_fraction > 0)]
    path = Path(__file__).resolve().parents[2] / "tests" / "measured" / f"dwd-{station}-{year}.csv"
    lines = [
        f"# station={station} name={name} latitude={lat} longitude={lon} altitude_m={alt} year={year} rows={len(m)}",
        "# source=Deutscher Wetterdienst, 10-minute solar observations, opendata.dwd.de; hourly means by renewables; "
        "licence=CC BY 4.0",
        "hour_end_unix,ghi,dhi",
    ]
    lines += [f"{int(t.timestamp())},{g:.1f},{d:.1f}".replace("nan", "NaN")
              for t, g, d in zip(m.index, m["ghi"], m["dhi"])]
    path.write_text("\n".join(lines) + "\n")
    print(f"{path.name}: {len(m)} rows")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--extract", action="store_true", help="rewrite the committed measured year")
    args = parser.parse_args()
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(download, [EXTRACT[0]] if args.extract else STATIONS))
    extract() if args.extract else table()
