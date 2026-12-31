# Three flat open sheets, no solid. `sheets.old`: the first is 20 x 20; `sheets.new`: 40 x 10 about
# the same middle. Nothing borders a free edge, so quiddity finds the two the same.
# Run: python sheets.py OUTDIR (build123d), then gzip -9 -n OUTDIR/sheets.*.step.
import sys
from build123d import Compound, Face, Plane, export_step

OTHERS = [
    Face.make_rect(15, 8, Plane((50, 10, 5))),
    Face.make_rect(12, 6, Plane((10, 60, 20), z_dir=(1, 0, 0))),
]
for name, size in (("old", (20, 20)), ("new", (40, 10))):
    sheets = [Face.make_rect(*size, Plane.XY), *OTHERS]
    export_step(Compound(sheets), f"{sys.argv[1]}/sheets.{name}.step")
