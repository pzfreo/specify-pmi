//! Where a flat face's holes overlap, quiddity (0.7.4 on) gives no area for it: `null` in the datum
//! candidates. The part keeps its feature table, no datum is proposed on such a face, and one the
//! file already has there stays, through a save.

mod common;

use serde_json::{Map, Value, json};
use specify_pmi::api;
use specify_pmi::part::{self, LoadedPart};
use specify_pmi::rules::{DatumCandidates, Faces, default_datums};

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
    assert!(!review["questions"].as_array().unwrap().is_empty());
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
