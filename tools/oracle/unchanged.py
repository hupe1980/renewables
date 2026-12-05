"""Checks that regenerated fixtures equal the committed ones (stdlib only; run after the
oracle scripts, in a git checkout).

Headers, row counts and every non-numeric or integer cell must be identical. Floats may
differ by 1e-12 relative: NumPy's transcendental functions round the last digits
differently on different platforms (arm64 macOS and x86_64 Linux differ by up to 3e-13),
far below every fixture's tolerance. Values within 1e-30 of each other count as equal
(both effectively zero). A new, deleted or otherwise changed file fails.
"""

import csv
import io
import math
import subprocess
import sys

REL = 1e-12
ABS = 1e-30


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def same(a, b):
    if a == b:
        return True
    try:
        x, y = float(a), float(b)
    except ValueError:
        return False
    if math.isnan(x) or math.isnan(y) or "." not in a + b and "e" not in a + b:
        return False  # NaN against a number, or two different integers or flags
    return abs(x - y) <= REL * max(abs(x), abs(y)) + ABS


def main():
    bad = []
    for line in git("status", "--porcelain", "--", "tests/fixtures").splitlines():
        status, path = line[:2], line[3:]
        if status.strip() != "M":
            bad.append(f"{path}: {status.strip()} (new or deleted)")
            continue
        old = list(csv.reader(io.StringIO(git("show", f"HEAD:{path}"))))
        new = list(csv.reader(open(path, newline="")))
        if len(old) != len(new) or old[:2] != new[:2]:
            bad.append(f"{path}: header or row count changed")
            continue
        for i, (ro, rn) in enumerate(zip(old[2:], new[2:]), start=3):
            if len(ro) != len(rn) or not all(same(a, b) for a, b in zip(ro, rn)):
                bad.append(f"{path}:{i}: {ro} -> {rn}")
                break
    print("\n".join(bad) if bad else "fixtures unchanged (within 1e-12 relative)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
