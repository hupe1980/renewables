"""Arrays in and out of the native module: float64 buffers, UTC nanoseconds, pandas frames."""

from __future__ import annotations

import datetime as dt
import re
from collections.abc import Mapping
from typing import TYPE_CHECKING, Any, TypeAlias

import numpy as np
import numpy.typing as npt

from ._native import Error

if TYPE_CHECKING:
    import pandas as pd

FloatArray: TypeAlias = npt.NDArray[np.float64]
BoolArray: TypeAlias = npt.NDArray[np.bool_]
TimeArray: TypeAlias = npt.NDArray[np.datetime64]
Times: TypeAlias = Any
"""A pandas `DatetimeIndex` or datetime `Series`, a numpy `datetime64` array, or a sequence
of `datetime`. Time-zone-aware times are converted to UTC; naive times are UTC."""


def floats(value: npt.ArrayLike, name: str, n: int | None = None) -> FloatArray:
    """A contiguous one-dimensional float64 array; a scalar is repeated `n` times."""
    try:
        a = np.asarray(value, dtype=np.float64)
    except (TypeError, ValueError):
        raise Error(f"{name}: expected numbers, got {type(value).__name__}") from None
    if a.ndim == 0 and n is not None:
        return np.full(n, float(a))
    if a.ndim != 1:
        raise Error(f"{name}: a scalar or one-dimensional, got shape {a.shape}")
    if n is not None and len(a) != n:
        raise Error(f"{name} has {len(a)} values, the sun {n}")
    return np.ascontiguousarray(a)


def out(buffer: bytearray) -> FloatArray:
    return np.frombuffer(buffer, dtype=np.float64)


def out_bool(buffer: bytearray) -> BoolArray:
    return np.frombuffer(buffer, dtype=np.bool_)


def elementwise(native: Any, name: str, *args: npt.ArrayLike) -> FloatArray:
    """Broadcasts the arguments like numpy and evaluates `name` element by element."""
    arrays = np.broadcast_arrays(*(np.asarray(a, dtype=np.float64) for a in args))
    shape = arrays[0].shape
    flat = [np.ascontiguousarray(a.ravel()) for a in arrays]
    return out(native.elementwise(name, flat)).reshape(shape)


def times_ns(times: Times) -> npt.NDArray[np.int64]:
    """UTC nanoseconds since 1970; NaT stays NaT (int64 minimum)."""
    accessor = getattr(times, "dt", None)
    tz = getattr(accessor if accessor is not None else times, "tz", None)
    if tz is not None:
        times = (
            accessor.tz_convert("UTC").dt.tz_localize(None)
            if accessor is not None
            else times.tz_convert("UTC").tz_localize(None)
        )
    a = np.asarray(times)
    if a.ndim == 0:
        a = a.reshape(1)
    if a.dtype == object:
        a = np.array([_naive_utc(t) for t in a], dtype="datetime64[ns]")
    if a.dtype.kind != "M":
        raise TypeError(f"times: datetimes expected, got dtype {a.dtype}")
    if a.ndim != 1:
        raise Error(f"times: one-dimensional, got shape {a.shape}")
    return np.ascontiguousarray(a.astype("datetime64[ns]").view(np.int64))


def _naive_utc(t: object) -> object:
    if isinstance(t, dt.datetime) and t.tzinfo is not None:
        return t.astimezone(dt.UTC).replace(tzinfo=None)
    return t


_DURATION = re.compile(r"^\s*(\d+)\s*(s|min|h)\s*$")
_UNIT_NS = {"s": 1_000_000_000, "min": 60_000_000_000, "h": 3_600_000_000_000}


def duration_ns(value: str | dt.timedelta | np.timedelta64 | Any) -> int:
    """Nanoseconds of `'15min'`, `'1h'`, `'30s'`, a `timedelta` or a pandas `Timedelta`."""
    if isinstance(value, str):
        m = _DURATION.match(value)
        if m is None:
            raise Error(f"interval {value!r}: like '15min', '1h' or '30s'")
        return int(m.group(1)) * _UNIT_NS[m.group(2)]
    if hasattr(value, "to_timedelta64"):
        value = value.to_timedelta64()
    return int(np.timedelta64(value, "ns").astype(np.int64))


def frame(columns: Mapping[str, object], times: TimeArray | None) -> pd.DataFrame:
    """A pandas DataFrame indexed by UTC time when the times are known."""
    import pandas as pd

    index = None if times is None else pd.DatetimeIndex(times, tz="UTC", name="time")
    return pd.DataFrame(dict(columns), index=index)
