"""For #229: `diff` can return the face map and the alignment behind its report."""

from pathlib import Path

import pytest

from specify_pmi import api
from specify_pmi.load import load

PARTS = Path(__file__).resolve().parents[1] / "fixtures" / "face_map"


def test_the_face_map_and_the_alignment_are_added_only_when_asked_for():
    old = load(PARTS / "keyed.step.gz")
    new = load(PARTS / "keyed_moved_in.step.gz")
    report = api.diff(old, new, face_map=True)["report"]
    alignment = report.pop("alignment")
    face_map, new_faces = report.pop("face_map"), report.pop("new_faces")
    assert report == api.diff(old, new)["report"]
    # In mm, though the new file is in inches; every old face put there is on its new face.
    assert alignment["unit"] == "mm" and not alignment["one_of_several"]
    assert alignment["translation"] == pytest.approx([25.4, -50.8, 12.7])
    was, now = api.analyse(old)["faces"], api.analyse(new)["faces"]
    assert sorted(face_map, key=int) == [str(i) for i in range(len(was))]
    assert new_faces == []
    for face, target in face_map.items():
        x, y, z = was[int(face)]["centroid"]
        put = [
            sum(r * c for r, c in zip(row, (x, y, z))) + t
            for row, t in zip(alignment["rotation"], alignment["translation"])
        ]
        assert now[target]["centroid"] == pytest.approx(put, abs=1e-6)
