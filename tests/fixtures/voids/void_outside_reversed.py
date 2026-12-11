"""Make void_outside_reversed.step.gz from sealed_cavities.step.gz: the first cavity's shell
(entities #346-#442) is moved 30 mm up, wholly outside the block, and its
ORIENTED_CLOSED_SHELL turned to .T., so it no longer subtracts from the solid.

    python void_outside_reversed.py tests/fixtures/voids
"""

import gzip
import re
import sys
from pathlib import Path

here = Path(sys.argv[1])
text = gzip.decompress((here / "sealed_cavities.step.gz").read_bytes()).decode()


def shift(m):
    n, coords = int(m.group(1)), m.group(2).split(",")
    if not 346 <= n <= 442 or len(coords) != 3:
        return m.group(0)
    x, y, z = (float(c) for c in coords)
    return "#%d = CARTESIAN_POINT('',(%r,%r,%r));" % (n, x, y, z + 30.0)


text = re.sub(r"^#(\d+) = CARTESIAN_POINT\('',\(([^)]*)\)\);", shift, text, flags=re.M)
shell = "#345 = ORIENTED_CLOSED_SHELL('',*,#346,.F.);"
assert text.count(shell) == 1
text = text.replace(shell, "#345 = ORIENTED_CLOSED_SHELL('',*,#346,.T.);")
(here / "void_outside_reversed.step.gz").write_bytes(
    gzip.compress(text.encode(), compresslevel=9, mtime=0)
)
