# Faces requirements rest on, for Specify's diff (#408; build123d 0.12.0): a 100 × 60 × 10 block
# with unequal anchor holes, Ø6 at (20, 15) and Ø8 at (85, 45), so no motion but the identity
# fits it. `datum_faces.old` is the block; each other revision changes one face:
#   trimmed:   a 15 × 15 × 3 notch cut into the bottom face's corner (same plane, smaller face);
#   moved:     the bottom face 2 mm lower (the block 12 thick, downward);
#   replaced:  the bottom face become two planes in a shallow V (±10°), meeting at x = 50;
#   top_moved: the top face 2 mm higher (the block 12 thick, upward);
#   end_moved: the −X end face 2 mm further out (the holes stay where they are).
# Run: python datum_faces.py OUTDIR, then gzip -9 -n OUTDIR/*.step.
import math
import sys
from build123d import Align, Box, BuildPart, BuildSketch, Cylinder, Plane, Polygon, Pos, export_step, extrude

MIN = (Align.MIN, Align.MIN, Align.MIN)


def holed(p):
    for x, y, d in [(20, 15, 6), (85, 45, 8)]:
        p -= Pos(x, y, -20) * Cylinder(d / 2, 60, align=(Align.CENTER, Align.CENTER, Align.MIN))
    return p


def vee():
    dz = 50 * math.tan(math.radians(10))
    with BuildPart() as v:
        with BuildSketch(Plane.XZ):
            Polygon((0, 0), (50, -dz), (100, 0), (100, 10), (0, 10), align=None)
        extrude(amount=-60)
    return v.part


out = sys.argv[1]
revisions = {
    "old": Box(100, 60, 10, align=MIN),
    "trimmed": Box(100, 60, 10, align=MIN) - Pos(0, 45, 0) * Box(15, 15, 3, align=MIN),
    "moved": Pos(0, 0, -2) * Box(100, 60, 12, align=MIN),
    "replaced": vee(),
    "top_moved": Box(100, 60, 12, align=MIN),
    "end_moved": Pos(-2, 0, 0) * Box(102, 60, 10, align=MIN),
}
for name, part in revisions.items():
    export_step(holed(part), f"{out}/datum_faces.{name}.step")
