//! #421: a toleranced centre distance between two holes, stated as an added `distance` from one
//! hole's axis to the other's, written as an AP242 location between the two features, read back
//! and verified. The issue's fixture: two Ø5.5 holes (faces 6 and 7) along Z through (25, −15)
//! and (−30, 10), so √(55² + 25²) = 60.415 mm apart.
//!
//! Measured by haecceity's axis-to-axis measure (quiddity#572). The issue's two holes are offset
//! along X and Y at once: quiddity's planner locates them along that offset (quiddity#574).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/parts/identical_holes_no_pattern_claims_form_a_set.step")
}

const CENTRES: f64 = 60.415_229_867_972_86; // (55f64.powi(2) + 25f64.powi(2)).sqrt()

fn cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_specify-pmi"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("specify-421-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Writes `extra` as `extra.spacing` and returns the written file's existing PMI.
fn written(name: &str, extra: Value) -> Vec<Value> {
    written_on(&fixture(), name, extra)
}

fn written_on(part: &Path, name: &str, extra: Value) -> Vec<Value> {
    let d = dir(name);
    let edits = d.join("edits.json");
    std::fs::write(
        &edits,
        json!({"fill": {"extra.spacing": extra}}).to_string(),
    )
    .unwrap();
    let out = d.join("out.step");
    let (code, stdout, stderr) = cli(&[
        "write",
        part.to_str().unwrap(),
        edits.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["not_written"], json!([]), "{report}");
    let analysis = d.join("out.analysis.json");
    let (code, _, stderr) = cli(&[
        "analyse",
        out.to_str().unwrap(),
        "-o",
        analysis.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{stderr}");
    let analysis: Value =
        serde_json::from_str(&std::fs::read_to_string(analysis).unwrap()).unwrap();
    analysis["existing"].as_array().unwrap().clone()
}

/// The one location read back between the two holes.
fn between_the_holes(existing: &[Value]) -> &Value {
    let found: Vec<&Value> = existing
        .iter()
        .filter(|e| e["type"] == "Location_LinearDistance")
        .filter(|e| e["faces"] == json!([6]) && e["faces2"] == json!([7]))
        .collect();
    assert_eq!(found.len(), 1, "{existing:?}");
    found[0]
}

fn near(got: &Value, want: f64) {
    let got = got.as_f64().unwrap();
    assert!((got - want).abs() <= 1e-6, "{got} != {want}");
}

#[test]
fn a_centre_distance_between_two_holes_is_written_read_back_and_verified() {
    let existing = written(
        "pm",
        json!({"kind": "distance", "reference": [6], "faces": [7], "value": "±0.01"}),
    );
    let row = between_the_holes(&existing);
    near(&row["value"], CENTRES);
    near(&row["upper"], 0.01);
    near(&row["lower"], -0.01);
    assert_eq!(row["origin"], "requirement", "{row}");
}

/// plate.step: holes 6 and 7 at (−30, −15) and (0, −15), 30 mm apart along X.
#[test]
fn a_centre_distance_along_a_principal_axis_is_written_read_back_and_verified() {
    let plate = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/parts/plate.step");
    let existing = written_on(
        &plate,
        "along-x",
        json!({"kind": "distance", "reference": [6], "faces": [7], "value": "±0.01"}),
    );
    let row = between_the_holes(&existing);
    near(&row["value"], 30.0);
    near(&row["upper"], 0.01);
    near(&row["lower"], -0.01);
    assert_eq!(row["origin"], "requirement", "{row}");
}

#[test]
fn a_centre_distance_by_limits_is_written_as_limits() {
    let existing = written(
        "limits",
        json!({"kind": "distance", "reference": [6], "faces": [7], "value": "60.40/60.43"}),
    );
    let row = between_the_holes(&existing);
    near(&row["value"], CENTRES);
    near(&row["upper"], 60.43 - CENTRES);
    near(&row["lower"], 60.40 - CENTRES);
}

/// What `write --check` says of `extra` on `part`: refused (exit 2), its stderr.
fn refused(part: &Path, extra: Value) -> String {
    let d = dir(&format!("refused-{}", extra["reference"]));
    let edits = d.join("edits.json");
    std::fs::write(
        &edits,
        json!({"fill": {"extra.spacing": extra}}).to_string(),
    )
    .unwrap();
    let (code, _, stderr) = cli(&[
        "write",
        part.to_str().unwrap(),
        edits.to_str().unwrap(),
        "--check",
    ]);
    assert_eq!(code, 2, "{extra}: {stderr}");
    stderr
}

fn says(stderr: &str, reason: &str) {
    assert!(stderr.contains(reason), "{stderr} lacks {reason}");
}

#[test]
fn two_holes_given_as_faces_alone_are_refused_by_name() {
    let stderr = refused(
        &fixture(),
        json!({"kind": "distance", "faces": [6, 7], "value": "±0.01"}),
    );
    says(&stderr, "from a hole's axis, given as its `reference`");
}

/// From a hole's axis to a flat face: only another axis is measured to from an axis.
#[test]
fn a_distance_from_a_hole_to_a_flat_face_is_refused() {
    let stderr = refused(
        &fixture(),
        json!({"kind": "distance", "reference": [6], "faces": [0], "value": "±0.01"}),
    );
    says(&stderr, "runs only to a parallel hole's axis");
}

/// A Ø6 hole with a Ø1.6 hole on its axis: no centre distance between them.
#[test]
fn a_centre_distance_between_coaxial_holes_is_refused() {
    let part = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/parts/a_hole_along_x_is_labelled_from_its_rim.step");
    let stderr = refused(
        &part,
        json!({"kind": "distance", "reference": [0], "faces": [3], "value": "±0.01"}),
    );
    says(&stderr, "on the same axis");
}

/// The NEMA 17 bracket: holes 7 and 8 run along X in the upright, 19 along Z in the base.
#[test]
fn a_centre_distance_needs_one_reference_axis_and_a_parallel_target() {
    let part =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/build123d/nema-17-bracket.step");
    let stderr = refused(
        &part,
        json!({"kind": "distance", "reference": [7], "faces": [19], "value": "±0.01"}),
    );
    says(&stderr, "between parallel axes");
    let stderr = refused(
        &part,
        json!({"kind": "distance", "reference": [7, 8], "faces": [9], "value": "±0.01"}),
    );
    says(&stderr, "on one hole's axis");
}
