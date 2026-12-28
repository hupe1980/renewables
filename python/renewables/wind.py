"""Wind power: power curves, the wind at hub height, normalised wind speed."""

from __future__ import annotations

from typing import Literal

import numpy as np
import numpy.typing as npt

from . import _native
from ._arrays import FloatArray, elementwise, floats, out

__all__ = ["PowerCurve", "normalise_wind_speed", "speed_at_height"]


class PowerCurve:
    """A turbine's power curve: (wind speed m/s, power W) points, linear between them, 0
    below cut-in and above cut-out (windpowerlib's `power_curve`).

    For forecasts and plausibility. The certified curve of a Redispatch lost-energy claim
    is the `bilarem` package's.
    """

    __slots__ = ("_native",)

    def __init__(
        self,
        speeds_m_s: npt.ArrayLike,
        powers_w: npt.ArrayLike,
        *,
        cut_in_m_s: float,
        cut_out_m_s: float,
    ) -> None:
        self._native = _native.PowerCurve(
            floats(speeds_m_s, "speeds_m_s"),
            floats(powers_w, "powers_w"),
            cut_in_m_s=cut_in_m_s,
            cut_out_m_s=cut_out_m_s,
        )

    @classmethod
    def synthetic(
        cls, rated_w: float, rotor_diameter_m: float, *, cut_out_m_s: float = 25.0
    ) -> PowerCurve:
        """A typical curve for a turbine known only by its nameplate (Ryberg et al. 2019, as
        RESKit), for 100 to 1,000 W per m² of rotor.

        For forecasts over many turbines, never for settlement: against 34 published curves
        the yearly energy at a mean wind of 7.5 m/s was off by 2.6 % on average and 5.3 % at
        worst.
        """
        self = cls.__new__(cls)
        self._native = _native.PowerCurve.synthetic(rated_w, rotor_diameter_m, cut_out_m_s)
        return self

    def __eq__(self, other: object) -> bool:
        return isinstance(other, type(self)) and self._native == other._native

    __hash__ = None  # type: ignore[assignment]

    def __repr__(self) -> str:
        return repr(self._native)

    def power(
        self, wind_m_s: npt.ArrayLike, *, density_kg_m3: npt.ArrayLike | None = None
    ) -> FloatArray:
        """Power, W; with air densities, the density-corrected curve (Svenningsen, as
        windpowerlib's `power_curve_density_correction`)."""
        if density_kg_m3 is None:
            v = np.asarray(wind_m_s, dtype=np.float64)
            return out(self._native.power(np.ascontiguousarray(v.ravel()))).reshape(v.shape)
        v, d = np.broadcast_arrays(
            np.asarray(wind_m_s, dtype=np.float64), np.asarray(density_kg_m3, dtype=np.float64)
        )
        flat = [np.ascontiguousarray(a.ravel()) for a in (v, d)]
        return out(self._native.power(*flat)).reshape(v.shape)

    def interval_mean(
        self,
        speeds_m_s: npt.ArrayLike,
        *,
        averaging: Literal["curve_at_mean_speed", "mean_of_curve"],
    ) -> float:
        """The mean power of one interval from its speed samples. No default: the two
        readings differ by several percent in gusty wind."""
        return self._native.interval_mean(floats(speeds_m_s, "speeds_m_s"), averaging)

    @property
    def points(self) -> list[tuple[float, float]]:
        return self._native.points

    @property
    def cut_in_m_s(self) -> float:
        return self._native.cut_in_m_s

    @property
    def cut_out_m_s(self) -> float:
        return self._native.cut_out_m_s

    @property
    def rated_w(self) -> float:
        return self._native.rated_w


def speed_at_height(
    wind_m_s: npt.ArrayLike,
    from_height_m: npt.ArrayLike,
    to_height_m: npt.ArrayLike,
    *,
    roughness_m: npt.ArrayLike | None = None,
    obstacle_height_m: npt.ArrayLike = 0.0,
    exponent: npt.ArrayLike | None = None,
) -> FloatArray:
    """The wind at another height: the logarithmic profile with `roughness_m` (farmland
    0.1 m, open sea 0.0002 m) or the power law with `exponent` (1/7 over open land), as
    windpowerlib's `logarithmic_profile` and `hellman`."""
    if (roughness_m is None) == (exponent is None):
        raise _native.Error("give roughness_m (logarithmic profile) or exponent (power law)")
    if exponent is not None:
        return elementwise(
            _native, "speed_at_height_power", wind_m_s, from_height_m, to_height_m, exponent
        )
    assert roughness_m is not None
    return elementwise(
        _native,
        "speed_at_height_log",
        wind_m_s,
        from_height_m,
        to_height_m,
        roughness_m,
        obstacle_height_m,
    )


def normalise_wind_speed(
    wind_m_s: npt.ArrayLike, density_kg_m3: npt.ArrayLike, reference_kg_m3: npt.ArrayLike = 1.225
) -> FloatArray:
    """IEC 61400-12-1 wind speed normalised to a reference air density (OpenOA's)."""
    return elementwise(_native, "normalise_wind_speed", wind_m_s, density_kg_m3, reference_kg_m3)
