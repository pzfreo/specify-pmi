//! A requirement's faces in a revision (#408): a datum's face trimmed, moved or replaced, a
//! requirement whose own face or reference face moved, and a requirement removed each make the
//! verdict `decide`, and the report names the face, the datum on it and what rests on it.
//! The block (`tests/fixtures/revisions/datum_faces.py`) has unequal holes, so only the identity
//! fits it and the tests are about the faces, not the alignment. Faces of `datum_faces.old`:
//! 0 the −X end, 1 the front, 2 the top, 4 the bottom.

use serde_json::{Map, Value, json};
use specify_pmi::part::{LoadedPart, load, load_bytes};
use specify_pmi::revision::{Revised, diff};
use std::path::Path;

fn revision(name: &str) -> LoadedPart {
    load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/revisions/datum_faces.{name}.step.gz"
        )),
        None,
    )
    .unwrap()
}

/// *part* with exactly *answers* written (no defaults), as the editor's Save writes them.
fn written(part: &LoadedPart, answers: Value) -> LoadedPart {
    let answers: Map<String, Value> = answers.as_object().unwrap().clone();
    let analysis = specify_pmi::api::analyse(part).unwrap();
    let intent = specify_pmi::api::preview(&analysis, &answers).unwrap();
    let bytes = specify_pmi::writer::write_bytes(part, &intent, Some(&answers))
        .unwrap()
        .0;
    load_bytes("written.step", bytes).unwrap()
}

/// The index of *part*'s plane facing *normal* whose centroid is nearest *near*.
fn plane(part: &LoadedPart, normal: [f64; 3], near: [f64; 3]) -> usize {
    let analysis = specify_pmi::api::analyse(part).unwrap();
    analysis["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "plane")
        .filter(|f| {
            let d: Vec<f64> = f["direction"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect();
            (0..3).map(|i| d[i] * normal[i]).sum::<f64>() > 0.9
        })
        .min_by(|a, b| {
            let dist = |f: &Value| -> f64 {
                (0..3)
                    .map(|i| (f["centroid"][i].as_f64().unwrap() - near[i]).powi(2))
                    .sum()
            };
            dist(a).total_cmp(&dist(b))
        })
        .unwrap()["id"]
        .as_u64()
        .unwrap() as usize
}

const DOWN: [f64; 3] = [0.0, 0.0, -1.0];
const UP: [f64; 3] = [0.0, 0.0, 1.0];

/// Datum A on the bottom and the top parallel to it.
fn datum_a(part: &LoadedPart, bottom: usize) -> LoadedPart {
    let top = plane(part, UP, [50.0, 30.0, 12.0]);
    written(
        part,
        json!({
            "datum.A": [bottom],
            "extra.1": {"kind": "parallelism", "faces": [top], "datums": ["A"], "value": "0.05"},
        }),
    )
}

fn old_with_datum_a() -> LoadedPart {
    let old = revision("old");
    datum_a(&old, 4)
}

fn checked(r: &Revised) -> Vec<&str> {
    r.check.iter().map(|c| c.requirement.as_str()).collect()
}

fn report(r: &Revised) -> String {
    r.markdown("block", None)
}

#[test]
fn the_same_file_twice_has_nothing_to_check() {
    let old = old_with_datum_a();
    let r = diff(&old, &old).unwrap();
    assert_eq!(r.verdict, "ok", "{}", report(&r));
    assert!(r.check.is_empty(), "{:?}", checked(&r));
}

#[test]
fn a_trimmed_datum_face_is_decided_and_named_with_its_area() {
    // Paul (3 Dec): a trimmed datum face is always `decide`.
    let new = revision("trimmed");
    let bottom = plane(&new, DOWN, [50.0, 30.0, 0.0]);
    let r = diff(&old_with_datum_a(), &datum_a(&new, bottom)).unwrap();
    let md = report(&r);
    assert_eq!(r.verdict, "decide", "{md}");
    assert!(checked(&r).iter().any(|c| c.contains('∥')), "{md}");
    assert!(md.contains("datum A"), "{md}");
    assert!(md.contains("trimmed"), "{md}");
    assert!(md.contains("5921.46 → 5696.46 mm²"), "{md}");
}

#[test]
fn a_moved_datum_face_is_decided_with_what_cites_it() {
    let new = revision("moved");
    let bottom = plane(&new, DOWN, [50.0, 30.0, -2.0]);
    let r = diff(&old_with_datum_a(), &datum_a(&new, bottom)).unwrap();
    let md = report(&r);
    assert_eq!(r.verdict, "decide", "{md}");
    assert!(checked(&r).iter().any(|c| c.contains('∥')), "{md}");
    assert!(md.contains("datum A"), "{md}");
    assert!(md.contains("moved 2 mm"), "{md}");
}

#[test]
fn a_replaced_datum_face_is_decided_with_what_cites_it() {
    // The bottom become a shallow V; A stated on its −X half.
    let new = revision("replaced");
    let half = plane(&new, [-0.17, 0.0, -0.98], [25.0, 30.0, -4.4]);
    let r = diff(&old_with_datum_a(), &datum_a(&new, half)).unwrap();
    let md = report(&r);
    assert_eq!(r.verdict, "decide", "{md}");
    assert!(checked(&r).iter().any(|c| c.contains('∥')), "{md}");
    assert!(md.contains("datum A"), "{md}");
}

#[test]
fn a_datum_removed_with_its_face_is_decided() {
    let r = diff(&old_with_datum_a(), &revision("replaced")).unwrap();
    let md = report(&r);
    assert_eq!(r.verdict, "decide", "{md}");
    assert!(
        r.pmi
            .items
            .iter()
            .any(|i| i.class == "removed" && i.kind == "datum"),
        "{md}"
    );
}

#[test]
fn a_flatness_on_a_plain_face_that_moved_is_to_check() {
    let flat = |part: &LoadedPart, z: f64| {
        let top = plane(part, UP, [50.0, 30.0, z]);
        written(
            part,
            json!({"extra.1": {"kind": "flatness", "faces": [top], "value": "0.05"}}),
        )
    };
    let (old, new) = (revision("old"), revision("top_moved"));
    let r = diff(&flat(&old, 10.0), &flat(&new, 12.0)).unwrap();
    let md = report(&r);
    assert_eq!(r.verdict, "decide", "{md}");
    assert!(checked(&r).iter().any(|c| c.contains('⏥')), "{md}");
    assert!(md.contains("face 2"), "{md}");
}

/// Datums A (bottom), B (front) and C (−X end), and the Ø6 hole located from C and B.
fn located(part: &LoadedPart, x: &str, y: Option<&str>) -> LoadedPart {
    let mut answers = json!({
        "datum.A": [plane(part, DOWN, [50.0, 30.0, 0.0])],
        "datum.B": [plane(part, [0.0, -1.0, 0.0], [50.0, 0.0, 5.0])],
        "datum.C": [plane(part, [-1.0, 0.0, 0.0], [0.0, 30.0, 5.0])],
        "location:holes:0-6": x,
    });
    if let Some(y) = y {
        answers["location:holes:1-6"] = json!(y);
    }
    written(part, answers)
}

#[test]
fn a_location_measured_from_a_face_that_moved_is_to_check() {
    // The −X end 2 mm further out; the hole stays at X 20, so 20 from C becomes 22.
    let (old, new) = (revision("old"), revision("end_moved"));
    let r = diff(
        &located(&old, "20 ±0.2 from C", Some("15 ±0.2 from B")),
        &located(&new, "22 ±0.2 from C", Some("15 ±0.2 from B")),
    )
    .unwrap();
    let md = report(&r);
    assert_eq!(r.verdict, "decide", "{md}");
    assert!(checked(&r).iter().any(|c| c.contains("22")), "{md}");
    assert!(md.contains("datum C"), "{md}");
}

#[test]
fn a_removed_requirement_is_decided() {
    let old = revision("old");
    let r = diff(
        &located(&old, "20 ±0.2 from C", Some("15 ±0.2 from B")),
        &located(&old, "20 ±0.2 from C", None),
    )
    .unwrap();
    let md = report(&r);
    assert!(r.pmi.items.iter().any(|i| i.class == "removed"), "{md}");
    assert_eq!(r.verdict, "decide", "{md}");
}

// Carry follows the same rules (#408): a requirement it carries onto a face that changed, or
// citing a datum whose face changed, is carried and listed to check.

fn carried(old: &LoadedPart, new: &LoadedPart) -> specify_pmi::carry::Report {
    let file = |p: &LoadedPart| {
        specify_pmi::part::File::of_bytes(Path::new("part.step"), p.bytes.to_vec()).unwrap()
    };
    specify_pmi::carry::carry(&file(old), &file(new))
        .unwrap()
        .report
}

fn to_check<'a>(r: &'a specify_pmi::carry::Report, id: &str) -> &'a str {
    r.to_check
        .iter()
        .find(|c| c.old == id)
        .and_then(|c| c.check.as_deref())
        .unwrap_or_else(|| panic!("{id} not to check: {}", r.markdown()))
}

fn only_datum_a(part: &LoadedPart) -> LoadedPart {
    written(
        part,
        json!({"datum.A": [plane(part, DOWN, [50.0, 30.0, 0.0])]}),
    )
}

#[test]
fn carry_onto_the_same_block_has_nothing_to_check() {
    let old = only_datum_a(&revision("old"));
    let r = carried(&old, &revision("old"));
    assert_eq!(r.verdict(), "ok", "{}", r.markdown());
}

#[test]
fn carry_lists_a_datum_whose_face_moved_to_check() {
    let r = carried(&only_datum_a(&revision("old")), &revision("moved"));
    assert_eq!(r.verdict(), "decide", "{}", r.markdown());
    assert!(
        to_check(&r, "datum.A").contains("moved 2 mm"),
        "{}",
        r.markdown()
    );
}

#[test]
fn carry_lists_a_datum_whose_face_was_trimmed_to_check() {
    let r = carried(&only_datum_a(&revision("old")), &revision("trimmed"));
    assert_eq!(r.verdict(), "decide", "{}", r.markdown());
    let why = to_check(&r, "datum.A");
    assert!(
        why.contains("trimmed") && why.contains("5921.46 → 5696.46 mm²"),
        "{why}"
    );
}

#[test]
fn carry_lists_a_location_measured_from_a_face_that_moved_to_check() {
    let old = located(&revision("old"), "20 ±0.2 from C", Some("15 ±0.2 from B"));
    let r = carried(&old, &revision("end_moved"));
    assert_eq!(r.verdict(), "decide", "{}", r.markdown());
    assert!(
        to_check(&r, "datum.C").contains("moved 2 mm"),
        "{}",
        r.markdown()
    );
    // 20 from C is 22 on the new block, which the old file's 20 can't state: not carried.
    assert!(
        r.not_carried.iter().any(|n| n.text.contains("20")),
        "{}",
        r.markdown()
    );
    // 15 from B, whose face grew with the block, is carried and checked.
    assert!(
        to_check(&r, "location:holes:1-6").contains("face 1 (datum B) extended"),
        "{}",
        r.markdown()
    );
}

#[test]
fn an_untouched_datum_face_in_an_unaligned_pair_is_not_a_change() {
    // `pocket_moved` aligns no motion (quiddity marks its carried faces `trimmed`, the same
    // surface in the same place); the bottom face, datum A here, is untouched.
    let pair = |which: &str| {
        load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "tests/fixtures/revisions/pocket_moved.{which}.step.gz"
            )),
            None,
        )
        .unwrap()
    };
    let (old, new) = (pair("old"), pair("new"));
    let (old, new) = (
        written(
            &old,
            json!({"datum.A": [plane(&old, DOWN, [50.0, 30.0, 0.0])]}),
        ),
        written(
            &new,
            json!({"datum.A": [plane(&new, DOWN, [50.0, 30.0, 0.0])]}),
        ),
    );
    let r = diff(&old, &new).unwrap();
    // Still unaligned, or this no longer tests the unaligned case.
    assert!(!r.correspondence.as_ref().unwrap().alignment.found);
    assert!(r.check.iter().all(|c| c.face.is_none()), "{}", report(&r));
    let r = carried(&old, &pair("new"));
    assert!(
        r.to_check.iter().all(|c| c.old != "datum.A"),
        "{}",
        r.markdown()
    );
}
