# /// script
# requires-python = ">=3.11"
# dependencies = ["pvlib==0.16.1"]
# [tool.uv]
# exclude-newer = "2026-12-01T00:00:00Z"
# ///
"""Cell temperature, PVWatts DC, losses and inverter fixtures."""

import itertools

from pvlib import inverter, pvsystem, temperature

import _common


def main():
    rows = []
    for poa, ta, ws, noct in itertools.product([-10.0, 0.0, 200.0, 800.0, 1000.0, 1300.0],
                                               [-20.0, 0.0, 20.0, 45.0], [0.0, 1.0, 5.0, 20.0], [42.0, 45.0, 48.0]):
        rows.append([poa, ta, ws, noct, float(temperature.ross(poa, ta, noct=noct)),
                     float(temperature.faiman(poa, ta, ws)),
                     float(temperature.faiman(poa, ta, ws, u0=29.0, u1=0.0))])
    _common.write("temperature", "pv.py",
                  ["poa_global", "temp_air", "wind_speed", "noct", "ross", "faiman", "faiman_u0_29_u1_0"],
                  rows, 1e-12, 1e-9)

    rows = []
    for e, tc, pdc0, gamma in itertools.product([0.0, 10.0, 100.0, 200.0, 201.0, 600.0, 1000.0, 1200.0],
                                                [-10.0, 25.0, 60.0], [250.0, 10000.0], [-0.004, -0.0029]):
        plain = float(pvsystem.pvwatts_dc(e, tc, pdc0, gamma))
        marion = float(pvsystem.pvwatts_dc(e, tc, pdc0, gamma, k=0.01))
        capped = float(pvsystem.pvwatts_dc(e, tc, pdc0, gamma, k=0.01, cap_adjustment=True))
        rows.append([e, tc, pdc0, gamma, plain, marion, capped])
    _common.write("pvwatts_dc", "pv.py",
                  ["effective_irradiance", "temp_cell", "pdc0", "gamma_pdc", "pdc", "pdc_marion", "pdc_marion_capped"],
                  rows, 1e-12, 1e-9)

    rows = []
    for pdc, pdc0, eta in itertools.product([-100.0, 0.0, 1.0, 20.0, 50.0, 1000.0, 5000.0, 8333.0, 9000.0, 20000.0],
                                            [5208.333333333333, 8333.333333333334], [0.96, 0.985, 0.9]):
        rows.append([pdc, pdc0, eta, float(inverter.pvwatts(pdc, pdc0, eta))])
    _common.write("pvwatts_inverter", "pv.py", ["pdc", "pdc0", "eta_inv_nom", "pac"], rows, 1e-12, 1e-9)

    rows = []
    defaults = dict(soiling=2, shading=3, snow=0, mismatch=2, wiring=2, connections=0.5, lid=1.5,
                    nameplate_rating=1, age=0, availability=3)
    for variant in [{}, {"snow": 10.0}, {"age": 5.0, "soiling": 0.0}, {k: 0.0 for k in defaults}, {"availability": 100.0}]:
        p = {**defaults, **variant}
        rows.append([float(p[k]) for k in defaults] + [float(pvsystem.pvwatts_losses(**p))])
    _common.write("pvwatts_losses", "pv.py", list(defaults) + ["losses"], rows, 1e-12, 1e-12)


if __name__ == "__main__":
    main()
