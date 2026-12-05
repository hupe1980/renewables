"""Quality control of measured irradiance, clear-sky detection, variability."""

from __future__ import annotations

import enum
from dataclasses import dataclass
from typing import TYPE_CHECKING, Literal

import numpy as np
import numpy.typing as npt

from . import _native
from ._arrays import BoolArray, TimeArray, floats, frame, out_bool
from .irradiance import Resolution
from .sun import SolarPosition

if TYPE_CHECKING:
    import pandas as pd

__all__ = ["ClearSky", "Level", "Report", "check", "detect_clear_sky", "variability_index"]


class Level(enum.IntEnum):
    """A BSRN limit test's verdict (Long and Shi 2008), from best to worst."""

    PLAUSIBLE = 0
    EXTREMELY_RARE = 1
    PHYSICALLY_IMPOSSIBLE = 2
    MISSING = 3


@dataclass(frozen=True, slots=True)
class Report:
    """Per sample: each component's `Level` (int8 codes) and the two comparisons."""

    ghi: npt.NDArray[np.int8]
    dni: npt.NDArray[np.int8]
    dhi: npt.NDArray[np.int8]
    closure: BoolArray
    diffuse_ratio: BoolArray
    times: TimeArray | None = None

    @property
    def passes(self) -> BoolArray:
        """Every test passed: all plausible, closure and diffuse ratio hold."""
        plausible: BoolArray = (self.ghi == 0) & (self.dni == 0) & (self.dhi == 0)
        return plausible & self.closure & self.diffuse_ratio

    def to_pandas(self) -> pd.DataFrame:
        import pandas as pd

        levels = pd.CategoricalDtype([level.name.lower() for level in Level])
        columns: dict[str, object] = {
            n: pd.Categorical.from_codes(getattr(self, n), dtype=levels)
            for n in ("ghi", "dni", "dhi")
        }
        return frame(
            {
                **columns,
                "closure": self.closure,
                "diffuse_ratio": self.diffuse_ratio,
                "passes": self.passes,
            },
            self.times,
        )


def check(ghi: npt.ArrayLike, dni: npt.ArrayLike, dhi: npt.ArrayLike, sun: SolarPosition) -> Report:
    """BSRN physically-possible and extremely-rare limits, closure and diffuse ratio
    (bsrn's quality control, flag for flag)."""
    n = len(sun)
    cols = _native.quality_check(
        floats(ghi, "ghi", n), floats(dni, "dni", n), floats(dhi, "dhi", n), sun._native
    )
    g, d, h, closure, ratio = cols
    level = [np.frombuffer(c, dtype=np.int8) for c in (g, d, h)]
    return Report(level[0], level[1], level[2], out_bool(closure), out_bool(ratio), sun.times)


@dataclass(frozen=True, slots=True)
class ClearSky:
    """The clear samples, and how the clear-sky curve was scaled to find them."""

    clear: BoolArray
    alpha: float
    iterations: int
    converged: bool


def detect_clear_sky(
    measured: npt.ArrayLike,
    clear_sky: npt.ArrayLike,
    *,
    resolution: Resolution = "1min",
    limits: Literal["reno_hansen", "jordan_hansen"] = "reno_hansen",
) -> ClearSky:
    """Clear samples of a regular GHI series (pvlib's `detect_clearsky`, flag for flag).

    `limits='jordan_hansen'` scales the limits for 5- to 30-minute data.
    """
    m, c = floats(measured, "measured"), floats(clear_sky, "clear_sky")
    mask, alpha, iterations, converged = _native.detect_clear_sky(m, c, resolution, limits)
    return ClearSky(out_bool(mask), alpha, iterations, converged)


def variability_index(
    ghi: npt.ArrayLike, ghi_clear: npt.ArrayLike, *, resolution: Resolution = "1min"
) -> float:
    """Stein's variability index: 1 under a clear sky, above 10 for broken clouds."""
    return _native.variability_index(floats(ghi, "ghi"), floats(ghi_clear, "ghi_clear"), resolution)
