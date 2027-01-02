//! Where a flat face's holes overlap, quiddity (0.7.4 on) gives no area for it: `null` in the datum
//! candidates. The part keeps its feature table, no datum is proposed on such a face, and one the
//! file already has there stays, through a save.

mod common;

use haecceity::pmi::{DimensionId, NoteOwner};
use serde_json::{Map, Value, json};
use specify_pmi::part::{self, LoadedPart};
use specify_pmi::rules::{self, DatumCandidates, Faces, default_datums};
use specify_pmi::{api, pmi_origin, writer};

/// The two large faces of the plate below: the only ones the overlapping holes open on.
const LARGE: [i64; 2] = [2, 4];

/// `parts/plate.step` with its second hole moved from x = 0 to x = -26, 4 mm from the first one:
/// their circles, of radius 3.3, overlap on both large faces.
fn overlapping_plate() -> LoadedPart {
    let text = std::fs::read_to_string(common::fixtures().join("parts/plate.step")).unwrap();
    let moved = text
        .replace("'',(3.3,-15.,", "'',(-22.7,-15.,")
        .replace("'',(0.,-15.,", "'',(-26.,-15.,")
        .replace("'',(50.,15.)", "'',(24.,15.)");
    assert_ne!(moved, text);
    part::load_bytes("overlapping-plate.step", moved.into_bytes()).unwrap()
}

fn rows(analysis: &Value) -> &Vec<Value> {
    analysis["table"]["rows"].as_array().unwrap()
}

fn row<'a>(analysis: &'a Value, id: &str) -> &'a Value {
    let found = rows(analysis).iter().find(|r| r["id"] == id);
    found.unwrap_or_else(|| panic!("no row {id}"))
}

/// The faces whose area quiddity withholds from the datum candidates.
fn withheld(analysis: &Value) -> Vec<i64> {
    let mut out = Vec::new();
    for plane in analysis["datum_candidates"]["planes"].as_array().unwrap() {
        let faces = plane["faces"].as_array().unwrap();
        let areas = plane["face_areas"].as_array().unwrap();
        let null = faces.iter().zip(areas).filter(|(_, area)| area.is_null());
        out.extend(null.map(|(face, _)| face.as_i64().unwrap()));
    }
    out.sort_unstable();
    out
}

#[test]
fn a_plate_with_overlapping_holes_keeps_its_feature_table() {
    let (analysis, warnings) = api::analyse_reporting(&overlapping_plate()).unwrap();
    assert_eq!(withheld(&analysis), LARGE);
    assert!(
        !warnings.iter().any(|w| w.contains("feature table")),
        "{warnings:?}"
    );
    assert!(!rows(&analysis).is_empty());
    for letter in ["datum.A", "datum.B"] {
        let suggestion = &row(&analysis, letter)["suggestion"];
        let faces = suggestion.as_array().unwrap();
        assert!(!faces.is_empty(), "{letter}");
        assert!(
            !faces.iter().any(|f| LARGE.contains(&f.as_i64().unwrap())),
            "{letter}: {suggestion}"
        );
    }
    let review = api::review(&analysis, &Map::new()).unwrap();
    let asked = review["questions"].as_array().unwrap();
    let a = asked.iter().find(|q| q["id"] == "datum.A").unwrap();
    assert!(
        a["basis"].as_str().unwrap().contains("not considered"),
        "{a}"
    );
    // The warning doesn't call the face left out: it can be chosen, and a callout lands on it.
    let told: Vec<&str> = review["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["code"] == "unmeasured_face")
        .map(|p| p["message"].as_str().unwrap())
        .collect();
    assert_eq!(told.len(), LARGE.len(), "{told:?}");
    for (message, face) in told.iter().zip(LARGE) {
        assert!(
            message.starts_with(&format!("Face {face}'s area")),
            "{message}"
        );
        assert!(message.contains("its holes overlap"), "{message}");
        assert!(!message.contains("left out"), "{message}");
    }
}

/// The five-flange sheet's base, which has no area on either side but can be meshed (the plate's
/// large faces can't), so a label can land on it.
#[test]
fn a_callout_has_an_anchor_on_a_face_without_an_area() {
    let anchors = api::anchors(&five_flanges(), &[vec![3], vec![4], vec![3, 4]]);
    for face in ["3", "4"] {
        assert!(anchors.contains_key(face), "{anchors:?}");
    }
    // Of two faces nobody knows the larger one.
    assert!(!anchors.contains_key("3,4"), "{anchors:?}");
}

fn five_flanges() -> LoadedPart {
    let path = common::fixtures().join("parts/sheet-metal/five-flanges-overlapping-holes.step.gz");
    part::load(&path, None).unwrap()
}

fn suggested_process(analysis: &Value) -> Value {
    let questions = api::questions(analysis, &Map::new()).unwrap();
    let process = questions.iter().find(|q| q.id == "part.process").unwrap();
    process.default.clone().unwrap()
}

/// The sheet's base has no area on either side, but both sides are the sheet's.
#[test]
fn a_bent_sheet_with_overlapping_holes_is_still_suggested_as_sheet_metal() {
    let mut analysis = api::analyse(&five_flanges()).unwrap();
    assert_eq!(withheld(&analysis), [3, 4]);
    assert_eq!(suggested_process(&analysis), "sheet metal");
    // Were one of them not the sheet's, nobody could say how much of the part the sheet is.
    for f in analysis["features"].as_array_mut().unwrap() {
        if f["family"] == "sheet_metal_bodies" {
            f["faces"].as_array_mut().unwrap().retain(|i| *i != 3);
        }
    }
    assert_eq!(suggested_process(&analysis), "machined");
}

/// Two public sheet-metal parts. None of their holes overlap, so the area of the largest face is
/// taken out of the analysis by hand.
#[test]
fn a_real_sheet_metal_part_keeps_its_suggestion_without_one_area() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    for name in [
        "ttt_inputs/sm-hanger",
        "planex2d_cleanroom/sheet-metal-bracket",
    ] {
        let path = corpus.join(format!("{name}.step"));
        let mut analysis = api::analyse(&part::load(&path, None).unwrap()).unwrap();
        assert_eq!(suggested_process(&analysis), "sheet metal", "{name}");
        let area = |f: &Value| f["area"].as_f64().unwrap();
        let faces = analysis["faces"].as_array_mut().unwrap();
        let largest = faces
            .iter_mut()
            .filter(|f| f["kind"] == "plane")
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .unwrap()
            .as_object_mut()
            .unwrap();
        largest.remove("area");
        largest.remove("centroid");
        largest.insert("unmeasured".into(), json!(true));
        assert_eq!(suggested_process(&analysis), "sheet metal", "{name}");
    }
}

#[test]
fn a_datum_on_a_face_without_an_area_is_written_and_stays_through_a_save() {
    let plate = overlapping_plate();
    let first = common::apply_edits(
        &plate,
        json!({"fill": {"part.material": "6061-T6", "datum.A": [LARGE[0]]}}),
    );
    let saved = part::load_bytes("overlapping-plate-saved.step", first.bytes).unwrap();
    let datum = |loaded: &LoadedPart| {
        let analysis = api::analyse(loaded).unwrap();
        let datum = row(&analysis, "datum.A");
        assert_eq!(datum["state"], "stated", "{datum}");
        assert_eq!(datum["faces"], json!([LARGE[0]]), "{datum}");
    };
    datum(&saved);
    let second = common::apply_edits(&saved, json!({"fill": {"part.surface_finish": "Ra 1.6"}}));
    datum(&part::load_bytes("overlapping-plate-again.step", second.bytes).unwrap());
}

#[test]
fn a_corpus_part_with_overlapping_holes_keeps_its_feature_table() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    let path = corpus.join("inventory_refusal/14052.step.gz");
    let (analysis, warnings) =
        api::analyse_reporting(&part::load(&path, Some(0)).unwrap()).unwrap();
    assert_eq!(withheld(&analysis), [1]);
    assert!(
        !warnings.iter().any(|w| w.contains("feature table")),
        "{warnings:?}"
    );
    assert_eq!(rows(&analysis).len(), 25);
}

/// A length from such a face is recorded along the face's own normal (z here), not along x.
#[test]
fn a_location_from_a_face_without_an_area_names_its_axis() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    let loaded = part::load(&corpus.join("inventory_refusal/14052.step.gz"), Some(0)).unwrap();
    let mut intent = rules::Intent::new(json!(loaded.binding));
    let length = json!({"kind": "location", "faces": [20, 23], "reference": [1],
        "distance": 5., "upper": 0.1, "lower": -0.1});
    intent
        .requirements
        .push(length.as_object().unwrap().clone());
    let bytes = writer::write_bytes(&loaded, &intent, Some(&Map::new()))
        .unwrap()
        .0;
    let written = part::load_bytes("14052-length.step", bytes).unwrap();
    let doc = haecceity::p21::Document::parse(written.bytes.to_vec()).unwrap();
    let read = haecceity::pmi::read(&doc, std::slice::from_ref(&written.definition)).unwrap();
    let source = pmi_origin::read(&read.parts[0], NoteOwner::Dimension(DimensionId(0))).source;
    assert_eq!(source.unwrap().parameter, "location.length.z");
}

/// Face 3 of this corpus part is flat and has no area either, but not through its holes: quiddity
/// drops every feature on such a face, and the warning says so.
#[test]
fn a_flat_face_without_an_area_for_another_reason_says_its_features_are_left_out() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    let path = corpus.join("inventory_refusal/13975.step.gz");
    let analysis = api::analyse(&part::load(&path, Some(0)).unwrap()).unwrap();
    assert_eq!(withheld(&analysis), [] as [i64; 0]);
    let review = api::review(&analysis, &Map::new()).unwrap();
    let told: Vec<&Value> = review["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["code"] == "unmeasured_face")
        .collect();
    let of_face = told.iter().find(|p| p["faces"] == json!([3])).unwrap();
    let message = of_face["message"].as_str().unwrap();
    assert!(
        message.contains("every feature on it is left out"),
        "{message}"
    );
    assert!(message.contains("you can choose it"), "{message}");
}

/// A flat face without an area that the kernel splits into regions keeps its features (whether or
/// not a feature's defining faces include it): the warning must not say every feature on it is
/// left out.
#[test]
fn a_flat_face_split_into_regions_does_not_say_its_features_are_left_out() {
    for (file, face) in [
        ("blind_hole_level_with_step.step.gz", 6usize),
        ("open_pocket_with_post.step.gz", 2usize),
    ] {
        let path = common::fixtures().join("wall_sizes").join(file);
        let loaded = part::load(&path, None).unwrap();
        assert!(
            !loaded.part.face_has_hole_overlap(face),
            "{file}: face {face} has hole overlap"
        );
        let (analysis, warnings) = api::analyse_reporting(&loaded).unwrap();
        assert!(
            !analysis["features"].as_array().unwrap().is_empty(),
            "{file}: expected recognised features"
        );
        let expected = format!(
            "face {face}'s area and centroid cannot be computed: it is not proposed as a datum, but you can choose it"
        );
        assert!(
            warnings.iter().any(|w| w == &expected),
            "{file}: {warnings:?}"
        );
        let finding = analysis["unmeasured_faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["face"] == json!(face))
            .unwrap_or_else(|| panic!("{file}: no unmeasured_faces entry for face {face}"));
        assert_eq!(finding["detail"], expected, "{file}");
        let review = api::review(&analysis, &Map::new()).unwrap();
        let of_face = review["problems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["code"] == "unmeasured_face" && p["faces"] == json!([face]))
            .unwrap_or_else(|| panic!("{file}: no unmeasured_face problem for face {face}"));
        assert_eq!(
            of_face["message"],
            format!(
                "Face {face}'s area and centroid cannot be computed: it is not proposed as a datum, but you can choose it."
            ),
            "{file}"
        );
    }
}

/// With no area on any plane there is no datum to propose, and no error.
#[test]
fn planes_without_areas_propose_no_datum() {
    let faces = Faces::from_values(&[json!({"id": 0, "kind": "plane", "unmeasured": true,
        "direction": [0, 0, 1], "plane": {"normal": [0, 0, 1], "point": [0, 0, 0]}})])
    .unwrap();
    let candidates: DatumCandidates = serde_json::from_value(json!({
        "planes": [{"faces": [0], "face_areas": [null], "normal": [0, 0, 1], "area": null}]
    }))
    .unwrap();
    assert_eq!(
        default_datums(&candidates, &faces, false).unwrap(),
        (vec![], vec![], vec![])
    );
}
