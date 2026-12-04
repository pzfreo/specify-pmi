//! A drawing can choose its own units even when the STEP geometry uses millimetres.

mod common;

use serde_json::{Map, Value, json};
use specify_pmi::api;
use specify_pmi::part::load_bytes;
use specify_pmi::writer::apply::apply_bytes;

fn proposal(review: &Value, id: &str) -> Value {
    review["questions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["id"] == id)
        .unwrap()["default"]
        .clone()
}

#[test]
fn the_part_proposes_geometry_units_and_the_drawing_can_override_them() {
    let fixtures = common::fixtures();
    let mixed =
        api::analyse_file(&fixtures.join("nist/nist_ctc_03_asme1_ap242.stp.gz"), None).unwrap();
    assert_eq!(mixed["declared_length_unit"], "millimetre");
    let review = api::review(&mixed, &Map::new()).unwrap();
    assert_eq!(proposal(&review, "part.units"), "mm");

    let mut metric = api::analyse_file(&fixtures.join("parts/plate.step"), None).unwrap();
    assert_eq!(metric["declared_length_unit"], "millimetre");
    let review = api::review(&metric, &Map::new()).unwrap();
    assert_eq!(proposal(&review, "part.units"), "mm");
    assert_eq!(proposal(&review, "part.standard"), "ISO GPS");

    metric
        .as_object_mut()
        .unwrap()
        .shift_remove("declared_length_unit");
    let legacy = api::review(&metric, &Map::new()).unwrap();
    assert_eq!(proposal(&legacy, "part.units"), "mm");
    for id in ["part.units", "part.standard"] {
        assert!(!legacy["open"].as_array().unwrap().contains(&json!(id)));
    }

    let given = Map::from_iter([("part.units".into(), json!("in"))]);
    let review = api::review(&metric, &given).unwrap();
    assert_eq!(proposal(&review, "part.standard"), "ASME Y14.5-2018");
    assert_eq!(review["intent"]["part"]["units"], "in");
    assert!(review["intent"]["part"]["standard"].is_null());
}

#[test]
fn edit_lists_store_and_replace_context_without_authoring_requirements() {
    let bytes = std::fs::read(common::fixtures().join("parts/plate.step")).unwrap();
    let analyse = |bytes| api::analyse(&load_bytes("plate.step", bytes).unwrap()).unwrap();
    let before = analyse(bytes.clone());
    let write = |bytes, edit: Value| apply_bytes("plate.step", bytes, None, &edit.to_string());

    for invalid in [
        json!({"fill": {"part.units":"cm"}}),
        json!({"fill": {"part.standard":17}}),
        json!({"none": ["part.units"]}),
    ] {
        assert!(write(bytes.clone(), invalid).is_err());
    }

    let saved = write(
        bytes,
        json!({"fill": {"part.units":"in", "part.standard":"ASME Y14.5-2009"}}),
    )
    .unwrap();
    let payload = specify_pmi::resume::stored(&saved.bytes);
    assert_eq!(payload[&0]["schema"], 3);
    let after = analyse(saved.bytes.clone());
    assert_eq!(
        after["declared_length_unit"],
        before["declared_length_unit"]
    );
    for field in ["faces", "features", "dimensioning", "existing", "table"] {
        assert_eq!(after[field], before[field], "{field}");
    }
    let answers = &after["resume"]["answers"];
    assert_eq!(answers["part.units"], "in");
    assert_eq!(answers["part.standard"], "ASME Y14.5-2009");
    let review = api::review(&after, answers.as_object().unwrap()).unwrap();
    assert_eq!(review["intent"]["part"]["standard"], "ASME Y14.5-2009");

    let changed = write(
        saved.bytes,
        json!({"clear": ["part.units", "part.standard"], "fill": {"part.units":"mm"}}),
    )
    .unwrap();
    let after = analyse(changed.bytes);
    let answers = &after["resume"]["answers"];
    assert_eq!(answers["part.units"], "mm");
    assert!(answers.get("part.standard").is_none());
}
