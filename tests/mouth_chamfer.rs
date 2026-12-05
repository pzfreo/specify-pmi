//! A hole's mouth chamfer (quiddity 0.7.1, #464) is written in a countersink's form: the
//! mouth's diameter and the cone's included angle, on the chamfer's cones (Paul, 4 Dec 2026;
//! CAx-IF PMI v4.1 §5.1.9). The corpus's flanged spool has a pattern of six ⌀10 holes, each with
//! a 1.0 × 45° chamfer: ⌀12 × 90°.

mod common;

use serde_json::{Map, Value, json};
use specify_pmi::part::{LoadedPart, load, load_bytes};
use specify_pmi::{api, writer};

/// Every planned requirement accepted, as a save of the defaults writes them.
fn saved(part: &LoadedPart) -> (Vec<u8>, LoadedPart) {
    let analysis = api::analyse(part).unwrap();
    let given: Map<String, Value> = json!({"part.material": "Steel"})
        .as_object()
        .unwrap()
        .clone();
    let intent = api::apply(&analysis, &given, true).unwrap();
    let (bytes, _) = writer::write_bytes(part, &intent, Some(&given)).unwrap();
    (bytes.clone(), load_bytes("saved.step", bytes).unwrap())
}

fn existing(part: &LoadedPart) -> Vec<Value> {
    api::analyse(part).unwrap()["existing"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn a_mouth_chamfer_is_written_as_its_mouth_diameter_and_included_angle_on_its_cones() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    let spool = load(&corpus.join("cadgenbench/flanged_spool_132.step"), None).unwrap();
    let cones: Vec<u64> = api::analyse(&spool).unwrap()["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "cone")
        .map(|f| f["id"].as_u64().unwrap())
        .collect();
    let (bytes, out) = saved(&spool);
    let read = existing(&out);
    let on_cones = |e: &&Value| {
        let faces: Vec<u64> = e["faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_u64().unwrap())
            .collect();
        !faces.is_empty() && faces.iter().all(|f| cones.contains(f))
    };
    let chamfer: Vec<&Value> = read.iter().filter(on_cones).collect();
    assert_eq!(chamfer.len(), 2, "{chamfer:#?}");
    let of = |t: &str| {
        chamfer
            .iter()
            .find(|e| e["type"] == t)
            .unwrap_or_else(|| panic!("no {t}: {chamfer:#?}"))
    };
    // ⌀10 + 2 × 1.0, and 180° − 2 × 45°, on the six holes' cones.
    assert!(common::near(
        of("Size_Diameter")["value"].as_f64().unwrap(),
        12.0
    ));
    assert!(common::near(
        of("Size_Angular")["value"].as_f64().unwrap(),
        90.0
    ));
    assert_eq!(of("Size_Diameter")["faces"].as_array().unwrap().len(), 6);
    assert_eq!(of("Size_Diameter")["faces"], of("Size_Angular")["faces"]);
    // Nothing of it is written on the bores, nor as a curve length.
    assert!(
        read.iter().all(|e| e["type"] != "Size_CurveLength"),
        "{read:#?}"
    );
    // The file passes quiddity's schema and rule check.
    let checked = quiddity::file_api::validate(bytes).unwrap();
    assert_eq!(checked["valid"], true, "{checked:#}");
    // Saved again, the chamfer is the file's: not planned and written a second time.
    let (_, again) = saved(&out);
    let twice: Vec<Value> = existing(&again)
        .into_iter()
        .filter(|e| on_cones(&e))
        .collect();
    assert_eq!(twice.len(), 2, "{twice:#?}");
}

/// Saved through an edit list (as `write` does), accepting the holes' function and the general
/// tolerance writes their mouth chamfer too: the chamfer's rows are on its cones, not the bore's faces, and
/// were dropped without a word before they were owned through the hole's own faces.
#[test]
fn accepting_a_holes_function_in_an_edit_list_writes_its_mouth_chamfer() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    let spool = load(&corpus.join("cadgenbench/flanged_spool_132.step"), None).unwrap();
    let function = "hole.function:hole_patterns.bolt_circle:0.16.17.18.20.21";
    let list = specify_pmi::edits::parse_value(json!({
        "fill": {"part.material": "Steel"},
        "accept_suggestions": [function, "part.general_tolerance"],
    }))
    .unwrap();
    let applied = specify_pmi::writer::apply::apply(&spool, &list).unwrap();
    let out = load_bytes("saved.step", applied.bytes.clone()).unwrap();
    let read = existing(&out);
    let near = |t: &str, v: f64| {
        read.iter()
            .any(|e| e["type"] == t && e["value"].as_f64().is_some_and(|x| common::near(x, v)))
    };
    assert!(near("Size_Diameter", 12.0), "{read:#?}");
    assert!(near("Size_Angular", 90.0), "{read:#?}");
    // Reopened, the chamfer is stated on its holes' function row, not left as other PMI in
    // the file.
    let table = &api::analyse(&out).unwrap()["table"];
    let row = table["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == function)
        .unwrap();
    let text = row["value"].as_str().unwrap_or_default();
    assert!(text.contains("⌀12") && text.contains("90°"), "{row:#}");
    let other: Vec<&str> = table["file_pmi"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect();
    assert!(
        !other.iter().any(|t| t.contains("⌀12") || t.contains("90°")),
        "{other:?}"
    );
}
