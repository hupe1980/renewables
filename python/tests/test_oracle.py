"""The Python package against the same reference fixtures as the crate."""

from __future__ import annotations

import numpy as np
import pandas as pd
from conftest import fixture

import renewables as rn
from renewables import atmosphere, irradiance, pv, quality, wind

PVLIB = "pvlib-0.16.1"


def utc(unix: object) -> pd.DatetimeIndex:
    return pd.to_datetime(np.asarray(unix, dtype=np.int64), unit="s", utc=True)


def test_solar_position_equals_pvlib_spa() -> None:
    f, rel, abs_ = fixture(PVLIB, "solar_position")
    for r in f.itertuples():
        site = rn.Site(r.lat, r.lon, r.altitude_m)
        sun = rn.sun.position(
            site,
            utc([r.unixtime]),
            pressure_pa=r.pressure_pa,
            temperature_c=r.temp_c,
            delta_t_s=r.delta_t,
        )
        got = [sun.apparent_elevation_deg[0], sun.elevation_deg[0], sun.azimuth_deg[0]]
        want = [r.apparent_elevation, r.elevation, r.azimuth]
        np.testing.assert_allclose(got, want, rtol=rel, atol=abs_)


def test_one_array_plant_equals_pvlib_in_both_grades() -> None:
    f, rel, abs_ = fixture(PVLIB, "system")
    for r in f.itertuples():
        site = rn.Site(r.lat, r.lon, r.altitude_m)
        array = pv.Array(
            rn.Surface(r.surface_tilt, r.surface_azimuth), r.pdc0, gamma_pdc=r.gamma_pdc
        )
        limit = r.export_limit if r.export_limit > 0 else None
        plant = pv.System(array, pv.Inverter(r.pac0, r.eta_inv_nom), export_limit_w=limit)
        sun = rn.sun.position(site, utc([r.unixtime]))
        for grade in ("settlement", "forecast"):
            b = plant.breakdown(
                sun, ghi=r.ghi, t_air_c=r.temp_air, wind_m_s=r.wind_speed, grade=grade
            )
            got = [b["dni"][0], b["dhi"][0], b["poa_total_0"][0], b["dc_w_0"][0], b.ac_w[0]]
            want = [r.dni, r.dhi, r.poa_global, r.pdc, r.pac]
            np.testing.assert_allclose(got, want, rtol=rel, atol=abs_)


def test_clear_sky_detection_equals_pvlib_flag_for_flag() -> None:
    f, rel, abs_ = fixture(PVLIB, "clear_sky_detection")
    for _, rows in f.groupby("case"):
        minutes = int(rows["minutes"].iloc[0])
        limits = "jordan_hansen" if rows["jordan_hansen"].iloc[0] == 1 else "reno_hansen"
        found = quality.detect_clear_sky(
            rows["measured"], rows["clear"], resolution=f"{minutes}min", limits=limits
        )
        np.testing.assert_array_equal(found.clear, rows["flag"].to_numpy() == 1)
        np.testing.assert_allclose(found.alpha, rows["alpha"].iloc[0], rtol=rel, atol=abs_)
        assert found.converged


def test_fit_recovers_pvanalytics_test_plants() -> None:
    f, _, _ = fixture("pvanalytics-0.2.2", "orientation_fit")
    for _, rows in f.groupby("case"):
        r0 = rows.iloc[0]
        site = rn.Site(r0["lat"], r0["lon"], r0["altitude_m"])
        guess = pv.Array(rn.Surface(30, 180), 1_000, gamma_pdc=r0["gamma_pdc"])
        plant = pv.System(guess, pv.Inverter(r0["pac0"], r0["eta"]))
        sun = rn.sun.position(site, utc(rows["unixtime"]))
        fit = plant.fit(
            sun,
            ac_w=rows["ac"],
            ghi=rows["ghi"],
            dni=rows["dni"],
            dhi=rows["dhi"],
            t_air_c=rows["t_air"],
            wind_m_s=rows["wind"],
        )
        assert abs(fit.surface.tilt_deg - r0["tilt"]) <= 0.1
        assert abs(fit.surface.azimuth_deg - r0["azimuth"]) <= 0.1
        assert abs(fit.p_dc0_w / r0["pdc0"] - 1) < 1e-3
        assert abs(fit.surface.tilt_deg - r0["tilt"]) <= abs(r0["pva_tilt"] - r0["tilt"])


def test_elementwise_models_equal_their_references() -> None:
    t, rel, abs_ = fixture(PVLIB, "temperature")
    np.testing.assert_allclose(
        pv.faiman(t["poa_global"], t["temp_air"], t["wind_speed"]), t["faiman"], rtol=rel, atol=abs_
    )
    np.testing.assert_allclose(
        pv.ross(t["poa_global"], t["temp_air"], t["noct"]), t["ross"], rtol=rel, atol=abs_
    )
    i, rel, abs_ = fixture(PVLIB, "iam")
    np.testing.assert_allclose(
        pv.iam_physical(i["aoi"], i["n"], i["K"], i["L"]), i["physical"], rtol=rel, atol=abs_
    )
    np.testing.assert_allclose(
        pv.iam_martin_ruiz(i["aoi"], i["a_r"]), i["martin_ruiz"], rtol=rel, atol=abs_
    )
    d, rel, abs_ = fixture(PVLIB, "pvwatts_dc")
    got = pv.pvwatts_dc(d["effective_irradiance"], d["temp_cell"], d["pdc0"], d["gamma_pdc"])
    np.testing.assert_allclose(got, d["pdc"], rtol=rel, atol=abs_)
    a, rel, abs_ = fixture("openoa-3.2", "air_density")
    got = atmosphere.air_density(a["temp_air"], a["pressure"], a["relative_humidity"])
    np.testing.assert_allclose(got, a["density"], rtol=rel, atol=abs_)


def test_wind_at_height_equals_windpowerlib() -> None:
    h, rel, abs_ = fixture("windpowerlib-0.2.2", "height")
    log, power = h[h["profile"] == 0], h[h["profile"] == 1]
    got = wind.speed_at_height(
        log["wind_speed"],
        log["from_height"],
        log["to_height"],
        roughness_m=log["roughness"],
        obstacle_height_m=log["obstacle_height"],
    )
    np.testing.assert_allclose(got, log["speed"], rtol=rel, atol=abs_)
    got = wind.speed_at_height(
        power["wind_speed"], power["from_height"], power["to_height"], exponent=power["exponent"]
    )
    np.testing.assert_allclose(got, power["speed"], rtol=rel, atol=abs_)


BSRN = "bsrn-0.2.1"


def bsrn_sun(unix: object, zenith: object, bni_extra: object, lon: float = 0.0) -> rn.SolarPosition:
    """bsrn's geometric zenith and E0n through `sun.from_angles`, as the crate's tests do."""
    return rn.sun.from_angles(
        rn.Site(0.0, lon),
        utc(unix),
        apparent_zenith_deg=zenith,
        zenith_deg=zenith,
        azimuth_deg=180.0,
        dni_extra_w_m2=bni_extra,
    )


def test_rest2_equals_bsrn() -> None:
    f, rel, abs_ = fixture(BSRN, "rest2")
    sun = bsrn_sun(np.zeros(len(f)), f["zenith"], f["bni_extra"])
    c = irradiance.clear_sky_rest2(
        sun,
        pressure_pa=f["pressure_hpa"] * 100,
        albedo=f["albedo"],
        angstrom_alpha=f["alpha"],
        angstrom_beta=f["beta"],
        ozone_atm_cm=f["ozone"],
        precipitable_water_cm=f["water"],
        no2_atm_cm=f["no2"],
    )
    known = f["zenith"].notna().to_numpy()  # bsrn reads an unknown zenith as night; NaN here
    assert np.isnan(c.ghi[~known]).all()
    for got, col in ((c.ghi, "ghi"), (c.dni, "bni"), (c.dhi, "dhi")):
        want = f[col].to_numpy()[known]
        np.testing.assert_allclose(got[known], want, rtol=rel, atol=abs_)


def test_yang4_equals_bsrn() -> None:
    f, rel, abs_ = fixture(BSRN, "yang4")
    compared = 0
    for lon, rows in f.groupby("lon", sort=False):
        sun = bsrn_sun(rows["unix"], rows["zenith"], rows["bni_extra"], lon)
        hours = rows.drop_duplicates("hour_end")
        mid = bsrn_sun(hours["mid_unix"], hours["mid_zenith"], hours["mid_bni_extra"], lon)
        c = irradiance.yang4(rows["ghi"], rows["ghi_clear"], sun, mid_hour=mid)
        day = (rows["zenith"] < 90).to_numpy()  # night: bsrn gives DHI = GHI, renewables 0
        np.testing.assert_allclose(c.dhi[day], rows["dhi"][day], rtol=rel, atol=abs_)
        np.testing.assert_allclose(c.dni[day], rows["bni"][day], rtol=rel, atol=abs_)
        compared += int(day.sum())
    assert compared == 4_685


def test_quality_control_equals_bsrn_flag_for_flag() -> None:
    f, _, _ = fixture(BSRN, "quality")
    sun = bsrn_sun(np.zeros(len(f)), f["zenith"], f["bni_extra"])
    report = quality.check(f["ghi"], f["bni"], f["dhi"], sun)
    for level, col in ((report.ghi, "ghi"), (report.dni, "bni"), (report.dhi, "dhi")):
        possible = (level == quality.Level.PLAUSIBLE) | (level == quality.Level.EXTREMELY_RARE)
        np.testing.assert_array_equal(possible, f[f"{col}_ppl"] == 1)
        np.testing.assert_array_equal(level == quality.Level.PLAUSIBLE, f[f"{col}_erl"] == 1)
    np.testing.assert_array_equal(report.closure, f["closure"] == 1)
    np.testing.assert_array_equal(report.diffuse_ratio, f["diffuse_ratio"] == 1)


def test_functions_of_time_equal_their_references() -> None:
    a, rel, abs_ = fixture(BSRN, "apparent_solar_time")
    for lon, rows in a.groupby("lon"):
        got = rn.sun.solar_time_h(utc(rows["unix"]), lon)
        np.testing.assert_allclose(got, rows["ast"], rtol=rel, atol=abs_)
    e, rel, abs_ = fixture(PVLIB, "extraterrestrial")
    got = rn.sun.extraterrestrial(utc(e["unixtime"]))
    np.testing.assert_allclose(got, e["dni_extra"], rtol=rel, atol=abs_)
    d, rel, abs_ = fixture(PVLIB, "delta_t")
    d = d[(d["year"] > 1678) & (d["year"] < 2262)]  # datetime64[ns]
    times = pd.to_datetime({"year": d["year"], "month": d["month"], "day": 15}, utc=True)
    np.testing.assert_allclose(rn.sun.delta_t(times), d["delta_t"], rtol=rel, atol=abs_)
    assert len(d) > 10


def test_pvwatts_dc_marion_equals_pvlib() -> None:
    d, rel, abs_ = fixture(PVLIB, "pvwatts_dc")
    args = (d["effective_irradiance"], d["temp_cell"], d["pdc0"], d["gamma_pdc"])
    for capped, col in ((False, "pdc_marion"), (True, "pdc_marion_capped")):
        got = pv.pvwatts_dc_marion(*args, k=0.01, cap_adjustment=capped)
        np.testing.assert_allclose(got, d[col], rtol=rel, atol=abs_)
