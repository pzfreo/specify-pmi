//! `carry` copies a form or orientation tolerance as the file states it (#409): onto its faces
//! matched in the new revision, with its datums and characteristic number, as an added
//! requirement. Checked in the written STEP: each lands on its true face. Faces of
//! `tests/fixtures/revisions/datum_faces.old` (`datum_faces.py`): 2 the top, 4 the bottom, 6 the
//! Ø6 hole at (20, 15).

mod common;

use serde_json::{Map, Value, json};
use specify_pmi::carry::{self, Report};
use specify_pmi::part::{File, LoadedPart, load, load_bytes};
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

fn written(part: &LoadedPart, answers: Value) -> LoadedPart {
    let answers: Map<String, Value> = answers.as_object().unwrap().clone();
    let analysis = specify_pmi::api::analyse(part).unwrap();
    let intent = specify_pmi::api::preview(&analysis, &answers).unwrap();
    let bytes = specify_pmi::writer::write_bytes(part, &intent, Some(&answers))
        .unwrap()
        .0;
    load_bytes("written.step", bytes).unwrap()
}

fn file(p: &LoadedPart) -> File {
    File::of_bytes(Path::new("part.step"), p.bytes.to_vec()).unwrap()
}

/// The carry, and the part it wrote.
fn carried(old: &LoadedPart, new: &LoadedPart) -> (Report, LoadedPart) {
    let outcome = carry::carry(&file(old), &file(new)).unwrap();
    let bytes = outcome
        .bytes
        .unwrap_or_else(|| panic!("refused: {:#?}", outcome.report.refused));
    (outcome.report, load_bytes("out.step", bytes).unwrap())
}

/// The written part's stated item of `type`, with its faces' centroids and kinds.
fn stated(part: &LoadedPart, r#type: &str) -> Value {
    let a = specify_pmi::api::analyse(part).unwrap();
    let item = a["existing"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == r#type)
        .unwrap_or_else(|| panic!("no {type} in {:#}", a["existing"]))
        .clone();
    let faces: Vec<Value> = item["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| a["faces"][f.as_u64().unwrap() as usize].clone())
        .collect();
    json!({"item": item, "faces": faces})
}

fn near(face: &Value, at: [f64; 3]) -> bool {
    (0..3).all(|i| (face["centroid"][i].as_f64().unwrap() - at[i]).abs() < 0.5)
}

const TOP: [f64; 3] = [49.8, 29.9, 10.0];
const HOLE: [f64; 3] = [20.0, 15.0, 5.0];

fn old() -> LoadedPart {
    written(
        &revision("old"),
        json!({
            "datum.A": [4],
            "extra.1": {"kind": "parallelism", "faces": [2], "datums": ["A"], "value": "0.05"},
            "extra.2": {"kind": "flatness", "faces": [2], "value": "0.02"},
            "extra.3": {"kind": "cylindricity", "faces": [6], "value": "0.01"},
            "extra.4": {"kind": "angularity", "faces": [2], "datums": ["A"], "value": "0.1"},
        }),
    )
}

#[test]
fn form_and_orientation_tolerances_land_on_their_true_faces() {
    let old = old();
    let number = |part: &LoadedPart, r#type: &str| {
        specify_pmi::characteristics::read(part)
            .unwrap()
            .into_iter()
            .find(|c| c.r#type == r#type)
            .map(|c| c.number)
    };
    let (report, out) = carried(&old, &revision("old"));
    assert_eq!(report.verdict(), "ok", "{}", report.markdown());
    for (r#type, text, at) in [
        ("Parallelism", "∥ 0.05 A", TOP),
        ("Flatness", "⏥ 0.02", TOP),
        ("Cylindricity", "⌭ 0.01", HOLE),
        ("Angularity", "∠ 0.1 A", TOP),
    ] {
        let s = stated(&out, r#type);
        assert_eq!(s["item"]["text"], text, "{s:#}");
        assert!(
            s["faces"].as_array().unwrap().iter().all(|f| near(f, at)),
            "{s:#}"
        );
        // Its characteristic number, as in the old file.
        let was = number(&old, r#type);
        assert!(was.is_some(), "{type} unnumbered in the old file");
        assert_eq!(number(&out, r#type), was, "{type}");
    }
    // Angularity and parallelism cite datum A, on the bottom.
    assert_eq!(stated(&out, "Angularity")["item"]["datums"], json!(["A"]));
    let a = stated(&out, "A");
    assert!(near(&a["faces"][0], [49.8, 29.9, 0.0]), "{a:#}");
}

#[test]
fn a_tolerance_on_a_face_that_moved_is_carried_to_check() {
    let (report, out) = carried(&old(), &revision("top_moved"));
    assert_eq!(report.verdict(), "decide", "{}", report.markdown());
    let flat = report
        .to_check
        .iter()
        .find(|c| c.stated.as_ref().is_some_and(|s| s == "⏥ 0.02"))
        .unwrap_or_else(|| panic!("{}", report.markdown()));
    assert!(
        flat.check
            .as_deref()
            .is_some_and(|c| c.contains("moved 2 mm")),
        "{flat:?}"
    );
    let s = stated(&out, "Flatness");
    assert!(near(&s["faces"][0], [49.8, 29.9, 12.0]), "{s:#}");
}

#[test]
fn a_tolerance_the_writer_cannot_restate_is_not_carried_and_says_why() {
    // NIST CTC-03 states a flatness per unit area, ⏥ 0.005/0.25×0.25, which Specify does not
    // write. Carried onto the same part with that flatness removed: not carried, named.
    let ctc03 = common::fixtures().join("nist/nist_ctc_03_asme1_ap242.stp.gz");
    let old = File::read(&ctc03).unwrap();
    let loaded = old.load(None).unwrap();
    let table = specify_pmi::api::analyse(&loaded).unwrap()["table"].clone();
    let id = table["file_pmi"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["text"] == "⏥ 0.005/0.25×0.25")
        .and_then(|r| r["id"].as_str())
        .unwrap_or_else(|| panic!("{:#}", table["file_pmi"]))
        .to_string();
    let without = common::apply_edits(&loaded, json!({"items": {"remove": [{"id": id}]}}));
    let report = carry::carry(
        &old,
        &File::of_bytes(Path::new("new.step"), without.bytes.to_vec()).unwrap(),
    )
    .unwrap()
    .report;
    let n = report
        .not_carried
        .iter()
        .find(|n| n.text == "⏥ 0.005/0.25×0.25")
        .unwrap_or_else(|| panic!("{}", report.markdown()));
    assert!(n.reason.contains("unit basis"), "{n:?}");
}

#[test]
fn maximum_material_and_a_diametral_zone_are_carried_as_stated() {
    let old = written(
        &revision("old"),
        json!({
            "extra.1": {"kind": "flatness", "faces": [2], "value": "0.02", "mmc": true},
            "extra.2": {"kind": "straightness", "faces": [6], "value": "0.01", "diametral": true},
        }),
    );
    assert_eq!(stated(&old, "Flatness")["item"]["text"], "⏥ 0.02Ⓜ");
    assert_eq!(stated(&old, "Straightness")["item"]["text"], "⏤ ⌀0.01");
    let (report, out) = carried(&old, &revision("old"));
    assert_eq!(report.verdict(), "ok", "{}", report.markdown());
    let flat = stated(&out, "Flatness");
    assert_eq!(flat["item"]["text"], "⏥ 0.02Ⓜ", "{flat:#}");
    assert!(near(&flat["faces"][0], TOP), "{flat:#}");
    let straight = stated(&out, "Straightness");
    assert_eq!(straight["item"]["text"], "⏤ ⌀0.01", "{straight:#}");
    assert!(near(&straight["faces"][0], HOLE), "{straight:#}");
}

#[test]
fn a_tolerance_citing_a_datum_the_new_file_states_otherwise_is_not_carried() {
    // OLD: datum A on the bottom, ∥ 0.05 A on the top. NEW states datum B on the bottom: A is
    // not carried, nor what cites it, and the report says so.
    let old = written(
        &revision("old"),
        json!({
            "datum.A": [4],
            "extra.1": {"kind": "parallelism", "faces": [2], "datums": ["A"], "value": "0.05"},
        }),
    );
    let new = written(&revision("old"), json!({"datum.B": [4]}));
    let outcome = carry::carry(&file(&old), &file(&new)).unwrap();
    let report = &outcome.report;
    let n = report
        .not_carried
        .iter()
        .find(|n| n.text == "∥ 0.05 A")
        .unwrap_or_else(|| panic!("{}", report.markdown()));
    assert!(n.reason.contains("cites datum A"), "{n:?}");
    assert!(
        report
            .carried
            .iter()
            .chain(&report.to_check)
            .all(|c| c.stated.as_ref().is_none_or(|s| s != "∥ 0.05 A")),
        "{}",
        report.markdown()
    );
}

fn boss(name: &str) -> LoadedPart {
    load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/revisions/boss_resized.{name}.step.gz"
        )),
        None,
    )
    .unwrap()
}

#[test]
fn a_copied_tolerance_on_a_feature_that_changed_size_is_to_check() {
    // #412: ⌭ on the boss, which goes ⌀20 → ⌀26.
    let old = boss("old");
    let a = specify_pmi::api::analyse(&old).unwrap();
    let face = a["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| {
            f["kind"] == "cylinder" && (f["radius"].as_f64().unwrap_or(0.0) - 10.0).abs() < 1e-6
        })
        .unwrap_or_else(|| panic!("no ⌀20 cylinder: {:#}", a["faces"]));
    let old = written(
        &old,
        json!({"extra.1": {"kind": "cylindricity", "faces": [face], "value": "0.01"}}),
    );
    let (report, out) = carried(&old, &boss("new"));
    assert_eq!(report.verdict(), "decide", "{}", report.markdown());
    let c = report
        .to_check
        .iter()
        .find(|c| c.stated.as_ref().is_some_and(|s| s == "⌭ 0.01"))
        .unwrap_or_else(|| panic!("{}", report.markdown()));
    assert!(
        c.check.as_deref().is_some_and(|w| w.contains("changed")),
        "{c:?}"
    );
    // diff says the same of the old file and the one carry wrote.
    let r = specify_pmi::revision::diff(&old, &out).unwrap();
    assert_eq!(r.verdict, "decide", "{:#?}", r.check);
    assert!(
        r.check.iter().any(|c| c.requirement.contains("⌭")),
        "{:#?}",
        r.check
    );
}

/// `datum_faces.old` declared in inches (the same numbers, now inches): a part from an inch
/// file, whose PMI is stated in inches.
fn in_inches() -> LoadedPart {
    let mm = String::from_utf8(revision("old").bytes.to_vec()).unwrap();
    let inch = mm.replace(
        "#514 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );",
        "#514 = ( CONVERSION_BASED_UNIT('INCH',#9001) LENGTH_UNIT() NAMED_UNIT(#9002) );\n\
         #9001 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#9003);\n\
         #9002 = DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);\n\
         #9003 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );",
    );
    assert_ne!(mm, inch);
    let part = load_bytes("inch.step", inch.into_bytes()).unwrap();
    assert_eq!(
        part.definition.declared_length_unit,
        Some(haecceity::pmi::LengthUnit::Inch)
    );
    part
}

#[test]
fn an_inch_files_tolerances_are_carried_as_it_states_them() {
    // #411: a flatness of 0.002 in (0.0508 mm) and a parallelism of 0.001 in (0.0254 mm). They
    // were compared in millimetres with the file's inch notation ("would write it as ⏥ 0.0508"),
    // and an added requirement's zone was rounded to 0.001 mm (0.051 mm is 0.002008 in).
    let bare = in_inches();
    let old = written(
        &bare,
        json!({
            "datum.A": [4],
            "extra.1": {"kind": "parallelism", "faces": [2], "datums": ["A"], "value": "0.0254"},
            "extra.2": {"kind": "flatness", "faces": [2], "value": "0.0508"},
            // Five significant figures in inches are seven in millimetres.
            "extra.3": {"kind": "cylindricity", "faces": [6], "value": "5.957824"},
        }),
    );
    assert_eq!(stated(&old, "Cylindricity")["item"]["text"], "⌭ 0.23456");
    assert_eq!(stated(&old, "Flatness")["item"]["text"], "⏥ 0.002");
    assert_eq!(stated(&old, "Parallelism")["item"]["text"], "∥ 0.001 A");
    let (report, out) = carried(&old, &bare);
    assert!(report.not_carried.is_empty(), "{}", report.markdown());
    assert_eq!(report.verdict(), "ok", "{}", report.markdown());
    assert_eq!(stated(&out, "Flatness")["item"]["text"], "⏥ 0.002");
    assert_eq!(stated(&out, "Parallelism")["item"]["text"], "∥ 0.001 A");
    assert_eq!(stated(&out, "Cylindricity")["item"]["text"], "⌭ 0.23456");
}

/// A straightness stated on a line element (#426): the top face's line from 10 mm left of its
/// centre to 10 mm right of it, written on that line as supplemental geometry.
fn with_line_element(part: &LoadedPart) -> (LoadedPart, [f64; 3]) {
    let a = specify_pmi::api::analyse(part).unwrap();
    let top = a["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == 2)
        .unwrap();
    let c: Vec<f64> = top["centroid"]
        .as_array()
        .unwrap_or_else(|| panic!("no centroid in {top:#}"))
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    let from = [c[0] - 10.0, c[1], c[2]];
    let to = [c[0] + 10.0, c[1], c[2]];
    let written = written(part, line_answers(from, to));
    (written, from)
}

fn line_answers(from: [f64; 3], to: [f64; 3]) -> Value {
    json!({"extra.1": {
        "faces": [2], "kind": "straightness", "value": "0.0254",
        "line": {"from": from, "to": to},
    }})
}

/// The written straightness: on no face, on one supplemental line from `from` (in the file's
/// unit, `per_mm` of them to a millimetre), 20 mm long, as NIST's CTC-05 states its own.
fn assert_on_its_line(part: &LoadedPart, from: [f64; 3], per_mm: f64, text: &str) {
    let a = specify_pmi::api::analyse(part).unwrap();
    let item = a["existing"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "Straightness")
        .unwrap_or_else(|| panic!("no straightness in {:#}", a["existing"]));
    assert_eq!(item["text"], text, "{item:#}");
    assert_eq!(item["faces"], json!([]), "{item:#}");
    let geometry = item["geometry"].as_array().expect("its geometry");
    assert_eq!(geometry.len(), 1, "{item:#}");
    let curve = &geometry[0]["item"]["leaves"][0];
    assert_eq!(curve[0], "TRIMMED_CURVE", "{item:#}");
    let line = &curve[1][1]["item"]["leaves"][0];
    assert_eq!(line[0], "LINE");
    let real = |v: &Value| v["real"].as_str().unwrap().parse::<f64>().unwrap();
    let point: Vec<f64> = line[1][1]["item"]["leaves"][0][1][1]["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(real)
        .collect();
    for i in 0..3 {
        assert!(
            (point[i] - from[i] * per_mm).abs() < 1e-6,
            "{point:?} {from:?}"
        );
    }
    let vector = &line[1][2]["item"]["leaves"][0][1];
    assert!(
        (real(&vector[2]) - 20.0 * per_mm).abs() < 1e-6,
        "{vector:#}"
    );
    let direction: Vec<f64> = vector[1]["item"]["leaves"][0][1][1]["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(real)
        .collect();
    assert_eq!(direction, vec![1.0, 0.0, 0.0]);
}

#[test]
fn a_line_element_straightness_is_written_on_its_line() {
    let (part, from) = with_line_element(&revision("old"));
    assert_on_its_line(&part, from, 1.0, "⏤ 0.0254");
    // In an inch file the line is stated in inches, as the zone is.
    let (part, from) = with_line_element(&in_inches());
    assert_on_its_line(&part, from, 1.0 / 25.4, "⏤ 0.001");
}

#[test]
fn a_line_element_straightness_says_it_waits_on_quiddity() {
    // Which faces a line lies on is quiddity#627's; until then carry says so rather than "pick
    // the faces it applies to".
    let (old, _) = with_line_element(&revision("old"));
    let outcome = carry::carry(&file(&old), &file(&revision("old"))).unwrap();
    let why: Vec<&str> = outcome
        .report
        .not_carried
        .iter()
        .filter(|n| n.text.contains('⏤'))
        .map(|n| n.reason.as_str())
        .collect();
    assert_eq!(why.len(), 1, "{:#?}", outcome.report.not_carried);
    assert!(why[0].ends_with(carry::GEOMETRY_WAITS), "{why:?}");
}

#[test]
fn nist_ctc_05_keeps_its_line_element_straightness() {
    // CTC-05's ⏤ 0.005 is on #3891, a TRIMMED_CURVE on a line of cylinder #1278: read with
    // that geometry, in inches, not dropped to a tolerance on no face.
    let part = load(
        &common::fixtures().join("nist/nist_ctc_05_asme1_ap242.stp.gz"),
        None,
    )
    .unwrap();
    let a = specify_pmi::api::analyse(&part).unwrap();
    let item = a["existing"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "Straightness")
        .unwrap();
    assert_eq!(item["text"], "⏤ 0.005");
    let g = &item["geometry"][0];
    assert_eq!(g["length_unit"], "inch", "{item:#}");
    assert_eq!(g["item"]["leaves"][0][0], "TRIMMED_CURVE", "{item:#}");
}

#[test]
fn an_unchanged_save_keeps_a_line_elements_file_byte_for_byte() {
    // Saving the same answers again keeps the file's bytes (ADR P11), its TRIMMED_CURVE
    // included.
    let (part, from) = with_line_element(&revision("old"));
    let to = [from[0] + 20.0, from[1], from[2]];
    let again = written(&part, line_answers(from, to));
    assert!(
        again.bytes == part.bytes,
        "an unchanged save rewrote the file"
    );
}
