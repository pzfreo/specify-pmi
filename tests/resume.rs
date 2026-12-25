//! Answers stored in a written file and resumed from it: specify-core's `tests/test_resume.py`,
//! the cross-engine forms (Python's stored answers read here, this port's read by Python's
//! pattern), the fingerprint's JSON text, and a Python-written file rewritten by replace.

mod common;

use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use specify_pmi::part::load;
use specify_pmi::pyjson;
use specify_pmi::resume::{self, answers_for, fingerprint, fingerprint_of, fingerprint_v1, stored};
use specify_pmi::rules::{Intent, apply_with_defaults};
use specify_pmi::writer::write;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("specify-pmi-resume-tests")
        .join(format!("{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture(name: &str) -> PathBuf {
    common::fixtures()
        .join("parts")
        .join(format!("{name}.step"))
}

fn analysis(case: &str) -> Value {
    common::case(case)
        .artifact("analysis")
        .expect("a captured analysis")
}

fn apply(analysis: &Value, given: Value) -> Intent {
    apply_with_defaults(analysis, given.as_object().unwrap(), true).expect("an intent")
}

#[test]
fn long_saved_answers_resume_from_ordered_text_chunks() {
    let loaded = load(&fixture("plate"), None).unwrap();
    let analysis = specify_pmi::api::analyse(&loaded).unwrap();
    let given = json!({"part.material":"steel", "part.notes":["Keep dry. ".repeat(1000)]});
    let intent = apply(&analysis, given.clone());
    let (bytes, _) =
        specify_pmi::writer::write_bytes(&loaded, &intent, Some(given.as_object().unwrap()))
            .unwrap();
    let back = specify_pmi::part::load_bytes("chunked.step", bytes.clone()).unwrap();
    // ADR P11: the long note is the file's PMI, not a stored answer.
    assert_eq!(
        answers_for(&back).unwrap(),
        Some(specify_pmi::feature_table::storable(
            given.as_object().unwrap()
        ))
    );
    assert!(String::from_utf8_lossy(&bytes).contains("haecceity text chunk/1"));
    let resumed = specify_pmi::api::analyse(&back).unwrap();
    let intent = apply(&resumed, given.clone());
    let (again, _) =
        specify_pmi::writer::write_bytes(&back, &intent, Some(given.as_object().unwrap())).unwrap();
    assert_eq!(
        again, bytes,
        "unchanged chunked answers must resave without drift"
    );
}

// --- test_resume.py --------------------------------------------------------------------------

fn feature(analysis: &Value, family: &str, diameter: f64) -> String {
    analysis["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["family"] == family && f["record"]["diameter"].as_f64() == Some(diameter))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn flat(path: &Path) -> String {
    let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
    Regex::new(r"\s*\n\s*")
        .unwrap()
        .replace_all(&text, " ")
        .into_owned()
}

/// Counts of what a written file holds, as Python's `_counts` (`saved` counts the stored
/// answers' items).
fn counts(path: &Path) -> (usize, usize, usize) {
    let text = flat(path);
    let n = |pattern: &str| Regex::new(pattern).unwrap().find_iter(&text).count();
    (
        n(r"= ?DATUM\("),
        n(r"POSITION_TOLERANCE"),
        n(r"DESCRIPTIVE_REPRESENTATION_ITEM\('pmi-assist answers'"),
    )
}

// test_resume.py::test_a_written_file_resumes_its_answers_and_is_rewritten_not_added_to, to
// ADR P11: the stored answers are those that leave no PMI behind, and a save with the same
// answers adds nothing: equal counts, one answers payload, the same bytes.
#[test]
fn a_written_file_resumes_its_answers_and_is_rewritten_not_added_to() {
    let dir = temp("resume");
    let pin = load(&fixture("pin"), None).unwrap();
    let base = specify_pmi::api::analyse(&pin).unwrap();
    let knurl = feature(&base, "turned_steps", 10.0);
    let given = json!({
        "part.material": "brass",
        format!("diameter.fit:{knurl}"): "knurl:straight",
        "part.coating": "None (as machined)",
    });
    let first = dir.join("first.step");
    write(
        &pin,
        &apply(&base, given.clone()),
        &first,
        given.as_object(),
    )
    .unwrap();
    let loaded = load(&first, None).unwrap();
    let storable = specify_pmi::feature_table::storable(given.as_object().unwrap());
    assert_eq!(answers_for(&loaded).unwrap(), Some(storable.clone()));
    let again = specify_pmi::api::analyse(&loaded).unwrap();
    assert!(again["resume"].get("conflicts").is_none());
    assert_eq!(again["resume"]["answers"], json!(storable));

    let second = dir.join("second.step");
    write(
        &loaded,
        &apply(&again, given.clone()),
        &second,
        given.as_object(),
    )
    .unwrap();
    assert_eq!(counts(&first), counts(&second));
    assert_eq!(counts(&second).2, 1);
    assert_eq!(
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap()
    );
}

// A file Python wrote (schema 1, Python's own PROPERTY_DEFINITION form) is written again:
// its payload is replaced by one schema-3 payload (Quiddity fingerprints), not kept beside it.
#[test]
fn a_python_written_files_schema_one_payload_is_replaced_not_duplicated() {
    let dir = temp("python-written");
    let written = common::case("parts/plate").written_step().unwrap();
    let text = std::fs::read_to_string(&written).unwrap();
    let ours = fingerprint_v1(&load(&fixture("plate"), None).unwrap()).unwrap();
    let mut payload = Value::Object(stored(text.as_bytes()).remove(&0).unwrap());
    assert_eq!(payload["schema"], json!(1));
    payload["faces"] = json!(ours);
    let pattern = Regex::new(r"('pmi-assist answers',')[A-Za-z0-9+/=]*'").unwrap();
    let patched = dir.join("python.step");
    std::fs::write(
        &patched,
        pattern
            .replace(
                &text,
                format!("${{1}}{}'", resume::encode(&payload)).as_str(),
            )
            .as_ref(),
    )
    .unwrap();
    let loaded = load(&patched, None).unwrap();
    let given = json!({"part.coating": "None (as machined)"});
    let base = specify_pmi::api::analyse(&loaded).unwrap();
    let out = dir.join("out.step");
    write(
        &loaded,
        &apply(&base, given.clone()),
        &out,
        given.as_object(),
    )
    .unwrap();
    let after = flat(&out);
    assert!(!after.contains("PROPERTY_DEFINITION('pmi-assist answers','schema 1'"));
    let item_count = after
        .matches("DESCRIPTIVE_REPRESENTATION_ITEM('pmi-assist answers'")
        .count()
        + after
            .matches("COMPOUND_REPRESENTATION_ITEM('pmi-assist answers'")
            .count();
    assert_eq!(item_count, 1);
    let back = load(&out, None).unwrap();
    let rewritten = &stored(&back.bytes)[&0];
    assert_eq!(rewritten["schema"], json!(3));
    assert!(rewritten["geometry"].is_object());
    assert!(rewritten.get("faces").is_none());
    assert_eq!(
        answers_for(&back).unwrap(),
        Some(specify_pmi::feature_table::storable(
            given.as_object().unwrap()
        ))
    );
}

// test_resume.py::test_without_answers_nothing_is_stored
#[test]
fn without_answers_nothing_is_stored() {
    let dir = temp("noanswers");
    let analysis = analysis("parts/pin");
    let out = dir.join("plain.step");
    let pin = load(&fixture("pin"), None).unwrap();
    write(
        &pin,
        &apply(&analysis, json!({"part.material": "brass"})),
        &out,
        None,
    )
    .unwrap();
    assert!(stored(&std::fs::read(&out).unwrap()).is_empty());
    assert!(answers_for(&load(&out, None).unwrap()).unwrap().is_none());
}

// test_resume.py::test_answers_for_other_faces_are_not_resumed
#[test]
fn answers_for_other_faces_are_not_resumed() {
    let dir = temp("forged");
    let analysis = analysis("parts/pin");
    let given = json!({"part.material": "brass"});
    let out = dir.join("x.step");
    let pin = load(&fixture("pin"), None).unwrap();
    write(
        &pin,
        &apply(&analysis, given.clone()),
        &out,
        given.as_object(),
    )
    .unwrap();
    let raw = std::fs::read(&out).unwrap();
    // Both a forged legacy schema 2 hash and a mutated schema 3 geometry fail to resume
    // and are reported (never silently dropped).
    for mutate in [
        Box::new(|p: &mut Value| {
            p["schema"] = json!(2);
            p.as_object_mut().unwrap().remove("geometry");
            p["faces"] = json!("0".repeat(64));
        }) as Box<dyn Fn(&mut Value)>,
        Box::new(|p: &mut Value| {
            p["geometry"]["faces"][0]["centroid"][0] = json!(9999.0);
        }),
    ] {
        let mut payload = Value::Object(stored(&raw).remove(&0).unwrap());
        mutate(&mut payload);
        let changed = with_payload_bytes(&raw, &payload);
        std::fs::write(&out, &changed).unwrap();
        assert!(stored(&changed).contains_key(&0));
        let back = load(&out, None).unwrap();
        assert!(answers_for(&back).unwrap().is_none());
        let (a, warnings) = specify_pmi::api::analyse_reporting(&back).unwrap();
        assert!(a.get("resume").is_none());
        assert_eq!(
            a["resume_warning"].as_str(),
            Some(resume::NOT_REUSED_MESSAGE)
        );
        assert!(warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE));
    }
}

// A small part's stored item fits in a single DESCRIPTIVE_REPRESENTATION_ITEM matching
// Python's pattern; larger payloads use haecceity's ordered text chunks, read by `stored`.
#[test]
fn the_stored_item_is_the_one_pythons_pattern_reads() {
    let dir = temp("pattern");
    let analysis = analysis("parts/pin");
    let given = json!({"part.material": "steel"});
    let out = dir.join("x.step");
    let pin = load(&fixture("pin"), None).unwrap();
    write(
        &pin,
        &apply(&analysis, given.clone()),
        &out,
        given.as_object(),
    )
    .unwrap();
    // resume.py's _SAVED, over the text with line breaks removed.
    let text = Regex::new(r"\s*\n\s*")
        .unwrap()
        .replace_all(&std::fs::read_to_string(&out).unwrap(), "")
        .into_owned();
    let saved = Regex::new(
        r"DESCRIPTIVE_REPRESENTATION_ITEM\(\s*'pmi-assist answers'\s*,\s*'([A-Za-z0-9+/=]*)'\s*\)",
    )
    .unwrap();
    let found: Vec<_> = saved.captures_iter(&text).collect();
    assert_eq!(found.len(), 1);
    let payload = stored(text.as_bytes()).remove(&0).unwrap();
    assert_eq!(found[0][1], resume::encode(&Value::Object(payload)));
}

// --- the fingerprint, across engines ---------------------------------------------------------------

/// The plate's faces as Python's `describe_faces` gives them (kind, centroid rounded to 3
/// decimals: `round(c, 3)` of OpenCascade's centroids, signs of zero included), and the
/// fingerprint Python stored for them in the file it wrote (`parts/plate/written.step.gz`).
const PYTHON_PLATE: &str = r#"[["plane", [-50.0, -0.0, -0.0]], ["plane", [0.0, -30.0, -0.0]], ["plane", [-0.109, -0.0, 5.0]], ["plane", [0.0, 30.0, -0.0]], ["plane", [-0.109, -0.0, -5.0]], ["plane", [50.0, -0.0, -0.0]], ["cylinder", [-30.0, -15.0, -0.0]], ["cylinder", [0.0, -15.0, -0.0]], ["cylinder", [30.0, -15.0, -0.0]], ["cylinder", [0.0, 0.0, -0.0]], ["cylinder", [-30.0, 15.0, -0.0]], ["cylinder", [0.0, 15.0, -0.0]], ["cylinder", [45.0, -0.0, -0.0]], ["cylinder", [30.0, 15.0, -0.0]]]"#;

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// The fingerprint hashes Python's exact `json.dumps` text: given Python's faces, pyjson writes
// the text Python hashed.
#[test]
fn the_fingerprint_text_is_pythons() {
    let faces: Value = serde_json::from_str(PYTHON_PLATE).unwrap();
    assert_eq!(pyjson::dumps(&faces), PYTHON_PLATE);
    let written = common::case("parts/plate").written_step().unwrap();
    let payload = stored(&std::fs::read(&written).unwrap())
        .remove(&0)
        .unwrap();
    assert_eq!(payload["faces"], json!(sha(PYTHON_PLATE)));
}

// Python's stored answers are read in Python's form, in every file Python wrote.
#[test]
fn pythons_stored_answers_are_read() {
    for case in common::cases() {
        if case.part().is_some() {
            continue;
        }
        let (Some(written), Some(Value::Array(back))) =
            (case.written_step(), case.artifact("readback"))
        else {
            continue;
        };
        let found = stored(&std::fs::read(&written).unwrap());
        for (k, python) in back.iter().enumerate() {
            if python["resume"].is_object() {
                assert_eq!(
                    found.get(&k).map(|p| &p["answers"]),
                    Some(&python["resume"]),
                    "{} part {k}",
                    case.name
                );
            }
        }
    }
}

// Why a schema 1 file Python wrote does not resume here (known difference, Q14): its payload is
// read and its face count matches, but its fingerprint is of OpenCascade's centroids, whose
// zero components carry OpenCascade's signs; the Rust engine's centroids round to the same
// numbers with other signs of zero.
#[test]
fn a_python_fingerprint_differs_only_in_signs_of_zero() {
    let loaded = load(&fixture("plate"), None).unwrap();
    let ours = fingerprint_v1(&loaded).unwrap();
    assert_ne!(ours, sha(PYTHON_PLATE));
    let python: Value = serde_json::from_str(PYTHON_PLATE).unwrap();
    // Each centroid as computed, not rounded: it must round to Python's three places, so it is
    // within half that last place of them (#320: a computed value on a rounding tie can round
    // either way by platform).
    let rust: Vec<Value> = specify_pmi::features::describe_faces(&loaded)
        .unwrap()
        .iter()
        .map(|f| json!([f.kind, f.centroid.unwrap()]))
        .collect();
    let python = python.as_array().unwrap();
    assert_eq!(python.len(), rust.len());
    for (p, r) in python.iter().zip(&rust) {
        assert_eq!(p[0], r[0]);
        for (a, b) in p[1]
            .as_array()
            .unwrap()
            .iter()
            .zip(r[1].as_array().unwrap())
        {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= 0.5e-3 + common::NEAR, "{p} {r}"); // -0.0 == 0.0
        }
    }
    let written = common::case("parts/plate").written_step().unwrap();
    let back = load(&written, None).unwrap();
    let payload = stored(&back.bytes).remove(&0).unwrap();
    assert_eq!(payload["face_count"], json!(back.binding.face_count));
    assert!(answers_for(&back).unwrap().is_none());
}

// --- schema 2 (Q14) --------------------------------------------------------------------------

/// A file the writer wrote for the plate with `given` stored, and its text.
fn written_plate(dir: &Path, given: &Value) -> (PathBuf, String) {
    let out = dir.join("plate.step");
    let plate = load(&fixture("plate"), None).unwrap();
    write(
        &plate,
        &apply(&analysis("parts/plate"), given.clone()),
        &out,
        given.as_object(),
    )
    .unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    (out, text)
}

/// Replace the stored `pmi-assist answers` item in STEP bytes (single item or chunked compound)
/// with `payload`.
fn with_payload_bytes(bytes: &[u8], payload: &Value) -> Vec<u8> {
    let doc = haecceity::p21::Document::parse(bytes.to_vec()).unwrap();
    let mut edit = haecceity::p21::Edit::new();
    let mut replaced = 0;
    for id in doc.ids() {
        let Some(haecceity::p21::RawEntity::Simple {
            name, attributes, ..
        }) = doc.get(id)
        else {
            continue;
        };
        if (name == "DESCRIPTIVE_REPRESENTATION_ITEM" || name == "COMPOUND_REPRESENTATION_ITEM")
            && matches!(attributes.first(), Some(haecceity::p21::Attribute::String(s)) if s == resume::NAME)
        {
            edit.replace(
                id,
                haecceity::p21::simple(
                    "DESCRIPTIVE_REPRESENTATION_ITEM",
                    vec![
                        haecceity::p21::Attribute::String(resume::NAME.into()),
                        haecceity::p21::Attribute::String(resume::encode(payload)),
                    ],
                ),
            );
            replaced += 1;
        }
    }
    assert_eq!(replaced, 1, "expected one stored-answers item");
    doc.apply(&edit).unwrap().bytes
}

// The writer stores schema 3, carrying Quiddity's own versioned fingerprints (faces + features)
// instead of Specify's own SHA-256 hash.
#[test]
fn the_writer_stores_schema_three_with_quiddity_fingerprints() {
    let dir = temp("schema3");
    let given = json!({"part.material": "steel", "part.coating": "None (as machined)"});
    let (out, _) = written_plate(&dir, &given);
    let loaded = load(&out, None).unwrap();
    let payload = stored(&loaded.bytes).remove(&0).unwrap();
    assert_eq!(payload["schema"], json!(3));
    assert!(payload.get("faces").is_none());
    assert!(payload.get("face_names").is_none());
    let geom = &payload["geometry"];
    assert_eq!(
        geom["fingerprint_version"],
        json!(quiddity::correspondence::FINGERPRINT_VERSION)
    );
    assert_eq!(
        geom["faces"].as_array().unwrap().len(),
        loaded.binding.face_count
    );
    assert!(!geom["features"].as_array().unwrap().is_empty());
    // ADR P11: the material writes PMI, so only storable answers are stored.
    assert_eq!(
        answers_for(&loaded).unwrap(),
        Some(specify_pmi::feature_table::storable(
            given.as_object().unwrap()
        ))
    );
}

// Each legacy schema is checked against its own fingerprint: a schema 1 payload is verified on
// the schema 1 fingerprint and not on schema 2's, and the reverse. A schema 1 payload in this
// port's attribute form whose hash is not reproduced (another kernel's signs of zero) still
// resumes, without face evidence (#35): `unverified` says so, and its answers are matched by
// ID (here a datum on a face the part has, applied either way).
#[test]
fn each_schema_is_checked_against_its_own_fingerprint() {
    let dir = temp("schemas");
    let given = json!({"part.material": "steel"});
    let (out, _) = written_plate(&dir, &given);
    let raw = std::fs::read(&out).unwrap();
    let loaded = load(&out, None).unwrap();
    let (v1, v2) = (
        fingerprint_v1(&loaded).unwrap(),
        fingerprint(&loaded).unwrap(),
    );
    let mut payload = Value::Object(stored(&raw).remove(&0).unwrap());
    payload.as_object_mut().unwrap().remove("geometry");
    // The datum the file's PMI states (its default, written): ADR P9 resumes an answer only
    // where the PMI agrees, and a datum on another face would be a conflict.
    payload["answers"]["datum.A"] = json!([2]);
    for (schema, faces, resumes, verified) in [
        (1, &v1, true, true),
        (1, &v2, true, false),
        (2, &v1, false, false),
        (2, &v2, true, true),
    ] {
        payload["schema"] = json!(schema);
        payload["faces"] = json!(faces);
        let path = dir.join(format!("s{schema}-{resumes}.step"));
        std::fs::write(&path, with_payload_bytes(&raw, &payload)).unwrap();
        let back = load(&path, None).unwrap();
        let (analysis, warnings) = specify_pmi::api::analyse_reporting(&back).unwrap();
        let resume = &analysis["resume"];
        assert_eq!(
            resume.is_object()
                && analysis["resume_warning"].is_null()
                && resume["unverified"].is_null(),
            verified,
            "schema {schema}: {resume}"
        );
        assert_eq!(
            resume.is_object() && analysis["resume_warning"].is_null(),
            resumes,
            "schema {schema}: {resume}"
        );
        if resumes {
            // Verified or matched by ID, the stored datum is read; ADR P11: the file states
            // it (and the material), so the stored copies are not resumed.
            assert!(resume["unresolved"].is_null(), "schema {schema}: {resume}");
            assert!(resume["answers"].get("datum.A").is_none(), "{resume}");
            assert!(resume["answers"].get("part.material").is_none(), "{resume}");
            let stated = |id: &str| {
                analysis["table"]["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["id"] == id && r["state"] == "stated")
            };
            assert!(stated("datum.A") && stated("part.material"));
        } else {
            // Mismatched legacy schema 2 is never silently dropped: reported in warning + review,
            // with every saved answer listed in `resume.unresolved` and none applied.
            assert_eq!(resume["answers"], json!({}));
            assert!(
                resume["unresolved"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|u| u["id"] == "datum.A" && u["answer"] == json!([2])),
                "{resume}"
            );
            assert_eq!(
                analysis["resume_warning"].as_str(),
                Some(resume::NOT_REUSED_MESSAGE)
            );
            assert!(warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE));
        }
        assert_eq!(
            answers_for(&back).unwrap().is_some(),
            resumes,
            "schema {schema}, {}",
            if faces == &v1 {
                "schema 1 fingerprint"
            } else {
                "schema 2 fingerprint"
            }
        );
    }
    // A future unsupported schema is passed over.
    payload["schema"] = json!(4);
    payload["faces"] = json!(v2);
    let path = dir.join("s4.step");
    std::fs::write(&path, with_payload_bytes(&raw, &payload)).unwrap();
    assert!(stored(&std::fs::read(&path).unwrap()).is_empty());
}

// The schema 2 fingerprint of the faces Python's engine gives the plate (OpenCascade's signs of
// zero) is the Rust engine's: the documented canonical form (docs/design.md) makes the two
// engines' fingerprints of the same faces equal, where schema 1's differ.
#[test]
fn schema_two_fingerprints_pythons_faces_as_the_rust_engines() {
    let loaded = load(&fixture("plate"), None).unwrap();
    let python: Value = serde_json::from_str(PYTHON_PLATE).unwrap();
    assert_eq!(fingerprint_of(&python, 2), fingerprint(&loaded).unwrap());
    assert_eq!(fingerprint_of(&python, 1), sha(PYTHON_PLATE));
    assert_ne!(fingerprint_of(&python, 1), fingerprint_v1(&loaded).unwrap());
    // The text schema 2 hashes, exactly.
    assert_eq!(
        fingerprint(&loaded).unwrap(),
        sha(&PYTHON_PLATE.replace("-0.0", "0.0"))
    );
}

/// These files were committed on the old dependency before upgrading. In particular CTC-02's
/// ambiguous rows change under quiddity #82 and cgb217's frame/fillets change under #81.
#[test]
fn alpha7_saved_answers_survive_the_schema6_upgrade() {
    for (name, count) in [
        ("golden_oriented_slots", 13),
        ("cgb217", 37),
        ("ctc02_ap242", 34),
    ] {
        let dir = common::fixtures().join("resume_alpha7");
        let meta: Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.json"))).unwrap())
                .unwrap();
        if name == "golden_oriented_slots" {
            // These are the actual 0.1.1 answers: all 13 are part/datum settings,
            // not feature-answer IDs. Do not invent an oriented_slots answer migration.
            assert!(
                meta["answers"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .all(|id| !id.contains(':'))
            );
            assert_eq!(
                meta["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|f| f["family"] == "oriented_slots")
                    .count(),
                3
            );
        }
        let path = dir.join(format!("{name}.step.gz"));
        let loaded = load(&path, None).unwrap();
        let saved = stored(&loaded.bytes).remove(&0).unwrap();
        assert_eq!(saved["answers"], meta["answers"]);
        let (analysis, warnings) = specify_pmi::api::analyse_reporting(&loaded).unwrap();
        if name == "golden_oriented_slots" {
            for old in meta["features"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["family"] == "oriented_slots")
            {
                // #91 restores the plate frame and #100 claims both end walls: the same
                // four physical walls as alpha.7, with the #92 family rename.
                // schema6 checks their actual end planes and rigid motions.
                let matches: Vec<_> = analysis["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|f| {
                        f["family"] == "slots"
                            && f["faces"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .all(|face| old["faces"].as_array().unwrap().contains(face))
                    })
                    .collect();
                assert_eq!(matches.len(), 1, "old support {}", old["id"]);
                assert_eq!(matches[0]["faces"], old["faces"]);
            }
        }
        let resumed = &analysis["resume"];
        assert!(resumed.is_object(), "{name}: saved answers disappeared");
        let applied = resumed["answers"].as_object().unwrap();
        // ADR P11: stored answers that write PMI are the file's to state, not resumed.
        let mut repeats = 0;
        let unresolved = resumed["unresolved"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let migrated = resumed["migrated"].as_array().cloned().unwrap_or_default();
        for (old, value) in meta["answers"].as_object().unwrap() {
            let new = migrated
                .iter()
                .find(|pair| pair[0] == *old)
                .and_then(|pair| pair[1].as_str())
                .unwrap_or(old);
            if let Some(answer) = applied.get(new) {
                assert_eq!(answer, value, "{name}: {old}");
                if let Some((_, old_feature)) = old.split_once(':') {
                    let old_support = meta["features"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|f| f["id"] == old_feature)
                        .unwrap();
                    let new_feature = new.split_once(':').unwrap().1;
                    let new_support = analysis["features"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|f| f["id"] == new_feature)
                        .unwrap();
                    assert_eq!(old_support["family"], new_support["family"]);
                    // This is the geometric-support rule, never matching by dimension/order.
                    for face in old_support["faces"].as_array().unwrap() {
                        assert!(
                            new_support["faces"].as_array().unwrap().contains(face),
                            "{name}: {old} attached to wrong support {new}"
                        );
                    }
                }
            } else if !unresolved.iter().any(|u| u["id"] == *old)
                && specify_pmi::feature_table::storable(&Map::from_iter([(
                    old.clone(),
                    value.clone(),
                )]))
                .is_empty()
            {
                repeats += 1;
            } else {
                let report = unresolved
                    .iter()
                    .find(|u| u["id"] == *old)
                    .unwrap_or_else(|| panic!("{name}: silently dropped {old}"));
                assert_eq!(report["answer"], *value);
                assert!(!report["reason"].as_str().unwrap().is_empty());
                assert!(
                    warnings
                        .iter()
                        .any(|w| w.contains(old) && w.contains("left open"))
                );
                assert!(!applied.contains_key(old));
            }
        }
        assert_eq!(applied.len() + repeats, count, "{name}");
        assert_eq!(
            applied.len() + repeats + unresolved.len(),
            meta["answers"].as_object().unwrap().len()
        );
        // An unresolved old feature has no accepted answer in the current interview.
        let qs = specify_pmi::api::questions(&analysis, applied).unwrap();
        let open = specify_pmi::rules::open_questions(&qs, applied);
        for u in &unresolved {
            if open.iter().any(|q| q.id == u["id"].as_str().unwrap()) {
                assert!(!applied.contains_key(u["id"].as_str().unwrap()));
            }
        }
        // Saving again uses current recognition, and the exact old answers remain readable.
        let intent = specify_pmi::api::apply(&analysis, applied, true).unwrap();
        let (bytes, _) = specify_pmi::writer::write_bytes(&loaded, &intent, Some(applied)).unwrap();
        let rewritten = specify_pmi::part::load_bytes(name, bytes).unwrap();
        assert_eq!(answers_for(&rewritten).unwrap().as_ref(), Some(applied));
        eprintln!(
            "{name}: {} reattached, {} unresolved with old ID, {} migrated",
            applied.len(),
            unresolved.len(),
            migrated.len()
        );
    }
}

#[test]
fn schema_three_recovers_across_version_bump_by_quiddity_verdict() {
    let dir = temp("schema3-tolerance");
    let given = json!({
        "part.material": "steel",
        "part.coating": "None (as machined)",
        "part.heat_treatment": "None",
    });
    let (out, _) = written_plate(&dir, &given);
    let raw = std::fs::read(&out).unwrap();
    let expected = specify_pmi::feature_table::storable(given.as_object().unwrap());
    let base_payload = Value::Object(stored(&raw).remove(&0).unwrap());
    assert_eq!(base_payload["schema"], json!(3));

    // The same part, its fingerprints labelled as an earlier format's: quiddity reads them and
    // rules the part unchanged (a face's centroid moving a hair between versions is no change).
    let mut payload = base_payload.clone();
    payload["geometry"]["fingerprint_version"] = json!("quiddity-rust/fingerprint/4");
    let x = payload["geometry"]["faces"][0]["centroid"][0]
        .as_f64()
        .unwrap();
    payload["geometry"]["faces"][0]["centroid"][0] = json!(x + 0.005);
    let path = dir.join("tol-fingerprint_4.step");
    std::fs::write(&path, with_payload_bytes(&raw, &payload)).unwrap();
    let loaded = load(&path, None).unwrap();
    assert_eq!(answers_for(&loaded).unwrap().as_ref(), Some(&expected));
    let (a, warnings) = specify_pmi::api::analyse_reporting(&loaded).unwrap();
    assert_eq!(a["resume"]["answers"], json!(expected));
    assert!(a.get("resume_warning").is_none());
    assert!(warnings.is_empty(), "{warnings:?}");
}

/// Specify #271: cgb217's fingerprints as quiddity 0.5.5 wrote them (/4), against this
/// quiddity's (/5) of the same file. Through quiddity 0.7.2 they were an unchanged part. They
/// read Changed once, rc.1 #670/#726: quiddity 0.7.3-rc.1 corrects face areas integrated on a
/// neighbouring face's master pcurve, and cgb217's corrected faces move the fingerprint.
#[test]
fn cgb217_fingerprint_4_reads_changed_once_against_the_current_fingerprints() {
    let Some(corpus) = common::corpus_dir() else {
        return;
    };
    let path = corpus.join("cadgenbench_inputs/cgb217.step.gz");
    if !path.is_file() {
        return;
    }
    let loaded = load(&path, None).unwrap();
    let old =
        common::read_json_gz(&common::fixtures().join("resume_fp4/cgb217.fingerprint4.json.gz"));
    let corr = quiddity::correspondence::correspond(
        &serde_json::from_value(old.clone()).unwrap(),
        &loaded.recognition().fingerprints,
    )
    .unwrap();
    assert_eq!(corr.verdict, quiddity::correspondence::Verdict::Changed);
    let mut evidence = resume::evidence(&loaded).unwrap();
    evidence["geometry"] = old;
    // Changed is not a match: a file saved with the /4 fingerprints reopens unverified once,
    // keeps resume_warning, applies none of the saved answers, and lists every saved answer
    // (part-level ones included) in resume.unresolved.
    assert!(!resume::evidence_matches(&loaded, &evidence).unwrap());
    let saved = json!({
        "part.surface_finish": "none",
        "part.coating": "None (as machined)",
        "datum.B.control": "none",
        "diameter.runout:turned_steps:314": "none",
    });
    let mut payload = evidence;
    payload["answers"] = saved.clone();
    payload["part"] = json!(0);
    payload["pmi_scope"] = json!(specify_pmi::writer::PMI_PROVENANCE);
    let reopened =
        specify_pmi::part::load_bytes("cgb217-fp4.step", embed_payload_bytes(&loaded, &payload))
            .unwrap();
    assert!(answers_for(&reopened).unwrap().is_none());
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert_eq!(
        analysis["resume_warning"].as_str(),
        Some(resume::NOT_REUSED_MESSAGE)
    );
    assert!(warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE));
    assert_eq!(analysis["resume"]["answers"], json!({}));
    let unresolved = analysis["resume"]["unresolved"].as_array().unwrap();
    for (id, val) in saved.as_object().unwrap() {
        let entry = unresolved
            .iter()
            .find(|u| u["id"] == *id)
            .unwrap_or_else(|| panic!("missing {id} in {unresolved:?}"));
        assert_eq!(&entry["answer"], val);
    }
}

#[test]
fn schema_three_rebinds_unchanged_part_via_quiddity_correspond() {
    let dir = temp("schema3-correspond");
    let given = json!({
        "part.material": "steel",
        "part.coating": "None (as machined)",
    });
    // Use an asymmetric part (four distinct holes + off-centre boss): symmetric parts
    // have an ambiguous rigid alignment and must not be rebound silently.
    let asymmetric = load(
        &common::fixtures().join("revisions/hole_moved.old.step.gz"),
        None,
    )
    .unwrap();
    let base = specify_pmi::api::analyse(&asymmetric).unwrap();
    let (raw, _) = specify_pmi::writer::write_bytes(
        &asymmetric,
        &apply(&base, given.clone()),
        given.as_object(),
    )
    .unwrap();
    let expected = specify_pmi::feature_table::storable(given.as_object().unwrap());
    let mut payload = Value::Object(stored(&raw).remove(&0).unwrap());
    // Translate the saved Quiddity fingerprints by +100 mm along X: far outside the 0.01 mm
    // tolerant check, so only Quiddity's `correspond` (rigid alignment) can recover it.
    let shift = |v: &mut Value| {
        if let Some(arr) = v.as_array_mut()
            && let Some(x) = arr.first().and_then(Value::as_f64)
        {
            arr[0] = json!(x + 100.0);
        }
    };
    for face in payload["geometry"]["faces"].as_array_mut().unwrap() {
        shift(&mut face["centroid"]);
        shift(&mut face["support"]);
    }
    for feat in payload["geometry"]["features"].as_array_mut().unwrap() {
        shift(&mut feat["position"]);
    }
    let path = dir.join("translated.step");
    std::fs::write(&path, with_payload_bytes(&raw, &payload)).unwrap();
    let loaded = load(&path, None).unwrap();
    assert_eq!(answers_for(&loaded).unwrap().as_ref(), Some(&expected));
    let (a, warnings) = specify_pmi::api::analyse_reporting(&loaded).unwrap();
    assert_eq!(a["resume"]["answers"], json!(expected));
    assert!(a.get("resume_warning").is_none());
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn real_part_change_is_rejected_and_reported_across_api_cli_and_mcp() {
    let dir = temp("real-change-reported");
    let given = json!({
        "part.material": "steel",
        "part.coating": "None (as machined)",
    });
    let (out, _) = written_plate(&dir, &given);
    let raw = std::fs::read(&out).unwrap();
    let base_payload = Value::Object(stored(&raw).remove(&0).unwrap());

    // 1. One face's centroid moved 5 mm (a real change of that face, not a rigid move of the
    // whole part, which quiddity calls unchanged) -> rejected and reported.
    let mut moved = base_payload.clone();
    let x = moved["geometry"]["faces"][0]["centroid"][0]
        .as_f64()
        .unwrap();
    moved["geometry"]["faces"][0]["centroid"][0] = json!(x + 5.0);

    // 2. Hole radius changed with identical centroid -> rejected and reported.
    let mut resized = base_payload.clone();
    let cyl = resized["geometry"]["faces"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["surface"] == "cylinder")
        .unwrap();
    let r = cyl["parameters"]["radius"].as_f64().unwrap();
    cyl["parameters"]["radius"] = json!(r + 0.5);

    // 3. Real edited revision: plate_thickened.old answers embedded onto plate_thickened.new.
    let old_thick = load(
        &common::fixtures().join("revisions/plate_thickened.old.step.gz"),
        None,
    )
    .unwrap();
    let new_thick = load(
        &common::fixtures().join("revisions/plate_thickened.new.step.gz"),
        None,
    )
    .unwrap();
    let old_payload = resume::payload(
        &old_thick,
        &specify_pmi::feature_table::storable(given.as_object().unwrap()),
    )
    .unwrap();
    let new_written = {
        let a = specify_pmi::api::analyse(&new_thick).unwrap();
        let intent = apply(&a, given.clone());
        let (bytes, _) =
            specify_pmi::writer::write_bytes(&new_thick, &intent, given.as_object()).unwrap();
        with_payload_bytes(&bytes, &old_payload)
    };

    let mut cases = vec![
        ("face-moved.step", with_payload_bytes(&raw, &moved)),
        ("radius-resized.step", with_payload_bytes(&raw, &resized)),
        ("plate-thickened.step", new_written),
    ];

    for (name, bytes) in cases.drain(..) {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).unwrap();
        let loaded = load(&path, None).unwrap();
        assert!(answers_for(&loaded).unwrap().is_none(), "{name}");
        let (a, warnings) = specify_pmi::api::analyse_reporting(&loaded).unwrap();
        assert_eq!(a["resume"]["answers"], json!({}), "{name}");
        assert!(
            a["resume"]["unresolved"]
                .as_array()
                .unwrap()
                .iter()
                .any(|u| u["id"] == "part.coating" && u["answer"] == json!("None (as machined)")),
            "{name}: {}",
            a["resume"]
        );
        assert_eq!(
            a["resume_warning"].as_str(),
            Some(resume::NOT_REUSED_MESSAGE),
            "{name}"
        );
        assert!(
            warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE),
            "{name}: {warnings:?}"
        );
        let review = specify_pmi::api::review(&a, &Map::new()).unwrap();
        assert!(
            review["problems"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["code"] == "saved_answers_not_reused"
                    && p["severity"] == "warning"
                    && p["message"] == resume::NOT_REUSED_MESSAGE),
            "{name}: {}",
            review["problems"]
        );

        // CLI reports it on stderr (never silent).
        let cli = std::process::Command::new(env!("CARGO_BIN_EXE_specify-pmi"))
            .arg("analyse")
            .arg(&path)
            .arg("-o")
            .arg(dir.join(format!("{name}.analysis.json")))
            .output()
            .unwrap();
        assert!(cli.status.success(), "{name}");
        let stderr = String::from_utf8_lossy(&cli.stderr);
        assert!(
            stderr.contains(resume::NOT_REUSED_MESSAGE),
            "{name} CLI stderr: {stderr}"
        );

        // MCP open reports it in warnings, and MCP review reports it in problems.
        let mut server = specify_pmi::mcp::Server::new(std::slice::from_ref(&dir)).unwrap();
        let call = |server: &mut specify_pmi::mcp::Server, id: u64, tool: &str, args: Value| {
            let req = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "_meta": {
                        "io.modelcontextprotocol/protocolVersion": specify_pmi::mcp::MODERN,
                        "io.modelcontextprotocol/clientCapabilities": {}
                    },
                    "name": tool,
                    "arguments": args,
                }
            });
            server.handle(&req, None).body.unwrap()["result"]["structuredContent"].clone()
        };
        let opened = call(&mut server, 1, "open", json!({"path": path}));
        assert_eq!(opened["resumed"], json!(false), "{name}: {opened}");
        assert!(
            opened["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w == resume::NOT_REUSED_MESSAGE),
            "{name} MCP open: {opened}"
        );
        let reviewed = call(&mut server, 2, "review", json!({"doc": opened["doc"]}));
        assert!(
            reviewed["problems"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["code"] == "saved_answers_not_reused"
                    && p["message"] == resume::NOT_REUSED_MESSAGE),
            "{name} MCP review: {reviewed}"
        );
    }
}

#[test]
fn old_schemas_still_read_and_next_save_rewrites_as_schema_three() {
    let dir = temp("old-schemas-upgrade");
    let given = json!({
        "part.material": "steel",
        "part.coating": "None (as machined)",
    });
    let (out, _) = written_plate(&dir, &given);
    let raw = std::fs::read(&out).unwrap();
    let loaded = load(&out, None).unwrap();
    let expected = specify_pmi::feature_table::storable(given.as_object().unwrap());

    for (schema, hash) in [
        (1i64, fingerprint_v1(&loaded).unwrap()),
        (2i64, fingerprint(&loaded).unwrap()),
    ] {
        let old_payload = json!({
            "schema": schema,
            "answers": expected,
            "part": 0,
            "face_count": loaded.binding.face_count,
            "faces": hash,
        });
        let legacy_path = dir.join(format!("legacy-s{schema}.step"));
        std::fs::write(&legacy_path, with_payload_bytes(&raw, &old_payload)).unwrap();
        let legacy = load(&legacy_path, None).unwrap();
        assert_eq!(stored(&legacy.bytes)[&0]["schema"], json!(schema));
        assert_eq!(answers_for(&legacy).unwrap().as_ref(), Some(&expected));
        let (a, warnings) = specify_pmi::api::analyse_reporting(&legacy).unwrap();
        assert_eq!(a["resume"]["answers"], json!(expected));
        assert!(warnings.is_empty(), "schema {schema}: {warnings:?}");

        // Next save rewrites the legacy schema 1/2 payload as schema 3 with Quiddity fingerprints.
        let upgraded_path = dir.join(format!("upgraded-s{schema}.step"));
        write(
            &legacy,
            &apply(&a, given.clone()),
            &upgraded_path,
            given.as_object(),
        )
        .unwrap();
        let upgraded = load(&upgraded_path, None).unwrap();
        let rewritten = &stored(&upgraded.bytes)[&0];
        assert_eq!(rewritten["schema"], json!(3));
        assert!(rewritten.get("faces").is_none());
        assert_eq!(
            rewritten["geometry"]["fingerprint_version"],
            json!(quiddity::correspondence::FINGERPRINT_VERSION)
        );
        assert_eq!(answers_for(&upgraded).unwrap().as_ref(), Some(&expected));
    }
}

/// Swap two face entries in the part's first `CLOSED_SHELL`, renumbering those two faces
/// without changing any geometry.
fn swap_closed_shell_faces(bytes: &[u8], a: usize, b: usize) -> Vec<u8> {
    use haecceity::p21::{Attribute, Document, Edit, RawEntity};
    let doc = Document::parse(bytes.to_vec()).unwrap();
    let shell_id = doc
        .ids()
        .find(|&id| {
            matches!(
                doc.get(id),
                Some(RawEntity::Simple { name, .. }) if name == "CLOSED_SHELL"
            )
        })
        .expect("a CLOSED_SHELL");
    let RawEntity::Simple {
        name, attributes, ..
    } = doc.get(shell_id).unwrap()
    else {
        unreachable!();
    };
    let mut attributes = attributes.clone();
    let Attribute::List(faces) = &mut attributes[1] else {
        panic!("expected face list");
    };
    faces.swap(a, b);
    let mut edit = Edit::new();
    edit.replace(shell_id, haecceity::p21::simple(name, attributes));
    doc.apply(&edit).unwrap().bytes
}

/// Turn `face_grooves.step` end for end (180° rotation about X around z=3.5:
/// `(x, y, z) -> (x, -y, 7 - z)`, `(dx, dy, dz) -> (dx, -dy, -dz)`) without renumbering faces.
fn flip_face_grooves_end_for_end(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let num = r"([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)";
    let pt_re = Regex::new(&format!(
        r"(CARTESIAN_POINT\('[^']*',)\({num},{num},{num}\)"
    ))
    .unwrap();
    let dir_re = Regex::new(&format!(r"(DIRECTION\('[^']*',)\({num},{num},{num}\)")).unwrap();
    let fmt = |v: f64| {
        let v = if v == 0.0 { 0.0 } else { v };
        let s = format!("{v}");
        if s.contains('.') || s.contains('e') || s.contains('E') {
            s
        } else {
            format!("{s}.")
        }
    };
    let text = pt_re
        .replace_all(&text, |caps: &regex::Captures<'_>| {
            let x: f64 = caps[2].parse().unwrap();
            let y: f64 = caps[3].parse().unwrap();
            let z: f64 = caps[4].parse().unwrap();
            format!("{}({},{},{})", &caps[1], fmt(x), fmt(-y), fmt(7.0 - z))
        })
        .into_owned();
    let text = dir_re
        .replace_all(&text, |caps: &regex::Captures<'_>| {
            let x: f64 = caps[2].parse().unwrap();
            let y: f64 = caps[3].parse().unwrap();
            let z: f64 = caps[4].parse().unwrap();
            format!("{}({},{},{})", &caps[1], fmt(x), fmt(-y), fmt(-z))
        })
        .into_owned();
    text.into_bytes()
}

/// Embed a stored answers payload directly onto `loaded` as a Specify user-defined attribute.
fn embed_payload_bytes(loaded: &specify_pmi::part::LoadedPart, payload: &Value) -> Vec<u8> {
    use haecceity::p21::Document;
    let doc = Document::parse(loaded.bytes.to_vec()).unwrap();
    let mut model = haecceity::pmi::PartPmi::default();
    model.attributes = vec![resume::attribute_set(payload)];
    let (edit, _) = haecceity::pmi::write(
        &doc,
        std::slice::from_ref(&loaded.definition),
        &[(haecceity::pmi::PartId(0), model)],
        haecceity::pmi::Mode::Add,
        haecceity::pmi::write::PresentationPolicy::RemovePresentation,
    )
    .unwrap();
    doc.apply(&edit).unwrap().bytes
}

#[test]
fn swapping_spindle_faces_4_and_8_rebinds_general_plane_length_none() {
    let spindle = load(&common::fixtures().join("spindle.step"), None).unwrap();
    // Dismiss the 12 mm plane length (faces 8-10), leaving the 34 mm plane length (faces 4-10) open.
    let applied = common::apply_edits(&spindle, json!({"none": ["length:planes:8-10"]}));
    let before = specify_pmi::part::load_bytes("spindle-none.step", applied.bytes.clone()).unwrap();
    let a_before = specify_pmi::api::analyse(&before).unwrap();
    assert_eq!(
        a_before["resume"]["answers"]["length:planes:8-10"],
        json!("none")
    );

    // Swap faces 4 and 8 in CLOSED_SHELL: the 12 mm plane moves from face 8 to face 4,
    // and the 34 mm plane moves from face 4 to face 8.
    let swapped_bytes = swap_closed_shell_faces(&applied.bytes, 4, 8);
    let swapped = specify_pmi::part::load_bytes("spindle-swapped.step", swapped_bytes).unwrap();
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&swapped).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(analysis.get("resume_warning").is_none());

    let resumed_answers = analysis["resume"]["answers"].as_object().unwrap();
    assert_eq!(
        resumed_answers.get("length:planes:4-10"),
        Some(&json!("none"))
    );
    assert!(
        !resumed_answers.contains_key("length:planes:8-10"),
        "saved none must not stay on length:planes:8-10: {resumed_answers:?}"
    );
    assert_eq!(
        answers_for(&swapped)
            .unwrap()
            .unwrap()
            .get("length:planes:4-10"),
        Some(&json!("none"))
    );
    assert!(
        !answers_for(&swapped)
            .unwrap()
            .unwrap()
            .contains_key("length:planes:8-10")
    );

    // In the swapped part, 4-10 (12 mm) stays decided_none and 8-10 (34 mm) stays open (gap).
    let rows = analysis["table"]["rows"].as_array().unwrap();
    let row_12 = rows
        .iter()
        .find(|r| r["id"] == "length:planes:4-10")
        .unwrap();
    let row_34 = rows
        .iter()
        .find(|r| r["id"] == "length:planes:8-10")
        .unwrap();
    assert_eq!(row_12["state"], json!("decided_none"), "{row_12}");
    assert_eq!(row_34["state"], json!("gap"), "{row_34}");
    assert!(
        row_34["suggestion"].as_str().unwrap().starts_with("34 "),
        "{row_34}"
    );
    let review = specify_pmi::api::review(&analysis, resumed_answers).unwrap();
    let open = review["open"].as_array().unwrap();
    assert!(open.contains(&json!("length:planes:8-10")), "{open:?}");
    assert!(!open.contains(&json!("length:planes:4-10")), "{open:?}");
}

#[test]
fn hole_removed_rematch_leaves_deleted_bore_finish_open_and_refuses_write() {
    let old = load(
        &common::fixtures().join("revisions/hole_removed.old.step.gz"),
        None,
    )
    .unwrap();
    let new = load(
        &common::fixtures().join("revisions/hole_removed.new.step.gz"),
        None,
    )
    .unwrap();
    // Face 7 in old is the deleted Ø7 bore; face 7 in new is a different Ø8 bore (was face 8).
    let saved = json!({
        "part.material": "steel",
        "extra.bore_finish": {"kind": "finish", "faces": [7], "value": "Ra 0.8"},
        "_specify": {"evidence": resume::evidence(&old).unwrap(), "unresolved": {}},
    })
    .as_object()
    .unwrap()
    .clone();

    let new_analysis = specify_pmi::api::analyse(&new).unwrap();
    let new_features: Vec<specify_pmi::features::Feature> =
        serde_json::from_value(new_analysis["features"].clone()).unwrap();
    let rematched = resume::rematch_answers(&new, &new_features, &saved, None, None).unwrap();

    assert!(
        !rematched.answers.contains_key("extra.bore_finish"),
        "deleted bore finish must not be kept on new face 7: {:?}",
        rematched.answers
    );
    assert!(
        rematched
            .unresolved
            .iter()
            .any(|u| u.id == "extra.bore_finish" && u.answer == saved["extra.bore_finish"]),
        "{:?}",
        rematched.unresolved
    );
    assert!(
        rematched.answers["_specify"]["unresolved"]
            .get("extra.bore_finish")
            .is_some(),
        "unresolved carry block must be attached for extra.bore_finish: {:?}",
        rematched.answers["_specify"]
    );
    // Preview produces no finish requirement on face 7, and apply refuses the unresolved extra block.
    let preview = specify_pmi::api::preview(&new_analysis, &rematched.answers).unwrap();
    assert!(
        preview.requirements.is_empty(),
        "must not plan a finish onto new face 7: {:?}",
        preview.requirements
    );
    let err = specify_pmi::api::apply(&new_analysis, &rematched.answers, true).unwrap_err();
    assert!(
        err.to_string().contains("extra.bore_finish"),
        "expected unresolved block error, got: {err}"
    );
}

#[test]
fn swapping_coplanar_face_grooves_lands_fails_tolerant_write_check() {
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let evidence = resume::evidence(&fg).unwrap();
    let saved = json!({
        "extra.land_flat": {"kind": "flatness", "faces": [0], "value": "0.02"},
        "_specify": {"evidence": evidence, "unresolved": {}},
    })
    .as_object()
    .unwrap()
    .clone();

    // Faces 0 and 4 are coplanar concentric annular lands sharing centroid [0, 0, 0]
    // with different areas (82.47 vs 111.33 mm²) and neighbours.
    let swapped_bytes = swap_closed_shell_faces(&fg.bytes, 0, 4);
    let swapped =
        specify_pmi::part::load_bytes("face_grooves_swapped.step", swapped_bytes).unwrap();

    assert!(
        !resume::evidence_matches(&swapped, &evidence).unwrap(),
        "swapping coplanar concentric annular lands must not pass evidence_matches"
    );
    let analysis = specify_pmi::api::analyse(&swapped).unwrap();
    let plain = json!({
        "extra.land_flat": {"kind": "flatness", "faces": [0], "value": "0.02"},
    })
    .as_object()
    .unwrap()
    .clone();
    let intent = specify_pmi::api::preview(&analysis, &plain).unwrap();
    let err = specify_pmi::writer::write_bytes(&swapped, &intent, Some(&saved)).unwrap_err();
    assert!(
        err.to_string().contains("stale answers"),
        "writer must refuse stale evidence on swapped coplanar lands: {err}"
    );
}

#[test]
fn turning_face_grooves_end_for_end_does_not_move_flatness_to_opposite_end() {
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let answers = json!({
        "extra.end_flat": {"kind": "flatness", "faces": [0], "value": "0.02"},
        "datum.A": [0],
        "datum.A.flatness": "0.02",
    })
    .as_object()
    .unwrap()
    .clone();
    let payload = resume::payload(&fg, &answers).unwrap();
    let evidence = resume::evidence(&fg).unwrap();

    // Turn face_grooves end for end without renumbering its faces: face 0 moves from z=0
    // to z=7 and face 10 moves from z=7 to z=0. Because the part is end-for-end symmetric,
    // correspondence cannot distinguish the two ends and must report the saved answers as
    // not reused rather than moving face 0's flatness onto opposite-end face 10.
    let flipped_bytes = flip_face_grooves_end_for_end(&fg.bytes);
    let flipped_bare =
        specify_pmi::part::load_bytes("face_grooves_flipped.step", flipped_bytes).unwrap();
    let flipped_with_payload = specify_pmi::part::load_bytes(
        "face_grooves_flipped_saved.step",
        embed_payload_bytes(&flipped_bare, &payload),
    )
    .unwrap();

    assert!(answers_for(&flipped_with_payload).unwrap().is_none());
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&flipped_with_payload).unwrap();
    assert_eq!(analysis["resume"]["answers"], json!({}), "{analysis}");
    assert_eq!(
        analysis["resume"]["unresolved"].as_array().unwrap().len(),
        3,
        "{}",
        analysis["resume"]
    );
    assert_eq!(
        analysis["resume_warning"].as_str(),
        Some(resume::NOT_REUSED_MESSAGE)
    );
    assert!(
        warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE),
        "{warnings:?}"
    );

    // External rematch_answers also leaves face-0 answers open rather than moving them to face 10.
    let features: Vec<specify_pmi::features::Feature> =
        serde_json::from_value(analysis["features"].clone()).unwrap();
    let rematched =
        resume::rematch_answers(&flipped_bare, &features, &answers, Some(&evidence), None).unwrap();
    assert!(rematched.answers.is_empty(), "{:?}", rematched.answers);
    assert_eq!(rematched.unresolved.len(), 3, "{:?}", rematched.unresolved);
    assert!(rematched.unverified.is_some());
}

#[test]
fn direct_material_edit_after_bore_move_preserves_locating_and_warns() {
    let dir = temp("direct-edit-bore-move");
    let given = json!({
        "part.material": "steel",
        "part.locating": specify_pmi::rules::LOCATING[1],
    });
    let (out, _) = written_plate(&dir, &given);
    let raw = std::fs::read(&out).unwrap();
    // Simulate a bore moving 0.1 mm since the saved answers were written.
    let mut payload = Value::Object(stored(&raw).remove(&0).unwrap());
    assert_eq!(
        payload["answers"]["part.locating"],
        json!(specify_pmi::rules::LOCATING[1])
    );
    let bore = payload["geometry"]["faces"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["surface"] == "cylinder")
        .unwrap();
    let bx = bore["centroid"][0].as_f64().unwrap();
    bore["centroid"][0] = json!(bx + 0.1);
    let moved_bytes = with_payload_bytes(&raw, &payload);
    let moved = specify_pmi::part::load_bytes("bore-moved.step", moved_bytes).unwrap();

    // Direct material edit must not silently drop part.locating or return empty warnings.
    let applied = common::apply_edits(
        &moved,
        json!({"change": {"part.material": {"expect": "steel", "to": "6061-T6"}}}),
    );
    assert!(
        applied
            .report
            .warnings
            .iter()
            .any(|w| w == resume::NOT_REUSED_MESSAGE),
        "direct edit must warn when saved answers were not reused: {:?}",
        applied.report.warnings
    );

    // The saved payload (including part.locating) is preserved, material is updated,
    // and reopening the output still reports the non-reuse warning.
    let stored_after = stored(&applied.bytes)
        .remove(&0)
        .expect("saved payload kept");
    assert_eq!(
        stored_after["answers"]["part.locating"],
        json!(specify_pmi::rules::LOCATING[1])
    );
    let reopened = specify_pmi::part::load_bytes("edited.step", applied.bytes).unwrap();
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert_eq!(analysis["part"]["material"], json!("6061-T6"));
    assert_eq!(
        analysis["resume_warning"].as_str(),
        Some(resume::NOT_REUSED_MESSAGE)
    );
    assert!(
        warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE),
        "{warnings:?}"
    );
}

/// `face_grooves.step` with face `face` given the authored name `name`.
fn name_face(
    bytes: &[u8],
    loaded: &specify_pmi::part::LoadedPart,
    face: usize,
    name: &str,
) -> Vec<u8> {
    use haecceity::p21::{Attribute, Document, Edit, RawEntity};
    let doc = Document::parse(bytes.to_vec()).unwrap();
    let id = loaded.face_entity(face);
    let RawEntity::Simple {
        name: entity,
        attributes,
        ..
    } = doc.get(id).unwrap()
    else {
        panic!("face entity")
    };
    let mut attributes = attributes.clone();
    attributes[0] = haecceity::p21::Attribute::String(name.into());
    let _: Option<&Attribute> = None;
    let mut edit = Edit::new();
    edit.replace(id, haecceity::p21::simple(entity, attributes));
    doc.apply(&edit).unwrap().bytes
}

#[test]
fn mixed_names_and_geometry_that_collide_hold_the_answer_back_not_drop_it() {
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let named_bytes = name_face(&fg.bytes, &fg, 2, "f:fg.land;M:fg.body");
    let named = specify_pmi::part::load_bytes("fg-named.step", named_bytes).unwrap();
    // Plane 8's length, from the end faces 0 and 4 (nothing cites the shoulder 2, so it is not
    // datum B and the axis origin is the flat end).
    let applied = common::apply_edits(&named, json!({"none": ["length:planes:0.4-8"]}));
    let saved = specify_pmi::part::load_bytes("fg-saved.step", applied.bytes.clone()).unwrap();
    let payload = stored(&applied.bytes).remove(&0).unwrap();
    assert!(payload.contains_key("face_names") && payload.contains_key("geometry"));
    assert_eq!(
        specify_pmi::api::analyse(&saved).unwrap()["resume"]["answers"]["length:planes:0.4-8"],
        json!("none")
    );

    let flipped = specify_pmi::part::load_bytes(
        "fg-flipped.step",
        flip_face_grooves_end_for_end(&applied.bytes),
    )
    .unwrap();
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&flipped).unwrap();
    let answers = analysis["resume"]["answers"].as_object().unwrap();
    assert!(
        !answers.contains_key("length:planes:2-2") && !answers.contains_key("length:planes:0.4-8"),
        "{answers:?}"
    );
    let unresolved = analysis["resume"]["unresolved"].as_array().unwrap();
    let held = unresolved
        .iter()
        .find(|u| u["id"] == "length:planes:0.4-8")
        .unwrap_or_else(|| panic!("the answer must be reported: {unresolved:?}"));
    assert_eq!(held["answer"], json!("none"));
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("length:planes:0.4-8") && w.contains("not reused")),
        "{warnings:?}"
    );
}

/// `bytes` with every `CARTESIAN_POINT` moved by `dx` along X: a pure rigid translation.
fn translate_x(bytes: &[u8], dx: f64) -> Vec<u8> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let num = r"([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)";
    let pt = Regex::new(&format!(
        r"(CARTESIAN_POINT\('[^']*',)\({num},{num},{num}\)"
    ))
    .unwrap();
    pt.replace_all(&text, |c: &regex::Captures<'_>| {
        let x: f64 = c[2].parse().unwrap();
        format!("{}({:?},{},{})", &c[1], x + dx, &c[3], &c[4])
    })
    .into_owned()
    .into_bytes()
}

#[test]
fn translating_a_symmetric_plate_keeps_its_saved_answers() {
    // Four identical corner holes: the plate is symmetric under turns and flips.
    let plate = load(
        &fixture("four_corner_holes_are_quiddity_rectangle_with_members"),
        None,
    )
    .unwrap();
    let locating = json!(specify_pmi::rules::LOCATING[1]);
    let answers = json!({"part.material": "steel", "part.locating": locating, "datum.A": [0]})
        .as_object()
        .unwrap()
        .clone();
    let saved = embed_payload_bytes(&plate, &resume::payload(&plate, &answers).unwrap());
    let moved =
        specify_pmi::part::load_bytes("plate-moved.step", translate_x(&saved, 100.0)).unwrap();
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&moved).unwrap();
    assert!(analysis.get("resume_warning").is_none(), "{warnings:?}");
    assert_eq!(analysis["resume"]["answers"]["part.locating"], locating);
    // Order is unchanged, so the face answers rebind too rather than being held back.
    let features: Vec<specify_pmi::features::Feature> =
        serde_json::from_value(analysis["features"].clone()).unwrap();
    let rebound = resume::rematch_answers(
        &moved,
        &features,
        &answers,
        Some(&resume::evidence(&plate).unwrap()),
        None,
    )
    .unwrap();
    assert!(rebound.unresolved.is_empty(), "{:?}", rebound.unresolved);
    assert!(rebound.unverified.is_none());
    assert_eq!(rebound.answers, answers);

    // A later edit keeps the choice.
    let applied = common::apply_edits(&moved, json!({"none": ["part.coating"]}));
    let after = stored(&applied.bytes).remove(&0).unwrap();
    assert_eq!(after["answers"]["part.locating"], locating);
    assert!(after["answers"].get("part.coating").is_some());
    assert!(after.get("unreused").is_none());
}

#[test]
fn part_answers_stand_when_face_answers_are_held_back_and_a_later_edit_keeps_both() {
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let locating = json!(specify_pmi::rules::LOCATING[1]);
    let answers = json!({
        "part.locating": locating,
        "extra.end_flat": {"kind": "flatness", "faces": [0], "value": "0.02"},
        "datum.A": [0],
    })
    .as_object()
    .unwrap()
    .clone();
    let payload = resume::payload(&fg, &answers).unwrap();
    let flipped_bare =
        specify_pmi::part::load_bytes("fg-flip.step", flip_face_grooves_end_for_end(&fg.bytes))
            .unwrap();
    let flipped = specify_pmi::part::load_bytes(
        "fg-flip-saved.step",
        embed_payload_bytes(&flipped_bare, &payload),
    )
    .unwrap();

    // The part-wide choice stands; the face answers are held back and reported.
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&flipped).unwrap();
    assert_eq!(analysis["resume"]["answers"]["part.locating"], locating);
    let ids = |a: &Value| -> Vec<String> {
        let mut ids: Vec<String> = a["resume"]["unresolved"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| u["id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(ids(&analysis), ["datum.A", "extra.end_flat"]);
    assert!(
        warnings.iter().any(|w| w.contains("datum.A")),
        "{warnings:?}"
    );

    // A later edit merges into the saved answers: nothing held back is lost, and reopening
    // still reports it.
    let applied = common::apply_edits(&flipped, json!({"none": ["part.coating"]}));
    let after = stored(&applied.bytes).remove(&0).unwrap();
    assert_eq!(after["answers"]["part.locating"], locating);
    assert!(after["answers"].get("part.coating").is_some());
    assert_eq!(after["unreused"]["datum.A"], json!([0]));
    assert!(after["unreused"].get("extra.end_flat").is_some());
    let reopened = specify_pmi::part::load_bytes("fg-edited.step", applied.bytes).unwrap();
    let (again, warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert_eq!(again["resume"]["answers"]["part.locating"], locating);
    assert_eq!(ids(&again), ["datum.A", "extra.end_flat"]);
    assert!(
        warnings.iter().any(|w| w.contains("datum.A")),
        "{warnings:?}"
    );
}

/// quiddity's far_steps gives some holes a longer `family:faces` id (CTC-02's e2 hole
/// `holes:98.99.101.102` becomes `holes:98.99.101.102.374.375`). An answer stored on the old id
/// must follow the hole through correspondence, not be dropped or left unresolved.
#[test]
fn an_answer_stored_on_a_hole_follows_its_far_steps_id_change() {
    let path = common::fixtures().join("resume_alpha7/ctc02_ap242.step.gz");
    let meta: Value = serde_json::from_slice(
        &std::fs::read(common::fixtures().join("resume_alpha7/ctc02_ap242.json")).unwrap(),
    )
    .unwrap();
    let old = "hole.function:holes:98.99.101.102";
    assert_eq!(meta["answers"][old], "general");
    let loaded = load(&path, None).unwrap();
    let (analysis, _) = specify_pmi::api::analyse_reporting(&loaded).unwrap();
    let new_id = "holes:98.99.101.102.374.375";
    assert!(
        analysis["features"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == new_id),
        "the e2 hole has the far_steps id"
    );
    let resumed = &analysis["resume"];
    let new = format!("hole.function:{new_id}");
    let unresolved = resumed["unresolved"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !unresolved.iter().any(|u| u["id"] == old),
        "left unresolved: {unresolved:?}"
    );
    let applied = resumed["answers"].as_object().unwrap();
    // The correspondence moved the answer to the hole's new id.
    let migrated = resumed["migrated"].as_array().unwrap();
    assert!(
        migrated
            .iter()
            .any(|pair| pair[0] == old && pair[1] == new.as_str()),
        "not rebound to {new}; migrated: {migrated:?}"
    );
    // ADR P11: an answer that writes PMI is the file's to state, so it is not in `answers`
    // (`hole.function` = general is one); when it is stored it must be on the new id only.
    let stored = specify_pmi::feature_table::storable(&Map::from_iter([(
        old.to_string(),
        Value::from("general"),
    )]));
    if !stored.is_empty() {
        assert_eq!(applied.get(&new), Some(&Value::from("general")));
    }
    assert!(!applied.contains_key(old));
}

// R9: answers saved under a schema newer than this version reads are not silently dropped.
#[test]
fn answers_of_a_newer_schema_are_a_problem_and_refuse_the_write() {
    let dir = temp("newer-schema");
    let given = json!({"part.material": "steel", "part.coating": "None (as machined)"});
    let (out, _) = written_plate(&dir, &given);
    let loaded = load(&out, None).unwrap();
    let mut payload = Value::Object(stored(&loaded.bytes).remove(&0).unwrap());

    // The current schema: no problem, and a write goes through.
    let a = specify_pmi::api::analyse_file(&out, None).unwrap();
    let codes = |a: &Value| -> Vec<String> {
        specify_pmi::problems::problems(a, &Map::new())
            .unwrap()
            .iter()
            .filter_map(|p| p["code"].as_str().map(String::from))
            .collect()
    };
    assert!(!codes(&a).contains(&"saved_answers_newer_schema".to_string()));
    let intent = apply(&analysis("parts/plate"), given.clone());
    let plate = load(&fixture("plate"), None).unwrap();
    write(&plate, &intent, &dir.join("again.step"), given.as_object()).unwrap();

    // One schema ahead: reported on analysis, and every write of the file is refused.
    payload["schema"] = json!(resume::SCHEMA + 1);
    let newer = dir.join("newer.step");
    std::fs::write(&newer, with_payload_bytes(&loaded.bytes, &payload)).unwrap();
    let a = specify_pmi::api::analyse_file(&newer, None).unwrap();
    assert!(codes(&a).contains(&"saved_answers_newer_schema".to_string()));
    let loaded = load(&newer, None).unwrap();
    for to in [newer.clone(), dir.join("elsewhere.step")] {
        let before = std::fs::read(&newer).unwrap();
        let err = write(&loaded, &intent, &to, given.as_object()).unwrap_err();
        assert!(err.to_string().contains("newer than the schema"), "{err}");
        assert_eq!(std::fs::read(&newer).unwrap(), before);
        assert!(!dir.join("elsewhere.step").exists());
    }
}

/// Reconstruct a 0.4.0 saved file in memory by applying `edits` to `loaded` and replacing its
/// stored payload with the captured 0.4.0 JSON payload fixture (`tests/fixtures/resume_040/`).
fn saved_with_payload(
    loaded: &specify_pmi::part::LoadedPart,
    edits: Value,
    payload: &Value,
    name: &str,
) -> specify_pmi::part::LoadedPart {
    let applied = common::apply_edits(loaded, edits);
    let bytes = if stored(&applied.bytes).contains_key(&0) {
        with_payload_bytes(&applied.bytes, payload)
    } else {
        let mid = specify_pmi::part::load_bytes(name, applied.bytes).unwrap();
        embed_payload_bytes(&mid, payload)
    };
    specify_pmi::part::load_bytes(name, bytes).unwrap()
}

fn unresolved_map(analysis: &Value) -> std::collections::BTreeMap<String, (Value, String)> {
    analysis["resume"]["unresolved"]
        .as_array()
        .unwrap_or_else(|| panic!("expected resume.unresolved array in {}", analysis["resume"]))
        .iter()
        .map(|u| {
            (
                u["id"].as_str().unwrap().to_string(),
                (
                    u["answer"].clone(),
                    u["reason"].as_str().unwrap().to_string(),
                ),
            )
        })
        .collect()
}

#[test]
fn cgb203_040_surface_finish_none_is_listed_and_ra_3_2_is_not_offered() {
    let Some(path) = common::case("corpus/cadgenbench_inputs/cgb203").input() else {
        return;
    };
    let bare = load(&path, None).unwrap();
    let base = specify_pmi::api::analyse(&bare).unwrap();
    let edits = common::approve_edits(
        &base,
        json!({"part.material": "6061-T6", "part.surface_finish": "none"})
            .as_object()
            .unwrap(),
    );
    let payload =
        common::read_json_gz(&common::fixtures().join("resume_040/cgb203.payload.json.gz"));
    let reopened = saved_with_payload(&bare, edits, &payload, "cgb203.saved-by-0.4.0.step");

    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert_eq!(
        analysis["resume_warning"].as_str(),
        Some(resume::NOT_REUSED_MESSAGE)
    );
    assert!(warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE));
    assert_eq!(analysis["resume"]["answers"], json!({}));

    let listed = unresolved_map(&analysis);
    let expected = payload["answers"].as_object().unwrap();
    assert_eq!(listed.len(), expected.len(), "{listed:?}");
    for (id, val) in expected {
        let (got, reason) = listed
            .get(id)
            .unwrap_or_else(|| panic!("missing {id}: {listed:?}"));
        assert_eq!(got, val, "{id}");
        assert!(!reason.is_empty(), "{id}");
    }

    // "Ra 3.2", turned down by the user as "none", must not be offered again.
    let finish_row = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "part.surface_finish")
        .unwrap();
    assert_eq!(finish_row["state"], "gap");
    assert!(
        finish_row["suggestion"].is_null(),
        "Ra 3.2 offered again in table: {finish_row}"
    );
    let qs = specify_pmi::api::questions(&analysis, &Map::new()).unwrap();
    let finish_q = qs.iter().find(|q| q.id == "part.surface_finish").unwrap();
    assert_eq!(finish_q.default, None, "Ra 3.2 offered in questions");
    assert_eq!(finish_q.attention, "required");
    assert!(
        !specify_pmi::rules::with_all_defaults(&analysis, &Map::new())
            .unwrap()
            .contains_key("part.surface_finish")
    );
}

#[test]
fn ctc04rd_040_twin_hole_position_decisions_follow_shared_rows() {
    let Some(path) = common::case("corpus/nist/nist_ctc_04_asme1_rd").input() else {
        return;
    };
    let bare = load(&path, None).unwrap();
    let payload =
        common::read_json_gz(&common::fixtures().join("resume_040/ctc04rd.payload.json.gz"));
    let edits = json!({
        "fill": {"part.material": "6061-T6"},
        "accept_suggestions": [
            "part.general_tolerance",
            "part.surface_finish",
            "part.edges",
            "hole.function:hole_patterns.linear:11.12.13.14.15.16.17.18.19.20",
            "hole.function:hole_patterns.linear:59.60.61.62.63.64",
            "hole.function:hole_patterns.linear:101.102.103.104.105.106.118.119.120.121.122.123",
            "hole.function:hole_patterns.rectangle:69.70.71.72.74.75.76.77.83.84.85.86.88.89.90.91.144.145.146.147.169.170.171.172",
        ],
    });
    let reopened = saved_with_payload(
        &bare,
        edits.clone(),
        &payload,
        "ctc04rd.saved-by-0.4.0.step",
    );

    // quiddity 0.7.4 finds five exact half rounds here that the saved fingerprints lack, so the
    // part reads changed: every answer is listed with its value, and none is applied.
    let answers = payload["answers"].as_object().unwrap();
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    let listed = unresolved_map(&analysis);
    assert_eq!(listed.len(), answers.len(), "{listed:?}");
    for (id, value) in answers {
        assert_eq!(listed.get(id).map(|(v, _)| v), Some(value), "{id}");
        assert!(
            warnings.iter().any(|w| w.contains(id)),
            "{id}: {warnings:?}"
        );
    }
    assert_eq!(analysis["resume"]["answers"], json!({}));

    // Saved with today's fingerprints, the same answers follow the shared rows.
    let payload = resume::payload(&bare, answers).unwrap();
    let reopened = saved_with_payload(&bare, edits, &payload, "ctc04rd.saved-today.step");
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert!(
        analysis["resume"].get("dropped_answers").is_none(),
        "twin answers dropped: {}",
        analysis["resume"]
    );
    assert!(
        analysis["resume"].get("unresolved").is_none(),
        "twin answers unresolved: {}",
        analysis["resume"]
    );
    assert!(warnings.is_empty(), "{warnings:?}");

    for new_id in [
        "hole.position:hole_patterns.linear:59.60.61.62.63.64",
        "hole.position:hole_patterns.linear:101.102.103.104.105.106.118.119.120.121.122.123",
    ] {
        assert_eq!(analysis["resume"]["answers"][new_id], json!("none"));
        let row = analysis["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == new_id)
            .unwrap_or_else(|| panic!("missing row {new_id}"));
        assert_eq!(row["state"], "decided_none", "{row}");
        assert_eq!(row["value"], "none", "{row}");
        assert_eq!(row["open"], false, "{row}");
    }
}

fn ctc04rd_prepared_for_position() -> Option<specify_pmi::part::LoadedPart> {
    let path = common::case("corpus/nist/nist_ctc_04_asme1_rd").input()?;
    let bare = load(&path, None).unwrap();
    let prepared = common::apply_edits(
        &bare,
        json!({
            "accept_suggestions": [
                "datum.A",
                "datum.B",
                "datum.C",
                "hole.function:hole_patterns.linear:59.60.61.62.63.64",
            ],
        }),
    );
    Some(specify_pmi::part::load_bytes("ctc04rd-prepared.step", prepared.bytes).unwrap())
}

#[test]
fn ctc04_edit_list_save_and_reopen_preserves_unresolved_decisions_and_warns() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let twin_a = "hole.position:hole_patterns.linear:25.26.27.28.29.30";
    let shared_row = "hole.position:hole_patterns.linear:59.60.61.62.63.64";
    // Two saved answers colliding on one shared twin row cannot be guessed: both must be listed
    // in resume.unresolved, survive an unrelated edit-list save in the file, and warn on save.
    let saved = json!({
        twin_a: "none",
        shared_row: "0.5",
        "part.coating": "None (as machined)",
    });
    let payload = resume::payload(&ctc04, saved.as_object().unwrap()).unwrap();
    let with_collision = specify_pmi::part::load_bytes(
        "ctc04-collision.step",
        embed_payload_bytes(&ctc04, &payload),
    )
    .unwrap();

    let (analysis, open_warnings) = specify_pmi::api::analyse_reporting(&with_collision).unwrap();
    let listed = unresolved_map(&analysis);
    assert_eq!(listed.get(twin_a).map(|(v, _)| v), Some(&json!("none")));
    assert_eq!(listed.get(shared_row).map(|(v, _)| v), Some(&json!("0.5")));
    assert!(
        open_warnings.iter().any(|w| w.contains(twin_a)),
        "{open_warnings:?}"
    );
    assert!(
        open_warnings.iter().any(|w| w.contains(shared_row)),
        "{open_warnings:?}"
    );

    // Unrelated edit-list save warns about both unresolved answers and keeps both in the file.
    let edited = common::apply_edits(
        &with_collision,
        json!({"fill": {"part.material": "6061-T6"}}),
    );
    assert!(
        edited.report.warnings.iter().any(|w| w.contains(twin_a)),
        "missing warning for {twin_a}: {:?}",
        edited.report.warnings
    );
    assert!(
        edited
            .report
            .warnings
            .iter()
            .any(|w| w.contains(shared_row)),
        "missing warning for {shared_row}: {:?}",
        edited.report.warnings
    );
    let reopened =
        specify_pmi::part::load_bytes("ctc04-after-unrelated.step", edited.bytes).unwrap();
    let (again, _) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    let listed_again = unresolved_map(&again);
    assert_eq!(
        listed_again.get(twin_a).map(|(v, _)| v),
        Some(&json!("none"))
    );
    assert_eq!(
        listed_again.get(shared_row).map(|(v, _)| v),
        Some(&json!("0.5"))
    );

    // Answering the shared question explicitly resolves the collision and removes both from unresolved.
    let resolved = common::apply_edits(&reopened, json!({"none": [shared_row]}));
    assert!(
        !resolved
            .report
            .warnings
            .iter()
            .any(|w| w.contains(twin_a) || w.contains(shared_row)),
        "resolved question still warned: {:?}",
        resolved.report.warnings
    );
    let final_part = specify_pmi::part::load_bytes("ctc04-resolved.step", resolved.bytes).unwrap();
    let (final_analysis, final_warnings) =
        specify_pmi::api::analyse_reporting(&final_part).unwrap();
    assert!(
        final_analysis["resume"].get("unresolved").is_none(),
        "still unresolved after answering: {}",
        final_analysis["resume"]
    );
    assert!(final_warnings.is_empty(), "{final_warnings:?}");
    assert_eq!(
        final_analysis["resume"]["answers"][shared_row],
        json!("none")
    );
}

#[test]
fn cgb217_040_decisions_survive_in_file_across_saves_until_reanswered() {
    let Some(path) = common::case("corpus/cadgenbench_inputs/cgb217").input() else {
        return;
    };
    let bare = load(&path, None).unwrap();
    let base = specify_pmi::api::analyse(&bare).unwrap();
    let edits = common::approve_edits(
        &base,
        json!({"part.material": "6061-T6", "part.surface_finish": "none"})
            .as_object()
            .unwrap(),
    );
    let payload =
        common::read_json_gz(&common::fixtures().join("resume_040/cgb217.payload.json.gz"));
    let reopened = saved_with_payload(&bare, edits, &payload, "cgb217.saved-by-0.4.0.step");

    let (analysis, _) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert_eq!(
        analysis["resume_warning"].as_str(),
        Some(resume::NOT_REUSED_MESSAGE)
    );
    assert_eq!(analysis["resume"]["answers"], json!({}));
    let expected = payload["answers"].as_object().unwrap();
    let listed = unresolved_map(&analysis);
    assert_eq!(listed.len(), expected.len(), "{listed:?}");

    // 1. Unrelated material change keeps all 9 decisions in the file and warns.
    let unrelated = common::apply_edits(
        &reopened,
        json!({"change": {"part.material": {"expect": "6061-T6", "to": "7075-T6"}}}),
    );
    assert!(
        unrelated
            .report
            .warnings
            .iter()
            .any(|w| w.contains("part.surface_finish")),
        "{:?}",
        unrelated.report.warnings
    );
    let after_unrelated =
        specify_pmi::part::load_bytes("cgb217-after-material.step", unrelated.bytes).unwrap();
    let (a2, _) = specify_pmi::api::analyse_reporting(&after_unrelated).unwrap();
    assert_eq!(unresolved_map(&a2).len(), expected.len());

    // 2. Answering one unresolved question via PMI-writing `fill` removes only that one from
    // unresolved while preserving the remaining 8 decisions in the file.
    let partial = common::apply_edits(
        &after_unrelated,
        json!({"fill": {"part.surface_finish": "Ra 1.6"}}),
    );
    assert!(
        !partial
            .report
            .warnings
            .iter()
            .any(|w| w.contains("part.surface_finish")),
        "{:?}",
        partial.report.warnings
    );
    assert!(
        partial
            .report
            .warnings
            .iter()
            .any(|w| w.contains("diameter.runout:turned_steps:314")),
        "{:?}",
        partial.report.warnings
    );
    let after_partial =
        specify_pmi::part::load_bytes("cgb217-after-finish.step", partial.bytes).unwrap();
    let (a3, _) = specify_pmi::api::analyse_reporting(&after_partial).unwrap();
    assert_eq!(a3["part"]["surface_finish"], json!("Ra 1.6"));
    let remaining = unresolved_map(&a3);
    assert!(
        !remaining.contains_key("part.surface_finish"),
        "{remaining:?}"
    );
    assert_eq!(remaining.len(), expected.len() - 1, "{remaining:?}");
    for (id, val) in expected {
        if id != "part.surface_finish" {
            assert_eq!(&remaining[id].0, val, "{id}");
        }
    }
}

#[test]
fn accept_all_paths_do_not_write_unresolved_questions_under_old_or_new_id() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let dir = temp("accept-all-unresolved");
    let twin_a = "hole.position:hole_patterns.linear:25.26.27.28.29.30";
    let shared_new_id = "hole.position:hole_patterns.linear:59.60.61.62.63.64";
    // Store ONLY the old twin ID `twin_a` in `unreused` alongside `part.surface_finish`, so
    // every accept-all path must block `shared_new_id` through twin `Question.parts` matching.
    let saved = json!({
        "part.surface_finish": "none",
        twin_a: "none",
    });
    let mut payload = resume::payload(&ctc04, &Map::new()).unwrap();
    payload[resume::UNREUSED] = saved;
    let step_path = dir.join("ctc04-unresolved.step");
    let step_bytes = embed_payload_bytes(&ctc04, &payload);
    std::fs::write(&step_path, &step_bytes).unwrap();
    let part = load(&step_path, None).unwrap();
    let (analysis, _) = specify_pmi::api::analyse_reporting(&part).unwrap();

    // 1. `rules::with_all_defaults` and `api::apply(..., true)` (`--accept-defaults`):
    let given = json!({"part.material": "6061-T6"})
        .as_object()
        .unwrap()
        .clone();
    let defaults = specify_pmi::rules::with_all_defaults(&analysis, &given).unwrap();
    assert!(
        !defaults.contains_key("part.surface_finish"),
        "{defaults:?}"
    );
    assert!(!defaults.contains_key(shared_new_id), "{defaults:?}");
    assert!(!defaults.contains_key(twin_a), "{defaults:?}");
    assert!(
        defaults.contains_key("part.general_tolerance"),
        "{defaults:?}"
    );

    let intent = specify_pmi::api::apply(&analysis, &given, true).unwrap();
    assert!(
        !intent.part.contains_key("surface_finish"),
        "accept_defaults wrote surface_finish: {:?}",
        intent.part
    );
    assert!(
        !intent
            .requirements
            .iter()
            .any(|r| { r.get("question").and_then(Value::as_str) == Some(shared_new_id) }),
        "accept_defaults wrote blocked twin position"
    );

    // 2. Edit-list `accept_suggestions` under the new ID (and all gap rows):
    let gap_ids: Vec<String> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && r["id"] != "part.material")
        .filter(|r| !r["id"].as_str().unwrap().starts_with("hole.full_thread:"))
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    assert!(gap_ids.contains(&"part.surface_finish".to_string()));
    assert!(gap_ids.contains(&shared_new_id.to_string()));
    let bulk = common::apply_edits(
        &part,
        json!({"fill": {"part.material": "6061-T6"}, "accept_suggestions": gap_ids}),
    );
    let after_bulk = specify_pmi::part::load_bytes("after-bulk.step", bulk.bytes).unwrap();
    let (a_bulk, _) = specify_pmi::api::analyse_reporting(&after_bulk).unwrap();
    assert!(
        a_bulk["part"].get("surface_finish").is_none(),
        "accept_suggestions wrote surface_finish: {}",
        a_bulk["part"]
    );
    let shared_after = a_bulk["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == shared_new_id)
        .unwrap();
    assert_eq!(
        shared_after["state"], "gap",
        "accept_suggestions wrote {shared_after}"
    );
    let still_listed = unresolved_map(&a_bulk);
    assert!(still_listed.contains_key("part.surface_finish"));
    assert!(still_listed.contains_key(twin_a));

    // Passing the old ID in `accept_suggestions` is refused and writes nothing.
    let old_id_list =
        specify_pmi::edits::parse_value(json!({"accept_suggestions": [twin_a]})).unwrap();
    assert!(specify_pmi::writer::apply::apply(&part, &old_id_list).is_err());

    // 3. `session::Session` (`with_approved` and `save_edits` with `accept_suggestions`):
    let approved = json!({"part.surface_finish": "Ra 3.2"})
        .as_object()
        .unwrap()
        .clone();
    assert!(specify_pmi::session::with_approved(&analysis, &given, 0, &approved).is_err());
    let shared = std::sync::Arc::new(std::sync::Mutex::new(
        specify_pmi::session::Session::open(
            specify_pmi::session::Opened::read(&step_path).unwrap(),
            false,
        )
        .unwrap(),
    ));
    let session_list = specify_pmi::edits::parse_value(json!({
        "fill": {"part.material": "6061-T6"},
        "accept_suggestions": ["part.general_tolerance", "part.surface_finish", shared_new_id],
    }))
    .unwrap();
    let saved_session =
        specify_pmi::session::save_edits(&shared, None, &session_list, "page").unwrap();
    let session_part = load(Path::new(&saved_session.path), None).unwrap();
    let (a_session, _) = specify_pmi::api::analyse_reporting(&session_part).unwrap();
    assert_eq!(a_session["part"]["general_tolerance"], json!("ISO 2768-m"));
    assert!(a_session["part"].get("surface_finish").is_none());
    assert!(unresolved_map(&a_session).contains_key("part.surface_finish"));

    // 4. An explicit `fill` by the user works, writes the answer, and clears it from unresolved;
    // and in-memory `api::review` stops listing `saved_answer_unresolved` once re-answered.
    let reanswered = json!({
        "part.material": "6061-T6",
        "part.surface_finish": "Ra 1.6",
        shared_new_id: "0.2",
    })
    .as_object()
    .unwrap()
    .clone();
    let rev = specify_pmi::api::review(&analysis, &reanswered).unwrap();
    assert!(
        !rev["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["code"] == "saved_answer_unresolved"),
        "re-answered questions still listed in problems: {}",
        rev["problems"]
    );
    let filled = common::apply_edits(
        &session_part,
        json!({"fill": {"part.surface_finish": "Ra 1.6", shared_new_id: "0.2"}}),
    );
    let after_fill = specify_pmi::part::load_bytes("after-fill.step", filled.bytes).unwrap();
    let (a_fill, _) = specify_pmi::api::analyse_reporting(&after_fill).unwrap();
    assert_eq!(a_fill["part"]["surface_finish"], json!("Ra 1.6"));
    assert!(
        a_fill["resume"].get("unresolved").is_none(),
        "still unresolved after explicit fill: {}",
        a_fill["resume"]
    );
}

#[test]
fn real_geometry_edit_lists_all_saved_answers_and_applies_none() {
    let old_thick = load(
        &common::fixtures().join("revisions/plate_thickened.old.step.gz"),
        None,
    )
    .unwrap();
    let new_thick = load(
        &common::fixtures().join("revisions/plate_thickened.new.step.gz"),
        None,
    )
    .unwrap();
    let saved = json!({
        "part.locating": specify_pmi::rules::LOCATING[1],
        "part.surface_finish": "none",
        "part.coating": "None (as machined)",
        "part.notes": [],
        "datum.C": [],
    });
    let old_payload = resume::payload(&old_thick, saved.as_object().unwrap()).unwrap();
    let edited = specify_pmi::part::load_bytes(
        "plate-thickened-edited.step",
        embed_payload_bytes(&new_thick, &old_payload),
    )
    .unwrap();

    assert!(answers_for(&edited).unwrap().is_none());
    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&edited).unwrap();
    assert_eq!(
        analysis["resume_warning"].as_str(),
        Some(resume::NOT_REUSED_MESSAGE)
    );
    assert!(warnings.iter().any(|w| w == resume::NOT_REUSED_MESSAGE));
    // No saved answer may be applied, not even part-level choices like part.locating or part.coating.
    assert_eq!(analysis["resume"]["answers"], json!({}));
    let listed = unresolved_map(&analysis);
    assert_eq!(listed.len(), saved.as_object().unwrap().len(), "{listed:?}");
    for (id, val) in saved.as_object().unwrap() {
        assert_eq!(&listed[id].0, val, "{id}");
    }
    let defaults = specify_pmi::rules::with_all_defaults(
        &analysis,
        json!({"part.material": "steel"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(!defaults.contains_key("part.locating"));
    assert!(!defaults.contains_key("part.surface_finish"));
}

#[test]
fn ambiguous_and_colliding_twin_answers_are_kept_and_listed_never_guessed() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let twin_a = "hole.position:hole_patterns.linear:25.26.27.28.29.30";
    let shared_row = "hole.position:hole_patterns.linear:59.60.61.62.63.64";
    let twin2_a = "hole.position:hole_patterns.linear:95.96.97.110.111.112.130.131.132.133.134.135";
    let shared2_row =
        "hole.position:hole_patterns.linear:101.102.103.104.105.106.118.119.120.121.122.123";

    // Even when two saved twin answers have the SAME value ("none"), colliding saved answers must
    // not be guessed or silently merged; both are kept and listed in resume.unresolved.
    for answers in [
        json!({twin_a: "none", shared_row: "none"}),
        json!({twin_a: "none", shared_row: "0.5", twin2_a: "none", shared2_row: "none"}),
    ] {
        let payload = resume::payload(&ctc04, answers.as_object().unwrap()).unwrap();
        let reopened = specify_pmi::part::load_bytes(
            "ctc04-twin-collide.step",
            embed_payload_bytes(&ctc04, &payload),
        )
        .unwrap();
        let (analysis, _) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
        for id in [twin_a, shared_row, twin2_a, shared2_row] {
            assert!(
                analysis["resume"]["answers"].get(id).is_none(),
                "colliding twin answer applied for {id}: {}",
                analysis["resume"]
            );
        }
        let listed = unresolved_map(&analysis);
        for (k, v) in answers.as_object().unwrap() {
            assert_eq!(
                listed.get(k).map(|(got, _)| got),
                Some(v),
                "missing {k} in {listed:?}"
            );
        }
        let row = analysis["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == shared_row)
            .unwrap();
        assert_eq!(row["state"], "gap", "{row}");
        assert!(
            row["suggestion"].is_null(),
            "blocked twin still suggested: {row}"
        );
    }
}

fn unresolved_pairs(analysis: &Value) -> Vec<(String, Value)> {
    analysis["resume"]["unresolved"]
        .as_array()
        .unwrap_or_else(|| panic!("expected resume.unresolved array in {}", analysis["resume"]))
        .iter()
        .map(|u| (u["id"].as_str().unwrap().to_string(), u["answer"].clone()))
        .collect()
}

#[test]
fn collisions_between_unreused_and_active_answers_keep_and_list_both() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let twin_a = "hole.position:hole_patterns.linear:25.26.27.28.29.30";
    let shared_row = "hole.position:hole_patterns.linear:59.60.61.62.63.64";

    // Both a same-ID collision (`part.coating` in both `unreused` and `answers` with different
    // values) and a shared-row collision (`twin_a` in `unreused` vs `shared_row` in `answers`).
    let active = json!({
        "part.coating": "Anodised",
        shared_row: "0.5",
    });
    let mut payload = resume::payload(&ctc04, active.as_object().unwrap()).unwrap();
    payload[resume::UNREUSED] = json!({
        "part.coating": "None (as machined)",
        twin_a: "none",
    });
    let part = specify_pmi::part::load_bytes(
        "ctc04-unreused-active-collision.step",
        embed_payload_bytes(&ctc04, &payload),
    )
    .unwrap();

    let (analysis, _) = specify_pmi::api::analyse_reporting(&part).unwrap();
    for id in ["part.coating", twin_a, shared_row] {
        assert!(
            analysis["resume"]["answers"].get(id).is_none(),
            "colliding answer {id} must not be applied: {}",
            analysis["resume"]
        );
    }
    let pairs = unresolved_pairs(&analysis);
    for expected in [
        ("part.coating".to_string(), json!("None (as machined)")),
        ("part.coating".to_string(), json!("Anodised")),
        (twin_a.to_string(), json!("none")),
        (shared_row.to_string(), json!("0.5")),
    ] {
        assert!(
            pairs.contains(&expected),
            "missing {expected:?} in {pairs:?}"
        );
    }

    // Both values for both collisions must survive an unrelated edit-list save in the file.
    let edited = common::apply_edits(&part, json!({"fill": {"part.material": "6061-T6"}}));
    let reopened =
        specify_pmi::part::load_bytes("ctc04-collision-saved.step", edited.bytes).unwrap();
    let (after, _) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    let after_pairs = unresolved_pairs(&after);
    for expected in [
        ("part.coating".to_string(), json!("None (as machined)")),
        ("part.coating".to_string(), json!("Anodised")),
        (twin_a.to_string(), json!("none")),
        (shared_row.to_string(), json!("0.5")),
    ] {
        assert!(
            after_pairs.contains(&expected),
            "after save, missing {expected:?} in {after_pairs:?}"
        );
    }
}

#[test]
fn whole_intent_save_reanswering_moved_twin_drops_old_id_and_none_answers_keeps_listed() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let twin_a = "hole.position:hole_patterns.linear:25.26.27.28.29.30";
    let shared_row = "hole.position:hole_patterns.linear:59.60.61.62.63.64";

    // 1. Re-answering CTC-04 rd's new row id in a whole-intent save must not leave the old twin
    // id stored beside it.
    let saved = json!({
        twin_a: "none",
        "part.coating": "None (as machined)",
    });
    let payload = resume::payload(&ctc04, saved.as_object().unwrap()).unwrap();
    let with_twin = specify_pmi::part::load_bytes(
        "ctc04-twin-whole.step",
        embed_payload_bytes(&ctc04, &payload),
    )
    .unwrap();
    let a = specify_pmi::api::analyse(&with_twin).unwrap();
    assert_eq!(a["resume"]["answers"][shared_row], json!("none"));

    let mut given = a["resume"]["answers"].as_object().unwrap().clone();
    given.insert("part.material".into(), json!("6061-T6"));
    given.insert(shared_row.into(), json!("0.2"));
    let intent = apply(&a, Value::Object(given.clone()));
    let (bytes, _) = specify_pmi::writer::write_bytes(&with_twin, &intent, Some(&given)).unwrap();
    let raw_payload = stored(&bytes).remove(&0).unwrap();
    assert!(
        raw_payload["answers"].get(twin_a).is_none(),
        "old twin id left stored beside new answer: {raw_payload:?}"
    );
    let reopened = specify_pmi::part::load_bytes("ctc04-twin-reanswered.step", bytes).unwrap();
    let (a_reopened, _) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert!(
        a_reopened["resume"].get("unresolved").is_none(),
        "stale twin id created conflict/unresolved: {}",
        a_reopened["resume"]
    );
    assert!(a_reopened["resume"]["answers"].get(twin_a).is_none());

    // 2. A whole-intent save with `answers: None` must not delete listed answers (whether stored
    // in `unreused` or coming from a Changed `NotReused` payload).
    let old_thick = load(
        &common::fixtures().join("revisions/plate_thickened.old.step.gz"),
        None,
    )
    .unwrap();
    let new_thick_bare = load(
        &common::fixtures().join("revisions/plate_thickened.new.step.gz"),
        None,
    )
    .unwrap();
    let changed_payload = resume::payload(
        &old_thick,
        json!({"part.surface_finish": "none", "part.coating": "None (as machined)"})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let changed_part = specify_pmi::part::load_bytes(
        "thick-changed.step",
        embed_payload_bytes(&new_thick_bare, &changed_payload),
    )
    .unwrap();
    let a_changed = specify_pmi::api::analyse(&changed_part).unwrap();
    let mut only_mat = Map::new();
    only_mat.insert("part.material".into(), json!("6061-T6"));
    let intent_none = specify_pmi::api::preview(&a_changed, &only_mat).unwrap();
    let (none_bytes, _) =
        specify_pmi::writer::write_bytes(&changed_part, &intent_none, None).unwrap();
    let after_none = specify_pmi::part::load_bytes("thick-after-none.step", none_bytes).unwrap();
    let (a_after_none, _) = specify_pmi::api::analyse_reporting(&after_none).unwrap();
    let listed = unresolved_map(&a_after_none);
    assert_eq!(
        listed.get("part.surface_finish").map(|(v, _)| v),
        Some(&json!("none")),
        "save with answers: None deleted listed surface_finish: {listed:?}"
    );
    assert_eq!(
        listed.get("part.coating").map(|(v, _)| v),
        Some(&json!("None (as machined)")),
        "save with answers: None deleted listed coating: {listed:?}"
    );

    // Also when the part already has Specify PMI and a marked verified payload (`cleaning` path):
    let saved_verified = common::apply_edits(
        &after_none,
        json!({"fill": {"part.edges": "Deburr only", "part.heat_treatment": "None"}}),
    );
    let verified_with_unreused =
        specify_pmi::part::load_bytes("thick-verified-unreused.step", saved_verified.bytes)
            .unwrap();
    // What makes the save replace the stored payload: verified answers on a part with PMI.
    assert!(answers_for(&verified_with_unreused).unwrap().is_some());
    let a_ver = specify_pmi::api::analyse(&verified_with_unreused).unwrap();
    assert_eq!(a_ver["resume"]["answers"]["part.heat_treatment"], "None");
    let mut add_tol = Map::new();
    add_tol.insert("part.material".into(), json!("6061-T6"));
    add_tol.insert("part.edges".into(), json!("Deburr only"));
    add_tol.insert("part.general_tolerance".into(), json!("ISO 2768-m"));
    let intent_ver_none = specify_pmi::api::preview(&a_ver, &add_tol).unwrap();
    let (ver_none_bytes, _) =
        specify_pmi::writer::write_bytes(&verified_with_unreused, &intent_ver_none, None).unwrap();
    let after_ver_none =
        specify_pmi::part::load_bytes("thick-after-ver-none.step", ver_none_bytes).unwrap();
    let (a_after_ver_none, _) = specify_pmi::api::analyse_reporting(&after_ver_none).unwrap();
    let listed_ver = unresolved_map(&a_after_ver_none);
    assert_eq!(
        listed_ver.get("part.surface_finish").map(|(v, _)| v),
        Some(&json!("none")),
        "cleaning save with answers: None deleted listed surface_finish: {listed_ver:?}"
    );
    assert_eq!(
        a_after_ver_none["resume"]["answers"]["part.heat_treatment"],
        "None"
    );
}

#[test]
fn twin_row_no_pmi_general_location_keeps_mark_when_id_moves() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let old_loc = "hole.location:hole_patterns.linear:25.26.27.28.29.30";
    let new_loc = "hole.location:hole_patterns.linear:59.60.61.62.63.64";

    let saved = json!({
        "part.locating": specify_pmi::rules::LOCATING[1],
        old_loc: "general",
    });
    let mut payload = resume::payload(&ctc04, saved.as_object().unwrap()).unwrap();
    payload[specify_pmi::feature_table::NO_PMI] = json!([old_loc]);
    let part = specify_pmi::part::load_bytes(
        "ctc04-twin-no-pmi.step",
        embed_payload_bytes(&ctc04, &payload),
    )
    .unwrap();

    let (analysis, warnings) = specify_pmi::api::analyse_reporting(&part).unwrap();
    assert!(
        analysis["resume"].get("dropped_answers").is_none(),
        "moved no_pmi twin answer was dropped: {}",
        analysis["resume"]
    );
    assert!(
        analysis["resume"].get("unresolved").is_none(),
        "moved no_pmi twin answer unresolved: {}",
        analysis["resume"]
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(analysis["resume"]["answers"][new_loc], json!("general"));
    let row = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == new_loc)
        .unwrap();
    assert_eq!(row["state"], "decided_none", "{row}");

    // Saving an unrelated edit keeps the `no_pmi` mark on `new_loc` so it survives a second reopen.
    let edited = common::apply_edits(&part, json!({"fill": {"part.material": "6061-T6"}}));
    let reopened =
        specify_pmi::part::load_bytes("ctc04-twin-no-pmi-saved.step", edited.bytes).unwrap();
    let (again, again_warnings) = specify_pmi::api::analyse_reporting(&reopened).unwrap();
    assert!(
        again["resume"].get("dropped_answers").is_none(),
        "{}",
        again["resume"]
    );
    assert!(again_warnings.is_empty(), "{again_warnings:?}");
    assert_eq!(again["resume"]["answers"][new_loc], json!("general"));
}

#[test]
fn answering_feature_with_contained_face_numbers_does_not_clear_listed_answer() {
    let corners = load(
        &fixture("four_corner_holes_are_quiddity_rectangle_with_members"),
        None,
    )
    .unwrap();
    let base = specify_pmi::api::analyse(&corners).unwrap();
    let pattern = base["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| {
            f["id"]
                .as_str()
                .unwrap_or_default()
                .starts_with("hole_patterns.")
        })
        .unwrap();
    let pattern_id = pattern["id"].as_str().unwrap().to_string();
    let pattern_prefix = pattern_id.rsplit_once(':').unwrap().0;
    let member_id = pattern["members"][0].as_str().unwrap().to_string();
    let pattern_faces: Vec<u64> = pattern["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let subset_pattern_id = format!("{pattern_prefix}:{}.{}", pattern_faces[0], pattern_faces[1]);
    let q_pattern = format!("hole.function:{pattern_id}");
    let q_member = format!("hole.function:{member_id}");
    let q_subset = format!("hole.function:{subset_pattern_id}");

    // Start from a Changed payload (`resume_warning` set) carrying answers whose feature faces are
    // merely contained in `pattern_id` (both as a `members` entry and as a face-number subset),
    // while `Question.parts` of `q_pattern` contains neither.
    let old_thick = load(
        &common::fixtures().join("revisions/plate_thickened.old.step.gz"),
        None,
    )
    .unwrap();
    let old_payload = resume::payload(
        &old_thick,
        json!({&q_member: "general", &q_subset: "general"})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let changed = specify_pmi::part::load_bytes(
        "corners-changed.step",
        embed_payload_bytes(&corners, &old_payload),
    )
    .unwrap();

    let pattern_ans = base["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == q_pattern)
        .unwrap()["suggestion"]
        .clone();
    assert!(!pattern_ans.is_null());

    // 1. Before any save (with `resume_warning` present), answering `q_pattern` must not clear
    // either listed answer in review.
    let (a_changed, _) = specify_pmi::api::analyse_reporting(&changed).unwrap();
    assert!(a_changed.get("resume_warning").is_some());
    let rev = specify_pmi::api::review(
        &a_changed,
        json!({&q_pattern: pattern_ans}).as_object().unwrap(),
    )
    .unwrap();
    let problem_questions: Vec<&str> = rev["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["code"] == "saved_answer_unresolved")
        .filter_map(|p| p["about"].as_str())
        .collect();
    assert!(
        problem_questions.contains(&q_member.as_str()),
        "{problem_questions:?}"
    );
    assert!(
        problem_questions.contains(&q_subset.as_str()),
        "{problem_questions:?}"
    );

    // 2. Save an unrelated edit so `resume_warning` is removed, then answer `q_pattern`: neither
    // listed answer may be cleared!
    let saved1 = common::apply_edits(&changed, json!({"fill": {"part.material": "steel"}}));
    let after1 = specify_pmi::part::load_bytes("corners-saved1.step", saved1.bytes).unwrap();
    let (a1, _) = specify_pmi::api::analyse_reporting(&after1).unwrap();
    assert!(a1.get("resume_warning").is_none());

    let pattern_default = a1["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == q_pattern)
        .unwrap()["suggestion"]
        .clone();
    assert!(
        !pattern_default.is_null(),
        "q_pattern should not be blocked by contained faces"
    );
    let saved2 = common::apply_edits(&after1, json!({"fill": {&q_pattern: pattern_default}}));
    let after2 = specify_pmi::part::load_bytes("corners-saved2.step", saved2.bytes).unwrap();
    let (a2, _) = specify_pmi::api::analyse_reporting(&after2).unwrap();
    let listed = unresolved_map(&a2);
    assert!(
        listed.contains_key(&q_member),
        "answering {q_pattern} cleared member {q_member}: {listed:?}"
    );
    assert!(
        listed.contains_key(&q_subset),
        "answering {q_pattern} cleared face-subset {q_subset}: {listed:?}"
    );
}

#[test]
fn accept_all_skips_listed_general_rows_across_moved_or_uncertain_faces() {
    // 1a. Unique `length:` match whose new id has different faces (`length:planes:0-8` ->
    // `length:planes:0.4-8` on `face_grooves.step`, where end faces 0 and 4 are coplanar).
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let mut fg_payload = resume::payload(&fg, &Map::new()).unwrap();
    fg_payload[resume::UNREUSED] = json!({"length:planes:0-8": "none"});
    let fg_listed = specify_pmi::part::load_bytes(
        "fg-listed-length.step",
        embed_payload_bytes(&fg, &fg_payload),
    )
    .unwrap();
    let (a_fg, _) = specify_pmi::api::analyse_reporting(&fg_listed).unwrap();
    let fg_defaults = specify_pmi::rules::with_all_defaults(
        &a_fg,
        json!({"part.material": "steel"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(
        !fg_defaults.contains_key("length:planes:0.4-8"),
        "accept-all defaulted moved length:planes:0.4-8: {fg_defaults:?}"
    );

    // 1b. Ambiguous `length:` match across moved faces on `spindle.step` (`length:planes:0-8`
    // could be `0-10` or `8-10`, while `4-10` is unrelated).
    let spindle = load(&common::fixtures().join("spindle.step"), None).unwrap();
    let mut payload = resume::payload(&spindle, &Map::new()).unwrap();
    payload[resume::UNREUSED] = json!({"length:planes:0-8": "none"});
    let spindle_listed = specify_pmi::part::load_bytes(
        "spindle-listed-length.step",
        with_payload_bytes(&spindle.bytes, &payload),
    )
    .unwrap();
    let (a_spindle, _) = specify_pmi::api::analyse_reporting(&spindle_listed).unwrap();
    let defaults = specify_pmi::rules::with_all_defaults(
        &a_spindle,
        json!({"part.material": "steel"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(
        !defaults.contains_key("length:planes:8-10")
            && !defaults.contains_key("length:planes:0-10"),
        "accept-all defaulted moved/ambiguous length row: {defaults:?}"
    );
    assert!(
        defaults.contains_key("length:planes:4-10"),
        "unblocked length row should still default: {defaults:?}"
    );
    let edited = common::apply_edits(
        &spindle_listed,
        json!({
            "fill": {"part.material": "steel"},
            "accept_suggestions": ["length:planes:8-10", "length:planes:4-10"],
        }),
    );
    let after = specify_pmi::part::load_bytes("spindle-after-accept.step", edited.bytes).unwrap();
    let (a_after, _) = specify_pmi::api::analyse_reporting(&after).unwrap();
    let row_8_10 = a_after["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "length:planes:8-10")
        .unwrap();
    assert_eq!(
        row_8_10["state"], "gap",
        "accept_suggestions wrote {row_8_10}"
    );
    assert!(unresolved_map(&a_after).contains_key("length:planes:0-8"));

    // 2. `location:` row whose new id has different reference plane faces (`location:holes:0-7`
    // -> `location:holes:10-7` on `spindle.step`).
    let mut loc_payload = resume::payload(&spindle, &Map::new()).unwrap();
    loc_payload[resume::UNREUSED] = json!({"location:holes:0-7": "none"});
    let spindle_loc = specify_pmi::part::load_bytes(
        "spindle-listed-loc.step",
        with_payload_bytes(&spindle.bytes, &loc_payload),
    )
    .unwrap();
    let (a_spindle_loc, _) = specify_pmi::api::analyse_reporting(&spindle_loc).unwrap();
    let loc_defaults = specify_pmi::rules::with_all_defaults(
        &a_spindle_loc,
        json!({"part.material": "steel"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(
        !loc_defaults.contains_key("location:holes:10-7"),
        "accept-all defaulted moved location row location:holes:10-7: {loc_defaults:?}"
    );

    // 3. Uncertain match (unmatchable or Changed faces): leave the question unanswered.
    let mut uncertain_payload = resume::payload(&spindle, &Map::new()).unwrap();
    uncertain_payload[resume::UNREUSED] = json!({"length:planes:99-100": "none"});
    let spindle_uncertain = specify_pmi::part::load_bytes(
        "spindle-uncertain-length.step",
        with_payload_bytes(&spindle.bytes, &uncertain_payload),
    )
    .unwrap();
    let (a_uncertain, _) = specify_pmi::api::analyse_reporting(&spindle_uncertain).unwrap();
    let uncertain_defaults = specify_pmi::rules::with_all_defaults(
        &a_uncertain,
        json!({"part.material": "steel"}).as_object().unwrap(),
    )
    .unwrap();
    assert!(
        !uncertain_defaults.keys().any(|k| k.starts_with("length:")),
        "uncertain listed length answer still defaulted length rows: {uncertain_defaults:?}"
    );
}

#[test]
fn clearing_or_reanswering_moved_or_same_value_row_settles_listed_and_marks_changed() {
    let Some(ctc04) = ctc04rd_prepared_for_position() else {
        return;
    };
    let twin_a = "hole.position:hole_patterns.linear:25.26.27.28.29.30";
    let shared_row = "hole.position:hole_patterns.linear:59.60.61.62.63.64";

    let mut payload = resume::payload(&ctc04, &Map::new()).unwrap();
    payload[resume::UNREUSED] = json!({twin_a: "none"});
    let with_moved = specify_pmi::part::load_bytes(
        "ctc04-clear-moved.step",
        embed_payload_bytes(&ctc04, &payload),
    )
    .unwrap();

    // 1. Clearing the moved row by its current ID settles `twin_a` and reports a change, not unchanged.
    let clear_list = specify_pmi::edits::parse_value(json!({"clear": [shared_row]})).unwrap();
    let cleared = specify_pmi::writer::apply::apply(&with_moved, &clear_list).unwrap();
    assert!(
        !cleared.unchanged,
        "clear of listed moved row reported unchanged"
    );
    assert!(
        cleared.outcome.unchanged.is_empty(),
        "clear reported in outcome.unchanged: {:?}",
        cleared.outcome.unchanged
    );
    let after_clear =
        specify_pmi::part::load_bytes("ctc04-after-clear.step", cleared.bytes).unwrap();
    let (a_clear, _) = specify_pmi::api::analyse_reporting(&after_clear).unwrap();
    assert!(
        a_clear["resume"].get("unresolved").is_none(),
        "clear of current row left old twin id listed: {}",
        a_clear["resume"]
    );

    // 2. Re-answering the moved row with the SAME value ("none") settles `twin_a` too.
    let same_list = specify_pmi::edits::parse_value(json!({"none": [shared_row]})).unwrap();
    let reanswered = specify_pmi::writer::apply::apply(&with_moved, &same_list).unwrap();
    assert!(!reanswered.unchanged);
    assert!(reanswered.outcome.unchanged.is_empty());
    let after_reanswer =
        specify_pmi::part::load_bytes("ctc04-after-reanswer.step", reanswered.bytes).unwrap();
    let (a_reanswer, _) = specify_pmi::api::analyse_reporting(&after_reanswer).unwrap();
    assert!(a_reanswer["resume"].get("unresolved").is_none());
    assert_eq!(a_reanswer["resume"]["answers"][shared_row], json!("none"));

    // 3. Direct clear of a listed gap answer reports a change (not in `outcome.unchanged`).
    let plate = load(&fixture("plate"), None).unwrap();
    let mut p_payload = resume::payload(&plate, &Map::new()).unwrap();
    p_payload[resume::UNREUSED] = json!({"part.surface_finish": "none"});
    let plate_listed = specify_pmi::part::load_bytes(
        "plate-clear-direct.step",
        embed_payload_bytes(&plate, &p_payload),
    )
    .unwrap();
    let direct_clear =
        specify_pmi::edits::parse_value(json!({"clear": ["part.surface_finish"]})).unwrap();
    let applied_direct = specify_pmi::writer::apply::apply(&plate_listed, &direct_clear).unwrap();
    assert!(!applied_direct.unchanged);
    assert!(
        applied_direct.outcome.unchanged.is_empty(),
        "direct clear reported in outcome.unchanged: {:?}",
        applied_direct.outcome.unchanged
    );
    let after_direct =
        specify_pmi::part::load_bytes("plate-after-direct.step", applied_direct.bytes).unwrap();
    assert!(
        specify_pmi::api::analyse(&after_direct).unwrap()["resume"]
            .get("unresolved")
            .is_none()
    );

    // 4. Re-answering with the same value already stated in the file's PMI settles a listed answer.
    let plate_stated_raw =
        common::apply_edits(&plate, json!({"fill": {"part.surface_finish": "Ra 3.2"}}));
    let plate_stated =
        specify_pmi::part::load_bytes("plate-stated.step", plate_stated_raw.bytes).unwrap();
    let mut stated_payload = resume::payload(&plate_stated, &Map::new()).unwrap();
    stated_payload[resume::UNREUSED] = json!({"part.surface_finish": "none"});
    let plate_stated_listed = specify_pmi::part::load_bytes(
        "plate-stated-listed.step",
        embed_payload_bytes(&plate_stated, &stated_payload),
    )
    .unwrap();
    let restate =
        specify_pmi::edits::parse_value(json!({"fill": {"part.surface_finish": "Ra 3.2"}}))
            .unwrap();
    let applied_restate =
        specify_pmi::writer::apply::apply(&plate_stated_listed, &restate).unwrap();
    assert!(
        !applied_restate.unchanged,
        "re-answering with already-stated value left file unchanged without settling unresolved"
    );
    assert!(applied_restate.outcome.unchanged.is_empty());
    let after_restate =
        specify_pmi::part::load_bytes("plate-after-restate.step", applied_restate.bytes).unwrap();
    let a_restate = specify_pmi::api::analyse(&after_restate).unwrap();
    assert_eq!(a_restate["part"]["surface_finish"], json!("Ra 3.2"));
    assert!(
        a_restate["resume"].get("unresolved").is_none(),
        "re-answering with same value did not settle unresolved: {}",
        a_restate["resume"]
    );
}

#[test]
fn mcp_open_and_read_pmi_agree_resumed_is_false_on_changed_part() {
    let dir = temp("mcp-changed-resumed").canonicalize().unwrap();
    let old_thick = load(
        &common::fixtures().join("revisions/plate_thickened.old.step.gz"),
        None,
    )
    .unwrap();
    let new_thick = load(
        &common::fixtures().join("revisions/plate_thickened.new.step.gz"),
        None,
    )
    .unwrap();
    let old_payload = resume::payload(
        &old_thick,
        json!({"part.surface_finish": "none", "part.coating": "None (as machined)"})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let path = dir.join("changed.step");
    std::fs::write(&path, embed_payload_bytes(&new_thick, &old_payload)).unwrap();

    let mut server = specify_pmi::mcp::Server::new(std::slice::from_ref(&dir)).unwrap();
    let call_tool = |server: &mut specify_pmi::mcp::Server, name: &str, args: Value| -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": args,
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": specify_pmi::mcp::MODERN,
                    "io.modelcontextprotocol/clientCapabilities": {},
                },
            },
        });
        let reply = server.handle(&req, None).body.unwrap();
        assert_eq!(reply["result"]["isError"], json!(false), "{name}: {reply}");
        reply["result"]["structuredContent"].clone()
    };

    let opened = call_tool(&mut server, "open", json!({"path": path}));
    let doc = opened["doc"].as_str().unwrap().to_string();
    let pmi = call_tool(&mut server, "read_pmi", json!({"doc": doc}));
    assert_eq!(opened["resumed"], json!(false), "{opened}");
    assert_eq!(
        pmi["resumed"], opened["resumed"],
        "open and read_pmi disagreed on resumed: open={opened}, read_pmi={pmi}"
    );
    assert!(
        pmi.get("saved_answers").is_none(),
        "changed part exposed saved_answers on read_pmi: {pmi}"
    );
}

#[test]
fn edit_list_save_warns_when_dropping_unasked_stored_answer() {
    let dir = temp("edit-list-unasked-d11");
    let given = json!({
        "part.material": "6082-T6",
        "part.locating": specify_pmi::rules::LOCATING[1],
        "datum.A": [2],
        "datum.B": [1],
        "datum.C": [0],
    });
    let (out, _) = written_plate(&dir, &given);
    let raw = std::fs::read(&out).unwrap();
    let mut payload = Value::Object(stored(&raw).remove(&0).unwrap());
    payload["answers"]["datum.A.flatness"] = json!("none");
    let older = specify_pmi::part::load_bytes("older-d11.step", with_payload_bytes(&raw, &payload))
        .unwrap();

    let (analysis, _) = specify_pmi::api::analyse_reporting(&older).unwrap();
    assert_eq!(
        analysis["resume"]["dropped_answers"][0]["id"],
        json!("datum.A.flatness")
    );

    let applied = common::apply_edits(&older, json!({"fill": {"part.coating": "Anodised"}}));
    let expected = "saved answer datum.A.flatness ('none'): its question is not asked when \
                    part.locating is '± dimensions'; it was not stored again";
    assert!(
        applied.report.warnings.iter().any(|w| w == expected),
        "edit-list save did not warn about dropped unasked answer: {:?}",
        applied.report.warnings
    );
    // Decision D11 stands: the unasked answer is still dropped on save, not stored again.
    let saved_payload = stored(&applied.bytes).remove(&0).unwrap();
    assert!(saved_payload["answers"].get("datum.A.flatness").is_none());
    assert!(saved_payload.get(resume::UNREUSED).is_none());
}

/// An answer kept only in the saved record because it wrote no PMI ("general" on a location) is
/// named by the save that drops it, in an edit list's warnings and in a whole save's
/// `not_written` (D11).
#[test]
fn a_dropped_general_answer_is_named_by_every_save() {
    let open = |bytes: Vec<u8>| specify_pmi::part::load_bytes("plate.step", bytes).unwrap();
    let plate = load(&common::fixtures().join("parts/plate.step"), None).unwrap();
    let located = common::apply_edits(
        &plate,
        json!({"fill": {
            "part.material": "6061-T6", "part.locating": "± dimensions",
            "datum.A": [2], "datum.B": [1], "datum.C": [0],
            "hole.function:holes:12": "general", "hole.location:holes:12": "general",
        }}),
    );
    let cleared = common::apply_edits(&open(located.bytes), json!({"clear": ["part.locating"]}));
    let part = open(cleared.bytes);
    let a = specify_pmi::api::analyse(&part).unwrap();
    assert_eq!(
        a["resume"]["dropped_answers"][0]["id"],
        "hole.location:holes:12"
    );
    let named = |lines: &[String]| {
        lines
            .iter()
            .any(|w| w.starts_with("saved answer hole.location:holes:12 ('general')"))
    };

    let edited = common::apply_edits(
        &part,
        json!({"fill": {"part.coating": "None (as machined)"}}),
    );
    assert!(named(&edited.report.warnings), "{:?}", edited.report);

    let mut given = a["resume"]["answers"].as_object().unwrap().clone();
    given.insert("part.material".into(), json!("6061-T6"));
    let intent = apply(&a, Value::Object(given.clone()));
    let (_, report) = specify_pmi::writer::write_bytes(&part, &intent, Some(&given)).unwrap();
    assert!(named(&report.not_written), "{report:?}");
}

/// A symmetric part turned end for end keeps its part-level answers and lists the others; an
/// unrelated save keeps the listed ones in the file.
#[test]
fn an_unrelated_save_of_a_turned_symmetric_part_keeps_its_listed_answers() {
    let length = "length:planes:0.4-8";
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let saved = common::apply_edits(
        &fg,
        json!({"fill": {"part.coating": "None (as machined)", length: "none"}}),
    );
    let turned =
        specify_pmi::part::load_bytes("turned.step", flip_face_grooves_end_for_end(&saved.bytes))
            .unwrap();
    let a = specify_pmi::api::analyse(&turned).unwrap();
    assert_eq!(
        a["resume"]["answers"]["part.coating"], "None (as machined)",
        "{}",
        a["resume"]
    );
    let listed = (length.to_string(), json!("none"));
    assert!(unresolved_pairs(&a).contains(&listed));

    let edited = common::apply_edits(&turned, json!({"fill": {"part.material": "6061-T6"}}));
    let back = specify_pmi::part::load_bytes("turned.step", edited.bytes).unwrap();
    let a = specify_pmi::api::analyse(&back).unwrap();
    assert_eq!(a["resume"]["answers"]["part.coating"], "None (as machined)");
    assert!(unresolved_pairs(&a).contains(&listed), "{}", a["resume"]);
}

/// A general row's answer that follows its moved reference onto a row with a listed answer
/// collides with it: neither is applied and both are listed, also after a save.
#[test]
fn a_general_answer_following_its_datum_onto_a_listed_answer_lists_both() {
    let (active, listed) = ("length:planes:1-21", "length:planes:3-21");
    let plate = load(
        &common::fixtures().join("parts/general_locations_plate.step"),
        None,
    )
    .unwrap();
    let based = common::apply_edits(
        &plate,
        json!({"fill": {"datum.A": [2], "datum.B": [3], "datum.C": [0]}}),
    );
    let based = specify_pmi::part::load_bytes("plate.step", based.bytes).unwrap();
    let mut payload =
        resume::payload(&based, json!({active: "none"}).as_object().unwrap()).unwrap();
    payload[resume::UNREUSED] = json!({listed: "12 ±0.2 from B"});
    let part =
        specify_pmi::part::load_bytes("plate.step", embed_payload_bytes(&based, &payload)).unwrap();
    let a = specify_pmi::api::analyse(&part).unwrap();
    let both = |a: &Value| {
        let answers: Vec<Value> = unresolved_pairs(a).into_iter().map(|(_, v)| v).collect();
        assert!(answers.contains(&json!("none")), "{}", a["resume"]);
        assert!(
            answers.contains(&json!("12 ±0.2 from B")),
            "{}",
            a["resume"]
        );
        for id in [active, listed] {
            assert!(a["resume"]["answers"].get(id).is_none(), "{}", a["resume"]);
        }
    };
    both(&a);
    let edited = common::apply_edits(&part, json!({"fill": {"part.material": "6061-T6"}}));
    both(
        &specify_pmi::api::analyse(
            &specify_pmi::part::load_bytes("plate.step", edited.bytes).unwrap(),
        )
        .unwrap(),
    );

    let mut given = a["resume"]["answers"].as_object().unwrap().clone();
    given.insert("part.material".into(), json!("6061-T6"));
    let intent = apply(&a, Value::Object(given.clone()));
    let (bytes, _) = specify_pmi::writer::write_bytes(&part, &intent, Some(&given)).unwrap();
    both(
        &specify_pmi::api::analyse(&specify_pmi::part::load_bytes("plate.step", bytes).unwrap())
            .unwrap(),
    );
}

/// The same when the turned part's own record is kept but a newer one supersedes it: the answer
/// left out of the newer one is named.
#[test]
fn a_dropped_answer_is_named_when_a_newer_record_supersedes_the_kept_one() {
    let open = |bytes: Vec<u8>| specify_pmi::part::load_bytes("turned.step", bytes).unwrap();
    let fg = load(
        &common::fixtures().join("quiddity023/face_grooves.step"),
        None,
    )
    .unwrap();
    let saved = common::apply_edits(
        &fg,
        json!({"fill": {
            "part.coating": "None (as machined)",
            "part.surface_finish": "none",
            "length:planes:0.4-8": "none",
        }}),
    );
    let turned = open(flip_face_grooves_end_for_end(&saved.bytes));
    let cast = common::apply_edits(&turned, json!({"fill": {"part.process": "cast"}}));
    let part = open(cast.bytes);
    let a = specify_pmi::api::analyse(&part).unwrap();
    assert_eq!(
        a["resume"]["dropped_answers"][0]["id"],
        "part.surface_finish"
    );

    let edited = common::apply_edits(&part, json!({"fill": {"part.material": "6061-T6"}}));
    assert!(
        edited
            .report
            .warnings
            .iter()
            .any(|w| w.starts_with("saved answer part.surface_finish ('none')")),
        "{:?}",
        edited.report.warnings
    );
}

/// A saved answer left without a row by an edit that renumbered the part's faces can stop
/// every suggestion of its kind, as any of them may be the one turned down. Clearing its ID takes it
/// out of the file and brings the suggestions back; other listed answers stay.
fn clearing_an_answer_without_a_row(kind: &str, other: &str, id: &str) {
    let revision = |name: &str| load(&common::fixtures().join("revisions").join(name), None);
    let old = revision("plate_thickened.old.step.gz").unwrap();
    let new = revision("plate_thickened.new.step.gz").unwrap();
    let suggested = |a: &Value, kind: &str| -> Vec<(String, Value)> {
        a["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["id"].as_str().unwrap().starts_with(kind) && !r["suggestion"].is_null())
            .map(|r| (r["id"].as_str().unwrap().into(), r["suggestion"].clone()))
            .collect()
    };
    let bare = specify_pmi::api::analyse(&new).unwrap();
    assert!(!suggested(&bare, kind).is_empty());
    assert!(
        !bare["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == id)
    );

    let saved = json!({id: "none", "part.coating": "None (as machined)"});
    let payload = resume::payload(&old, saved.as_object().unwrap()).unwrap();
    let part =
        specify_pmi::part::load_bytes("edited.step", embed_payload_bytes(&new, &payload)).unwrap();
    let a = specify_pmi::api::analyse(&part).unwrap();
    assert!(unresolved_map(&a).contains_key(id));
    assert_eq!(suggested(&a, kind), []);
    assert_eq!(suggested(&a, other), suggested(&bare, other));

    let cleared = common::apply_edits(&part, json!({"clear": [id]}));
    let back = specify_pmi::part::load_bytes("edited.step", cleared.bytes).unwrap();
    let a = specify_pmi::api::analyse(&back).unwrap();
    let listed = unresolved_map(&a);
    assert!(!listed.contains_key(id), "{listed:?}");
    assert_eq!(listed["part.coating"].0, "None (as machined)");
    assert_eq!(suggested(&a, kind), suggested(&bare, kind));

    // An ID the file neither lists nor has a row for is still refused, as is an answer to one
    // without a row.
    for (list, entry) in [
        (json!({"clear": ["length:planes:98-99"]}), "clear"),
        (json!({"clear": [id], "fill": {id: "none"}}), "fill"),
    ] {
        let list = specify_pmi::edits::parse_value(list).unwrap();
        let refused = specify_pmi::writer::apply::apply(&part, &list).unwrap_err();
        assert!(
            refused.len() == 1 && refused[0].entry.starts_with(entry),
            "{refused:?}"
        );
    }
}

#[test]
fn clearing_a_length_answer_without_a_row_brings_length_suggestions_back() {
    clearing_an_answer_without_a_row("length:", "location:", "length:planes:2-6");
}

#[test]
fn clearing_a_location_answer_without_a_row_brings_location_suggestions_back() {
    clearing_an_answer_without_a_row("location:", "length:", "location:holes:4-12");
}

/// The same in a file whose answers are in Python's old form, which only a newly written record
/// replaces: clearing the last answer there takes it out too, also where another
/// representation shares the old record's item, which then stays but is not read.
#[test]
fn clearing_the_last_answer_of_an_old_python_record_takes_it_out() {
    let id = "length:planes:1-21";
    let written = load(
        &common::fixtures().join("oracle/parts/plate/written.step.gz"),
        None,
    )
    .unwrap();
    let payload = json!({
        "schema": 1, "part": 0, "face_count": 22, "faces": "stale", "answers": {id: "none"},
    });
    let own = with_payload_bytes(&written.bytes, &payload);
    let text = String::from_utf8(own.clone()).unwrap();
    let end = text.rfind("ENDSEC;").unwrap();
    let shared = format!(
        "{}#1321=REPRESENTATION('archive',(#1317),#1017);\n{}",
        &text[..end],
        &text[end..]
    );
    for bytes in [own, shared.into_bytes()] {
        let part = specify_pmi::part::load_bytes("old.step", bytes).unwrap();
        let a = specify_pmi::api::analyse(&part).unwrap();
        assert!(unresolved_map(&a).contains_key(id));

        let cleared = common::apply_edits(&part, json!({"clear": [id]}));
        let back = specify_pmi::part::load_bytes("old.step", cleared.bytes).unwrap();
        let a = specify_pmi::api::analyse(&back).unwrap();
        assert!(a["resume"].get("unresolved").is_none(), "{}", a["resume"]);
        assert!(a["resume_warning"].is_null(), "{}", a["resume_warning"]);
    }
}
