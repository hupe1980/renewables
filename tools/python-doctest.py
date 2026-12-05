"""Runs every Python example of the site's Python page and the package's README."""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PAGES = [ROOT / "site/content/docs/python.md", ROOT / "python/README.md"]
BLOCK = re.compile(r"^```python\n(.*?)^```", re.S | re.M)

count = 0
for page in PAGES:
    for i, code in enumerate(BLOCK.findall(page.read_text()), start=1):
        try:
            exec(compile(code, f"{page.relative_to(ROOT)} example {i}", "exec"), {})
        except Exception as e:
            sys.exit(f"{page.relative_to(ROOT)} example {i}: {type(e).__name__}: {e}")
        count += 1
print(f"{count} Python examples ran")
