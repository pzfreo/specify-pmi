//! A datum the file states as a group of separate coplanar faces (#474): NIST's FTC-07, FTC-10,
//! STC-07 and STC-10. A save adds requirements to such a file and keeps every one it has.

mod common;

use serde_json::{Value, json};
use specify_pmi::api;
use specify_pmi::part::{self, LoadedPart};

const FILES: [&str; 4] = [
    "nist_ftc_07_asme1_ap242-e2",
    "nist_ftc_10_asme1_ap242-e2",
    "nist_stc_07_asme1_ap242-e3",
    "nist_stc_10_asme1_ap242-e2",
];

fn load(name: &str) -> Option<LoadedPart> {
    let path = common::corpus_dir()?.join(format!("nist_ap242/{name}.stp"));
    Some(part::load(&path, Some(0)).unwrap())
}

/// What the file states, without the numbers a save gives.
fn stated(analysis: &Value) -> Vec<String> {
    let items = analysis["existing"].as_array().unwrap();
    items
        .iter()
        .map(|e| {
            let mut e = e.as_object().unwrap().clone();
            e.remove("number");
            Value::Object(e).to_string()
        })
        .collect()
}

/// Saves `edits` and gives the file's analysis before and after, having checked that everything
/// it stated is still there.
fn saved(loaded: &LoadedPart, edits: Value) -> (Value, Value) {
    let before = api::analyse(loaded).unwrap();
    let applied = common::apply_edits(loaded, edits);
    let again = part::load_bytes("saved.step", applied.bytes).unwrap();
    let after = api::analyse(&again).unwrap();
    let mut left = stated(&after);
    for item in stated(&before) {
        let at = left.iter().position(|x| *x == item);
        left.remove(at.unwrap_or_else(|| panic!("lost: {item}")));
    }
    (before, after)
}

fn state(analysis: &Value, id: &str) -> Value {
    let rows = analysis["table"]["rows"].as_array().unwrap();
    rows.iter().find(|r| r["id"] == id).unwrap()["state"].clone()
}

#[test]
fn one_requirement_is_added() {
    let Some(loaded) = load("nist_ftc_10_asme1_ap242-e2") else {
        return;
    };
    let (_, after) = saved(
        &loaded,
        json!({"accept_suggestions": ["part.surface_finish"]}),
    );
    assert_eq!(state(&after, "part.surface_finish"), "stated");
}

/// Every open suggestion at once. On STC-07 the new dimensions reuse three edges' shape aspects.
#[test]
fn every_open_suggestion_is_added() {
    for name in FILES {
        let Some(loaded) = load(name) else { return };
        let analysis = api::analyse(&loaded).unwrap();
        let open: Vec<&Value> = analysis["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["state"] == "gap" && r["open"] == true && !r["suggestion"].is_null())
            // Its frame alone writes nothing: the position beside it does.
            .filter(|r| r["kind"] != "hole.frame")
            .map(|r| &r["id"])
            .collect();
        assert!(open.len() > 30, "{name}: {}", open.len());
        let (before, after) = saved(
            &loaded,
            json!({"fill": {"part.material": "6061-T6"}, "accept_suggestions": open}),
        );
        let count = |a: &Value| a["existing"].as_array().unwrap().len();
        assert!(count(&after) > count(&before) + 25, "{name}");
    }
}
