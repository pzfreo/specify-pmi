//! The matching behind a revision report, asked for with `DiffOptions::face_map` (#229): where
//! every old face went, and the motion the parts were matched under. Each mapped face is checked by
//! position under that motion.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use specify_pmi::features::{Face, describe_faces};
use specify_pmi::part::{LoadedPart, load};
use specify_pmi::revision::{self, DiffOptions, FaceTarget, Matching, Motion, Revised};

const ASKED: DiffOptions = DiffOptions {
    scenes: false,
    face_map: true,
};

/// `face_map/plate` or `revisions/hole_added.old`.
fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{name}.step.gz"))
}

struct Pair {
    old: LoadedPart,
    new: LoadedPart,
    revised: Revised,
}

impl Pair {
    fn matching(&self) -> &Matching {
        self.revised.matching.as_ref().unwrap()
    }

    fn motion(&self) -> Motion {
        self.matching().alignment.as_ref().unwrap().motion
    }

    fn target(&self, old: usize) -> usize {
        match self.matching().face_map[&old] {
            FaceTarget::Face(new) => new,
            ref other => panic!("old face {old}: {other:?}"),
        }
    }
}

/// The two compared, with what holds for every pair checked.
fn pair(old: &str, new: &str) -> Pair {
    let (old, new) = (
        load(&file(old), None).unwrap(),
        load(&file(new), None).unwrap(),
    );
    let revised = revision::diff_with_options(&old, &new, ASKED).unwrap();
    let p = Pair { old, new, revised };
    let m = p.matching();
    // Every old face has an entry, and every new face is in the map or in `new_faces`, not both.
    assert!(m.face_map.keys().copied().eq(0..p.old.part.faces.len()));
    let named: BTreeSet<usize> = m
        .face_map
        .values()
        .flat_map(|t| match t {
            FaceTarget::Face(face) => vec![*face],
            FaceTarget::Gone => vec![],
            FaceTarget::Candidates(faces) => {
                assert!(!faces.is_empty());
                faces.clone()
            }
        })
        .collect();
    let rest: Vec<usize> = (0..p.new.part.faces.len())
        .filter(|f| !named.contains(f))
        .collect();
    assert_eq!(m.new_faces, rest);
    // The tie in words and the tie in numbers say the same, but for a body of revolution, which has
    // `axis` and no tie in words.
    match &m.alignment {
        None => assert!(p.revised.frame_tie.is_none()),
        Some(a) => {
            assert_eq!(a.unit, "mm");
            assert_eq!(
                p.revised.frame_tie.is_some(),
                a.one_of_several && a.axis.is_none()
            );
            if !a.one_of_several {
                assert!(a.alternatives.is_empty() && !a.more_alternatives && a.axis.is_none());
            }
            for motion in a.alternatives.iter().chain([&a.motion]) {
                proper(motion);
            }
            assert!(!a.alternatives.iter().any(|o| same(o, &a.motion)));
        }
    }
    p
}

/// A rotation, never a reflection: orthonormal rows, determinant 1.
fn proper(m: &Motion) {
    let [a, b, c] = m.rotation;
    let dot = |x: [f64; 3], y: [f64; 3]| (0..3).map(|i| x[i] * y[i]).sum::<f64>();
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    common::assert_near(
        [dot(a, a), dot(b, b), dot(a, b), dot(cross, c)],
        [1.0, 1.0, 0.0, 1.0],
    );
}

fn same(a: &Motion, b: &Motion) -> bool {
    (0..3).all(|i| {
        (a.translation[i] - b.translation[i]).abs() < 1e-6
            && (0..3).all(|j| (a.rotation[i][j] - b.rotation[i][j]).abs() < 1e-6)
    })
}

fn put(m: &Motion, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| (0..3).map(|j| m.rotation[i][j] * p[j]).sum::<f64>() + m.translation[i])
}

fn faces(part: &LoadedPart) -> Vec<Face> {
    describe_faces(part).unwrap()
}

/// How far each old face's centre is, put by *motion*, from its new face's: new minus old.
fn moves(p: &Pair, motion: &Motion) -> Vec<[f64; 3]> {
    let (old, new) = (faces(&p.old), faces(&p.new));
    (0..old.len())
        .map(|i| {
            let (was, now) = (&old[i], &new[p.target(i)]);
            assert_eq!(was.kind, now.kind);
            let (a, b) = (put(motion, was.centroid.unwrap()), now.centroid.unwrap());
            [0, 1, 2].map(|k| b[k] - a[k])
        })
        .collect()
}

/// Every old face lands on its new face.
fn lands(p: &Pair, motion: &Motion) {
    for (i, d) in moves(p, motion).iter().enumerate() {
        assert!(d.iter().all(|x| x.abs() < 1e-6), "old face {i}: {d:?}");
    }
}

/// The hole (a cylinder) whose centre is at x, y.
fn hole(part: &LoadedPart, x: f64, y: f64) -> usize {
    faces(part)
        .iter()
        .position(|f| {
            let c = f.centroid.unwrap();
            f.kind == "cylinder" && (c[0] - x).abs() < 1e-6 && (c[1] - y).abs() < 1e-6
        })
        .unwrap()
}

#[test]
fn a_renumbered_hole_is_followed_and_the_added_one_is_new() {
    let p = pair("revisions/hole_added.old", "revisions/hole_added.new");
    assert_eq!(p.target(7), 8);
    assert_eq!(p.matching().new_faces, [7]);
    let a = p.matching().alignment.as_ref().unwrap();
    assert!(!a.one_of_several);
    let (old, new) = (faces(&p.old), faces(&p.new));
    common::assert_near(old[7].centroid, new[8].centroid);
}

#[test]
fn a_plate_made_longer_maps_every_face_and_lists_the_other_motions() {
    let p = pair("face_map/plate", "face_map/plate_longer");
    let a = p.matching().alignment.as_ref().unwrap();
    common::assert_near(
        a.motion,
        json!({"rotation": [[1, 0, 0], [0, 1, 0], [0, 0, 1]], "translation": [-3, 0, 0]}),
    );
    assert!(a.one_of_several && !a.more_alternatives);
    assert_eq!(a.alternatives.len(), 6);
    // Under the motion taken, the hole at −10 and the −X end stay, the other hole and end are
    // 6 mm further out, and the four long faces, whose centres follow the length, 3 mm.
    let (was, moved) = (faces(&p.old), moves(&p, &a.motion));
    for (i, d) in moved.iter().enumerate() {
        let c = was[i].centroid.unwrap();
        let x = if c[0] > 1.0 {
            6.0
        } else if c[0] < -1.0 {
            0.0
        } else {
            3.0
        };
        assert!(
            (d[0] - x).abs() < 1e-6 && d[1].abs() < 1e-6 && d[2].abs() < 1e-6,
            "old face {i} at {c:?}: {d:?}"
        );
    }
}

#[test]
fn a_symmetric_plate_turned_keeps_the_file_s_frame_and_lists_the_turn() {
    let p = pair("face_map/plate", "face_map/plate_turned");
    let a = p.matching().alignment.as_ref().unwrap();
    // The turned plate fills the same space: no motion is taken, and each hole is matched to the
    // one now in its place, which the file numbers the other way round.
    lands(&p, &a.motion);
    common::assert_near(a.motion.translation, [0, 0, 0]);
    let (left, right) = (hole(&p.old, -10.0, 0.0), hole(&p.old, 10.0, 0.0));
    assert_eq!((p.target(left), p.target(right)), (right, left));
    let tie = p.revised.frame_tie.as_ref().unwrap();
    assert_eq!(tie.motion, None);
    assert_eq!(tie.alternative.as_deref(), Some("a 180° turn about Z"));
    // The turn itself is one of the others: a half turn about each axis, three in all.
    let turn = Motion {
        rotation: [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
        translation: [0.0; 3],
    };
    assert!(a.one_of_several && !a.more_alternatives);
    assert!(a.alternatives.iter().any(|m| same(m, &turn)));
    assert_eq!(a.alternatives.len(), 3);
}

#[test]
fn a_known_turn_and_move_is_given_back_in_mm_from_mm_and_inch_files() {
    for new in ["face_map/keyed_moved", "face_map/keyed_moved_in"] {
        let p = pair("face_map/keyed", new);
        let a = p.matching().alignment.as_ref().unwrap();
        common::assert_near(
            a.motion,
            json!({"rotation": [[0, -1, 0], [1, 0, 0], [0, 0, 1]], "translation": [25.4, -50.8, 12.7]}),
        );
        assert!(!a.one_of_several, "{new}");
        lands(&p, &a.motion);
    }
    // From the inch file to the mm one: the same place, whatever each file's unit.
    let p = pair("face_map/keyed_moved_in", "face_map/keyed_moved");
    common::assert_near(p.motion().translation, [0, 0, 0]);
    lands(&p, &p.motion());
}

#[test]
fn a_mirrored_part_is_never_matched_by_a_reflection() {
    // A plate drilled through is its mirror image turned over: a proper motion fits it.
    let p = pair("face_map/keyed", "face_map/keyed_mirrored");
    common::assert_near(p.motion().rotation, [[-1, 0, 0], [0, 1, 0], [0, 0, -1]]);
    lands(&p, &p.motion());
    // With a blind hole no turn does (`pair` checks that whatever is reported is proper): the hole
    // is not where any motion reported puts it.
    let p = pair("face_map/handed", "face_map/handed_mirrored");
    let blind = hole(&p.old, 8.0, -4.0);
    if let Some(a) = &p.matching().alignment {
        for m in a.alternatives.iter().chain([&a.motion]) {
            assert!(!on_a_face(&p, m, blind));
        }
    }
}

#[test]
fn no_alignment_is_null_never_the_identity() {
    let p = pair("face_map/ball", "face_map/block");
    assert_eq!(p.matching().alignment, None);
    let report = serde_json::to_value(&p.revised).unwrap();
    assert_eq!(report["alignment"], Value::Null);
    assert!(report.as_object().unwrap().contains_key("alignment"));
    assert_eq!(report["face_map"], json!({"0": null}));
    assert_eq!(report["new_faces"], json!([0, 1, 2, 3, 4, 5]));
}

/// Whether *motion* puts old face *i* on some new face: its kind, its area and its centre.
fn on_a_face(p: &Pair, motion: &Motion, i: usize) -> bool {
    let was = &faces(&p.old)[i];
    let at = put(motion, was.centroid.unwrap());
    faces(&p.new).iter().any(|now| {
        let c = now.centroid.unwrap();
        now.kind == was.kind
            && (now.area.unwrap() - was.area.unwrap()).abs() < 1e-6
            && (0..3).all(|k| (c[k] - at[k]).abs() < 1e-6)
    })
}

#[test]
fn every_alternative_is_a_whole_motion_that_fits() {
    // A square block turned 90° and moved fits eight ways. Each one listed puts every old face on
    // a new one by itself, not after the motion taken. (Off the origin, so that a rotation written
    // by columns would not.)
    let p = pair("face_map/square", "face_map/square_moved");
    let a = p.matching().alignment.as_ref().unwrap();
    lands(&p, &a.motion);
    assert!(a.one_of_several && !a.more_alternatives);
    assert_eq!(a.alternatives.len(), 7);
    for (n, m) in a.alternatives.iter().enumerate() {
        for i in 0..p.old.part.faces.len() {
            assert!(on_a_face(&p, m, i), "alternative {n}, old face {i}");
        }
        assert!(!a.alternatives[..n].iter().any(|o| same(o, m)));
    }
}

#[test]
fn a_list_known_to_lack_motions_says_so() {
    let fields = |p: &Pair| serde_json::to_value(p.matching()).unwrap()["alignment"].clone();
    // 30 turns fit the ring: the one taken and 29 others, of which quiddity lists 24.
    let p = pair("face_map/ring", "face_map/ring");
    let a = p.matching().alignment.as_ref().unwrap();
    assert!(a.one_of_several && a.more_alternatives);
    assert_eq!(a.alternatives.len(), 24);
    assert_eq!(fields(&p)["more_alternatives"], true);
    // Any turn about its axis fits the shaft.
    let p = pair("face_map/shaft", "face_map/shaft");
    let a = p.matching().alignment.as_ref().unwrap();
    assert!(a.one_of_several && a.more_alternatives);
    let axis = a.axis.unwrap();
    common::assert_near(
        [axis.point[0], axis.point[1], axis.direction[2].abs()],
        [0, 0, 1],
    );
    // Not known to lack any: the member is left out, as it is no promise.
    let p = pair("face_map/plate", "face_map/plate_longer");
    assert!(fields(&p).get("more_alternatives").is_none());
}

#[test]
fn a_pin_turned_over_lists_the_turn_that_swaps_its_ends() {
    // `frame_tie` leaves bodies of revolution out; the numbers do not.
    let p = pair("face_map/pin", "face_map/pin_over");
    let a = p.matching().alignment.as_ref().unwrap();
    lands(&p, &a.motion);
    assert!(a.one_of_several && a.more_alternatives && a.axis.is_some());
    assert!(p.revised.frame_tie.is_none());
    let over = |m: &Motion| m.rotation[2][2] * a.motion.rotation[2][2] < 0.0;
    assert!(a.alternatives.iter().any(over));
    for m in &a.alternatives {
        assert!((0..p.old.part.faces.len()).all(|i| on_a_face(&p, m, i)));
    }
}

#[test]
fn a_face_that_could_be_several_has_a_list() {
    // One hole at the centre, then two alike, 10 mm to either side: it could be either.
    let p = pair("face_map/plate_one", "face_map/plate");
    let was = hole(&p.old, 0.0, 0.0);
    let mut two = [hole(&p.new, -10.0, 0.0), hole(&p.new, 10.0, 0.0)];
    two.sort_unstable();
    let report = serde_json::to_value(&p.revised).unwrap();
    assert_eq!(report["face_map"][was.to_string()], json!(two));
    assert_eq!(report["new_faces"], json!([]));
    // A list stays one with a single entry.
    let one = serde_json::to_value(FaceTarget::Candidates(vec![4])).unwrap();
    assert_eq!(one, json!([4]));
}

/// The report with the three members taken out, which must be there.
fn without(mut report: Value) -> Value {
    for name in ["face_map", "new_faces", "alignment"] {
        report.as_object_mut().unwrap().remove(name).expect(name);
    }
    report
}

#[test]
fn a_report_not_asked_for_them_is_as_it_was() {
    for case in ["hole_added", "symmetric_tie", "plate_split"] {
        let p = pair(
            &format!("revisions/{case}.old"),
            &format!("revisions/{case}.new"),
        );
        let default = serde_json::to_string(&revision::diff(&p.old, &p.new).unwrap()).unwrap();
        let asked = without(serde_json::to_value(&p.revised).unwrap());
        assert_eq!(serde_json::to_string(&asked).unwrap(), default);
    }
}

#[test]
fn the_command_line_writes_what_the_library_gives() {
    let dir = std::env::temp_dir().join(format!("specify-face-map-{}", std::process::id()));
    let run = |old: &Path, new: &Path, flag: bool| -> Value {
        let mut command = Command::new(env!("CARGO_BIN_EXE_specify-pmi"));
        command.arg("diff").args([old, new]).arg("-o").arg(&dir);
        if flag {
            command.arg("--face-map");
        }
        let done = command.output().unwrap();
        assert!(done.status.success(), "{done:?}");
        serde_json::from_str(&std::fs::read_to_string(dir.join("report.json")).unwrap()).unwrap()
    };
    let p = pair("face_map/plate", "face_map/plate_longer");
    let (old, new) = (file("face_map/plate"), file("face_map/plate_longer"));
    let asked = run(&old, &new, true);
    assert_eq!(asked, serde_json::to_value(&p.revised).unwrap());
    assert_eq!(without(asked), run(&old, &new, false));
    // In an assembly each part in both files has its own.
    let (old, new) = (
        file("revisions/plate_turned.old"),
        file("revisions/plate_turned.new"),
    );
    let asked = run(&old, &new, true);
    for part in asked["parts"].as_array().unwrap() {
        without(part["report"].clone());
    }
    assert!(!run(&old, &new, false).to_string().contains("face_map"));
    std::fs::remove_dir_all(&dir).unwrap();
}
