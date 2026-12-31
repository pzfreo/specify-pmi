# Parts for the face map and the alignment of a revision report (#229). Run with build123d
# (0.10.0):
#   python face_map.py OUTDIR
# then gzip -9 -n OUTDIR/*.step.
#
# plate:          40 × 20 × 10 about the origin, two Ø4 through holes at X ±10; symmetric.
# plate_longer:   the same made 46 long, holes at X ±13.
# plate_turned:   the plate turned 180° about Z.
# plate_one:      the plate with one Ø4 hole, at its centre.
# keyed:          the same block with Ø4, Ø6 and Ø2 holes that fit one way only.
# keyed_moved:    keyed turned 90° about Z, then moved (25.4, −50.8, 12.7) mm.
# keyed_moved_in: keyed_moved, the file in inches.
# keyed_nudged:   keyed moved 0.04 mm in X.
# keyed_tilted:   keyed turned 0.4° about Z.
# keyed_mirrored: keyed mirrored in the plane X = 0, which is keyed turned over about Y.
# handed:         keyed, its Ø6 hole 4 deep from the top: no turn makes it its mirror image.
# handed_mirrored: handed mirrored in the plane X = 0.
# square_moved:   square turned 90° about Z and moved as keyed_moved.
# shaft:          Ø20 × 30 and Ø12 × 20 on Z: a body of revolution, any turn about Z fits.
# ring:           a Ø100 × 10 disc with 30 Ø4 holes on Ø80 and a Ø20 bore: 30 turns fit.
# square:         20 × 20 × 10 about (30, 7, 2) with a Ø6 through hole at its centre.
# pin, pin_over:  a Ø20 × 30 cylinder on Z, and the same turned over about X.
# ball, block:    a Ø16 ball and a 6 × 7 × 8 block: no motion takes one to the other.
#
# Every move is of the geometry itself, not of a placement: the part's own frame is the file's.
import sys
from math import pi

from build123d import Box, Cylinder, PolarLocations, Pos, Rot, Sphere
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer


def plate(length, holes):
    part = Box(length, 20, 10)
    for x, y, r in holes:
        part -= Pos(x, y, 0) * Cylinder(r, 12)
    return part.solid().wrapped


def turned(shape, angle, move=(0, 0, 0)):
    motion = gp_Trsf()
    motion.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), angle)
    motion.SetTranslationPart(gp_Vec(*move))
    return BRepBuilderAPI_Transform(shape, motion, True).Shape()


def save(name, shape, unit="MM"):
    if unit == "INCH":  # the writer names the unit and leaves the numbers as they are
        scale = gp_Trsf()
        scale.SetScaleFactor(1 / 25.4)
        shape = BRepBuilderAPI_Transform(shape, scale, True).Shape()
    writer = STEPControl_Writer()
    assert Interface_Static.SetCVal_s("write.step.unit", unit)
    assert writer.Transfer(shape, STEPControl_AsIs) == IFSelect_RetDone
    assert writer.Write(f"{sys.argv[1]}/{name}.step") == IFSelect_RetDone


short = plate(40, [(-10, 0, 2), (10, 0, 2)])
save("plate", short)
save("plate_longer", plate(46, [(-13, 0, 2), (13, 0, 2)]))
save("plate_turned", turned(short, pi))
save("plate_one", plate(40, [(0, 0, 2)]))
holes = [(-11, 3, 2), (8, -4, 3), (14, 5, 1)]
keyed = plate(40, holes)
moved = turned(keyed, pi / 2, (25.4, -50.8, 12.7))
save("keyed", keyed)
save("keyed_moved", moved)
save("keyed_moved_in", moved, "INCH")
save("keyed_nudged", turned(keyed, 0, (0.04, 0, 0)))
save("keyed_tilted", turned(keyed, pi / 450))
save("keyed_mirrored", plate(40, [(-x, y, r) for x, y, r in holes]))
for name, side in (("handed", 1), ("handed_mirrored", -1)):
    part = Box(40, 20, 10)
    for x, y, r, depth in ((-11, 3, 2, 10), (8, -4, 3, 4), (14, 5, 1, 10)):
        part -= Pos(side * x, y, 6 - (depth + 1) / 2) * Cylinder(r, depth + 1)
    save(name, part.solid().wrapped)
save("shaft", (Cylinder(10, 30) + Pos(0, 0, 25) * Cylinder(6, 20)).solid().wrapped)
ring = Cylinder(50, 10) - Cylinder(10, 12) - PolarLocations(40, 30) * Cylinder(2, 12)
save("ring", ring.solid().wrapped)
square = turned((Box(20, 20, 10) - Cylinder(3, 12)).solid().wrapped, 0, (30, 7, 2))
save("square", square)
save("square_moved", turned(square, pi / 2, (25.4, -50.8, 12.7)))
save("pin", Cylinder(10, 30).solid().wrapped)
save("pin_over", (Rot(180, 0, 0) * Cylinder(10, 30)).solid().wrapped)
save("ball", Sphere(8).solid().wrapped)
save("block", Box(6, 7, 8).solid().wrapped)
