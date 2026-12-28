"""PV plants: arrays on roofs, racks and trackers behind one inverter, bifacial rows, cell
temperature, IAM, PVWatts, the fit to a meter, the performance ratio."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import TYPE_CHECKING, Literal, TypeAlias

import numpy.typing as npt

from . import _native
from ._arrays import FloatArray, TimeArray, elementwise, floats, frame, out
from ._native import Array, Fit, Horizon, Inverter, Losses, Rows, Surface, Tracker
from .irradiance import Components, PlaneOfArray
from .sun import SolarPosition

if TYPE_CHECKING:
    import pandas as pd

__all__ = [
    "MAX_ARRAYS",
    "Array",
    "Breakdown",
    "Fit",
    "Grade",
    "Horizon",
    "Inverter",
    "Losses",
    "Rows",
    "Sheds",
    "System",
    "Tracker",
    "Tracking",
    "faiman",
    "iam_martin_ruiz",
    "iam_physical",
    "infinite_sheds",
    "performance_ratio",
    "performance_ratio_corrected",
    "pvwatts_dc",
    "pvwatts_dc_marion",
    "pvwatts_inverter",
    "ross",
    "sapm",
    "track",
    "weighted_cell_temperature",
]

MAX_ARRAYS: int = _native.MAX_ARRAYS
"""Arrays one `System` takes."""

Optional: TypeAlias = FloatArray | None

Grade: TypeAlias = Literal["forecast", "settlement"]
"""`settlement`: reproducible with pvlib, frozen within a major version (Erbs and Perez).
`forecast`: DIRINT in place of Erbs, the split measurements favour; may improve in a minor
version."""


@dataclass(frozen=True, slots=True)
class Breakdown:
    """Every intermediate value per sample, so a low forecast can be traced to its cause.

    `columns` holds the components (`ghi`, `dni`, `dhi`), per array `i` its plane
    (`surface_tilt_i`, `surface_azimuth_i`), the irradiance on it (`poa_beam_i`, …,
    `poa_total_i`), `iam_i`, what the back adds (`back_w_m2_i`), `effective_w_m2_i`,
    `cell_temperature_c_i`, `dc_w_i`, `dc_after_losses_w_i`, and for the plant `dc_w`,
    `inverter_efficiency`, `clipped_w`, `ac_inverter_w`, `curtailed_w`, `ac_w`.
    """

    columns: Mapping[str, FloatArray]
    decomposition: Literal["erbs", "dirint", "given"]
    times: TimeArray | None = None

    def __getitem__(self, name: str) -> FloatArray:
        return self.columns[name]

    @property
    def ac_w(self) -> FloatArray:
        return self.columns["ac_w"]

    @property
    def dc_w(self) -> FloatArray:
        return self.columns["dc_w"]

    @property
    def clipped_w(self) -> FloatArray:
        """DC power above the inverter's rating, W."""
        return self.columns["clipped_w"]

    @property
    def curtailed_w(self) -> FloatArray:
        """AC power above the export limit, W."""
        return self.columns["curtailed_w"]

    def to_pandas(self) -> pd.DataFrame:
        return frame(self.columns, self.times)


class System:
    """A PV plant: up to `MAX_ARRAYS` arrays behind one inverter, an optional export limit
    and horizon.

    Weather is given per sample as GHI alone or as GHI, DNI and DHI. Scalars broadcast. From
    GHI alone the forecast grade also reads the samples right before and after each one, up
    to 1.5 hours away: pass a series in time order.
    """

    __slots__ = ("_native",)

    def __init__(
        self,
        arrays: Array | Sequence[Array],
        inverter: Inverter,
        *,
        export_limit_w: float | None = None,
        horizon: Horizon | None = None,
    ) -> None:
        arrays = [arrays] if isinstance(arrays, Array) else list(arrays)
        self._native = _native.System(
            arrays, inverter, export_limit_w=export_limit_w, horizon=horizon
        )

    def __eq__(self, other: object) -> bool:
        return isinstance(other, type(self)) and self._native == other._native

    __hash__ = None  # type: ignore[assignment]

    def __repr__(self) -> str:
        return repr(self._native)

    @property
    def arrays(self) -> list[Array]:
        return self._native.arrays

    @property
    def inverter(self) -> Inverter:
        return self._native.inverter

    @property
    def export_limit_w(self) -> float | None:
        return self._native.export_limit_w

    @property
    def horizon(self) -> Horizon | None:
        return self._native.horizon

    def _weather(
        self,
        sun: SolarPosition,
        ghi: npt.ArrayLike,
        t_air_c: npt.ArrayLike,
        wind_m_s: npt.ArrayLike,
        dni: npt.ArrayLike | None,
        dhi: npt.ArrayLike | None,
    ) -> tuple[FloatArray, FloatArray, FloatArray, Optional, Optional]:
        n = len(sun)

        def opt(v: npt.ArrayLike | None, name: str) -> FloatArray | None:
            return None if v is None else floats(v, name, n)

        return (
            floats(ghi, "ghi", n),
            floats(t_air_c, "t_air_c", n),
            floats(wind_m_s, "wind_m_s", n),
            opt(dni, "dni"),
            opt(dhi, "dhi"),
        )

    def ac_power(
        self,
        sun: SolarPosition,
        *,
        ghi: npt.ArrayLike,
        t_air_c: npt.ArrayLike,
        wind_m_s: npt.ArrayLike,
        dni: npt.ArrayLike | None = None,
        dhi: npt.ArrayLike | None = None,
        grade: Grade = "forecast",
    ) -> FloatArray:
        """AC power, W, per sample: exactly 0 at night, NaN where an input is NaN."""
        g, t, w, d, h = self._weather(sun, ghi, t_air_c, wind_m_s, dni, dhi)
        return out(self._native.ac_power(sun._native, g, t, w, grade, d, h))

    def breakdown(
        self,
        sun: SolarPosition,
        *,
        ghi: npt.ArrayLike,
        t_air_c: npt.ArrayLike,
        wind_m_s: npt.ArrayLike,
        dni: npt.ArrayLike | None = None,
        dhi: npt.ArrayLike | None = None,
        grade: Grade = "forecast",
    ) -> Breakdown:
        """`ac_power` with every intermediate value."""
        g, t, w, d, h = self._weather(sun, ghi, t_air_c, wind_m_s, dni, dhi)
        columns, decomposition = self._native.breakdown(sun._native, g, t, w, grade, d, h)
        return Breakdown(
            {name: out(v) for name, v in columns.items()},
            decomposition,  # type: ignore[arg-type]
            sun.times,
        )

    def fit(
        self,
        sun: SolarPosition,
        *,
        ac_w: npt.ArrayLike,
        ghi: npt.ArrayLike,
        t_air_c: npt.ArrayLike,
        wind_m_s: npt.ArrayLike,
        dni: npt.ArrayLike | None = None,
        dhi: npt.ArrayLike | None = None,
        tilt_deg: tuple[float, float] = (0.0, 90.0),
        azimuth_deg: tuple[float, float] = (0.0, 360.0),
    ) -> Fit:
        """The tilt, azimuth and DC size that explain a one-array plant's metered AC power.

        Give clear-sky samples (`quality.detect_clear_sky`) and the clear-sky or measured
        irradiance. Deterministic: a coarse-to-fine grid with the DC size in closed form,
        to 0.1° on pvanalytics' test plants, all around the circle by default. The azimuth of a
        flat plane (tilt 0) means nothing. The array's other parameters are kept.
        """
        g, t, w, d, h = self._weather(sun, ghi, t_air_c, wind_m_s, dni, dhi)
        ac = floats(ac_w, "ac_w", len(sun))
        return self._native.fit(sun._native, g, t, w, ac, tilt_deg, azimuth_deg, d, h)


@dataclass(frozen=True, slots=True)
class Tracking:
    """Where a tracker stands, degrees: its rotation (0 flat, positive to the west for a south
    axis) and the modules' plane."""

    rotation_deg: FloatArray
    tilt_deg: FloatArray
    azimuth_deg: FloatArray
    times: TimeArray | None = None

    def to_pandas(self) -> pd.DataFrame:
        names = ("rotation_deg", "tilt_deg", "azimuth_deg")
        return frame({n: getattr(self, n) for n in names}, self.times)


def track(tracker: Tracker, sun: SolarPosition) -> Tracking:
    """Where `tracker` stands for each sun position (pvlib's `singleaxis`). Flat at night."""
    rotation, tilt, azimuth = (out(c) for c in _native.track(tracker, sun._native))
    return Tracking(rotation, tilt, azimuth, sun.times)


@dataclass(frozen=True, slots=True)
class Sheds:
    """Irradiance on both sides of a row, W/m², and the share of each side, 0 to 1, that the
    next row keeps out of the direct sun."""

    front: PlaneOfArray
    back: PlaneOfArray
    front_shaded: FloatArray
    back_shaded: FloatArray


def infinite_sheds(
    components: Components,
    sun: SolarPosition,
    mount: Surface | Tracker,
    rows: Rows,
    *,
    albedo: npt.ArrayLike = 0.25,
) -> Sheds:
    """Irradiance on both sides of a row in the middle of a large field, averaged over the
    module length (pvlib's `infinite_sheds` with the Hay-Davies sky)."""
    n = len(sun)
    front, back, shaded = _native.infinite_sheds(
        floats(components.ghi, "ghi", n),
        floats(components.dni, "dni", n),
        floats(components.dhi, "dhi", n),
        sun._native,
        mount,
        rows,
        floats(albedo, "albedo", n),
    )

    def side(columns: list[bytearray]) -> PlaneOfArray:
        beam, circumsolar, sky, ground = (out(c) for c in columns)
        return PlaneOfArray(beam, circumsolar, sky, ground, sun.times)

    front_shaded, back_shaded = (out(c) for c in shaded)
    return Sheds(side(front), side(back), front_shaded, back_shaded)


def faiman(
    poa_w_m2: npt.ArrayLike,
    t_air_c: npt.ArrayLike,
    wind_m_s: npt.ArrayLike,
    u0: npt.ArrayLike = 25.0,
    u1: npt.ArrayLike = 6.84,
) -> FloatArray:
    """Faiman cell temperature, °C (pvlib's `faiman`)."""
    return elementwise(_native, "faiman", poa_w_m2, t_air_c, wind_m_s, u0, u1)


def ross(poa_w_m2: npt.ArrayLike, t_air_c: npt.ArrayLike, noct_c: npt.ArrayLike) -> FloatArray:
    """Ross cell temperature from the NOCT, °C."""
    return elementwise(_native, "ross", poa_w_m2, t_air_c, noct_c)


def sapm(
    poa_w_m2: npt.ArrayLike,
    t_air_c: npt.ArrayLike,
    wind_m_s: npt.ArrayLike,
    a: npt.ArrayLike = -3.47,
    b: npt.ArrayLike = -0.0594,
    delta_t_c: npt.ArrayLike = 3.0,
) -> FloatArray:
    """Sandia cell temperature, °C; defaults: open rack, glass/glass."""
    return elementwise(_native, "sapm", poa_w_m2, t_air_c, wind_m_s, a, b, delta_t_c)


def iam_physical(
    aoi_deg: npt.ArrayLike,
    n: npt.ArrayLike = 1.526,
    k_per_m: npt.ArrayLike = 4.0,
    l_m: npt.ArrayLike = 0.002,
) -> FloatArray:
    """De Soto's physical incidence-angle modifier."""
    return elementwise(_native, "iam_physical", aoi_deg, n, k_per_m, l_m)


def iam_martin_ruiz(aoi_deg: npt.ArrayLike, a_r: npt.ArrayLike = 0.16) -> FloatArray:
    """Martin and Ruiz's incidence-angle modifier."""
    return elementwise(_native, "iam_martin_ruiz", aoi_deg, a_r)


def pvwatts_dc(
    effective_w_m2: npt.ArrayLike,
    t_cell_c: npt.ArrayLike,
    p_dc0_w: npt.ArrayLike,
    gamma_pdc: npt.ArrayLike,
) -> FloatArray:
    """PVWatts DC power, W."""
    return elementwise(_native, "pvwatts_dc", effective_w_m2, t_cell_c, p_dc0_w, gamma_pdc)


def pvwatts_dc_marion(
    effective_w_m2: npt.ArrayLike,
    t_cell_c: npt.ArrayLike,
    p_dc0_w: npt.ArrayLike,
    gamma_pdc: npt.ArrayLike,
    *,
    k: npt.ArrayLike = 0.01,
    cap_adjustment: bool = False,
) -> FloatArray:
    """PVWatts DC power with Marion's low-irradiance correction (PVWatts 8, pvlib's
    `pvwatts_dc` with `k`), W; `k` is the relative error at 200 W/m²."""
    return elementwise(
        _native,
        "pvwatts_dc_marion",
        effective_w_m2,
        t_cell_c,
        p_dc0_w,
        gamma_pdc,
        k,
        float(cap_adjustment),
    )


def weighted_cell_temperature(poa_w_m2: npt.ArrayLike, t_cell_c: npt.ArrayLike) -> float:
    """The irradiance-weighted mean cell temperature, °C: the reference temperature of
    `performance_ratio_corrected`, from a typical year. NaN samples are left out."""
    return _native.weighted_cell_temperature(
        floats(poa_w_m2, "poa_w_m2"), floats(t_cell_c, "t_cell_c")
    )


def pvwatts_inverter(
    p_dc_w: npt.ArrayLike, p_dc0_w: npt.ArrayLike, eta_nom: npt.ArrayLike = 0.96
) -> FloatArray:
    """PVWatts inverter AC power, W; `p_dc0_w` is the inverter's DC rating."""
    return elementwise(_native, "pvwatts_inverter", p_dc_w, p_dc0_w, eta_nom)


def performance_ratio(ac_w: npt.ArrayLike, poa_w_m2: npt.ArrayLike, p_dc0_w: float) -> float:
    """IEC 61724-1 performance ratio over samples of equal length; NaN samples skipped."""
    return _native.performance_ratio(floats(ac_w, "ac_w"), floats(poa_w_m2, "poa_w_m2"), p_dc0_w)


def performance_ratio_corrected(
    ac_w: npt.ArrayLike,
    poa_w_m2: npt.ArrayLike,
    t_cell_c: npt.ArrayLike,
    p_dc0_w: float,
    gamma_pdc: float,
    *,
    t_ref_c: float,
) -> float:
    """NREL's weather-corrected performance ratio. `t_ref_c` is the cell temperature every
    period is corrected to: `weighted_cell_temperature` of a typical year at the site. The
    mean of the samples themselves would cancel the correction."""
    return _native.performance_ratio_corrected(
        floats(ac_w, "ac_w"),
        floats(poa_w_m2, "poa_w_m2"),
        floats(t_cell_c, "t_cell_c"),
        p_dc0_w,
        gamma_pdc,
        t_ref_c,
    )
