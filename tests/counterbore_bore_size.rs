//! A counterbored hole's bore size is written on the bore alone (#372): the ⌀22 of the editor's
//! sample plate (text-to-cad's mounting plate) is not on the ⌀32 counterbore's cylinder, and the
//! counterbore's own ⌀32 stays on that cylinder (the rc.2 step-stage rule).

mod common;

use serde_json::{Value, json};
use specify_pmi::part::{load, load_bytes};
use specify_pmi::writer::apply::apply;
use specify_pmi::{api, edits};

fn faces(value: &Value) -> Vec<u64> {
    let mut out: Vec<u64> = value
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_u64().unwrap())
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn a_counterbored_holes_bore_size_is_on_its_bore_alone() {
    let bare = load(
        &common::fixtures().join("parts/counterbored_plate.step.gz"),
        None,
    )
    .unwrap();
    let analysis = api::analyse(&bare).unwrap();
    let hole = analysis["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["family"] == "holes" && f["record"]["cbore"].is_object())
        .expect("the plate has a counterbored hole");
    let bore = faces(&hole["record"]["bore_faces"]);
    let counterbore = faces(&hole["record"]["cbore"]["faces"]);
    let (d, cbore_d) = (
        hole["record"]["diameter"].as_f64().unwrap(),
        hole["record"]["cbore"]["diameter"].as_f64().unwrap(),
    );
    let suggested: Vec<&str> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    let list =
        json!({"fill": {"part.material": "Aluminium 6082-T6"}, "accept_suggestions": suggested});
    let written = apply(&bare, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    let stated = api::analyse(&saved).unwrap();
    let diameters: Vec<(f64, Vec<u64>)> = stated["existing"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| {
            e["kind"] == "dimension" && e["type"].as_str().is_some_and(|t| t.contains("Diameter"))
        })
        .map(|e| (e["value"].as_f64().unwrap(), faces(&e["faces"])))
        .collect();
    let on = |nominal: f64| {
        diameters
            .iter()
            .filter(|(v, _)| (v - nominal).abs() < 1e-6)
            .map(|(_, f)| f.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        on(d),
        vec![bore.clone()],
        "the ⌀{d} bore size is on the bore {bore:?} alone: {diameters:?}"
    );
    assert_eq!(
        on(cbore_d),
        vec![counterbore.clone()],
        "the ⌀{cbore_d} counterbore size is on its own cylinder {counterbore:?}: {diameters:?}"
    );
}

/// The sizes written on the part, `(nominal, tolerated, faces)`, as the saved file reads back,
/// in face order.
fn sizes(saved: &specify_pmi::part::LoadedPart) -> Vec<(f64, bool, Vec<u64>)> {
    let stated = api::analyse(saved).unwrap();
    let mut out: Vec<(f64, bool, Vec<u64>)> = stated["existing"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "Size_Diameter")
        .map(|e| {
            (
                e["value"].as_f64().unwrap(),
                e["fit"].is_string(),
                faces(&e["faces"]),
            )
        })
        .collect();
    out.sort_by(|a, b| a.2.cmp(&b.2));
    out
}

/// `fixture` written with an H7 fit added on `named`, every suggestion but the hole locations
/// accepted: its sizes, with nothing left unwritten.
fn with_fit(fixture: &str, named: &Value) -> Vec<(f64, bool, Vec<u64>)> {
    let bare = load(&common::fixtures().join(fixture), None).unwrap();
    let analysis = api::analyse(&bare).unwrap();
    let suggested: Vec<&str> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .collect();
    let list = json!({
        "fill": {
            "part.material": "Aluminium 6082-T6",
            "part.locating": "± dimensions",
            "extra.fit": {"faces": named, "kind": "fit", "value": "H7"},
        },
        "accept_suggestions": suggested,
    });
    let written = apply(&bare, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("{fixture} {named}: refused: {f:#?}"));
    assert!(
        written.report.not_written.is_empty(),
        "{fixture} {named}: {:?}",
        written.report.not_written
    );
    sizes(&load_bytes("saved.step", written.bytes).unwrap())
}

fn assert_sizes(got: &[(f64, bool, Vec<u64>)], expected: &[(f64, bool, Vec<u64>)], what: &str) {
    assert_eq!(got.len(), expected.len(), "{what}: {got:?}");
    for (g, e) in got.iter().zip(expected) {
        assert!(
            (g.0 - e.0).abs() < 1e-6 && g.1 == e.1 && g.2 == e.2,
            "{what}: {got:?}, expected {expected:?}"
        );
    }
}

/// A fit answered on a counterbore's faces is that counterbore's size (#168): written on the
/// faces named, as a ⌀26 H7, never on the bore. The ⌀16 bore keeps its size under the general
/// tolerance, and no untoleranced ⌀26 is written beside the fitted one. The issue's part: a
/// ⌀16 through bore (face 10) with a ⌀26 × 7 counterbore at each end (faces 6 and 7), from
/// build123d (`Box(70, 70, 44)`, `Cylinder(8, 44)` and two `Cylinder(13, 7)` subtracted).
#[test]
fn a_fit_on_counterbore_faces_is_written_on_them_and_the_bore_keeps_its_size() {
    let part = "parts/counterbore_both_ends.step";
    for (named, expected) in [
        (
            json!([6]),
            vec![
                (26.0, true, vec![6]),
                (26.0, false, vec![7]),
                (16.0, false, vec![10]),
            ],
        ),
        (
            json!([6, 7]),
            vec![
                (26.0, true, vec![6]),
                (26.0, true, vec![7]),
                (16.0, false, vec![10]),
            ],
        ),
        (
            json!([10]),
            vec![
                (26.0, false, vec![6]),
                (26.0, false, vec![7]),
                (16.0, true, vec![10]),
            ],
        ),
    ] {
        assert_sizes(
            &with_fit(part, &named),
            &expected,
            &format!("fit on {named}"),
        );
    }
}

/// One fit on the counterbores of two holes of different bores (⌀8, face 8; ⌀6, face 9; each
/// counterbored ⌀14, faces 6 and 7) is each counterbore's size, and both bores keep theirs.
#[test]
fn a_fit_on_two_holes_counterbores_keeps_both_bores() {
    let got = with_fit("parts/counterbore_two_holes.step", &json!([6, 7]));
    let expected = [
        (14.0, true, vec![6, 7]),
        (8.0, false, vec![8]),
        (6.0, false, vec![9]),
    ];
    assert_sizes(&got, &expected, "fit on [6, 7]");
}

/// One fit across a counterbore (⌀14, face 6, over a ⌀8 bore on face 8) and another hole's plain
/// ⌀14 bore (face 7) is not a stage answer: the counterbore's own ⌀14 is never dropped as
/// replaced by it (the review of #168).
#[test]
fn a_fit_across_a_counterbore_and_a_plain_bore_keeps_the_counterbore_size() {
    let got = with_fit("parts/counterbore_and_plain_hole.step", &json!([6, 7]));
    assert!(
        got.iter()
            .any(|(d, _, f)| (d - 14.0).abs() < 1e-6 && f.contains(&6)),
        "the counterbore's ⌀14 on face 6: {got:?}"
    );
    // Nor is the counterbored hole's ⌀8 bore (face 8) dropped: the fit's only face on that
    // hole is its counterbore's (#450 review).
    assert!(
        got.iter()
            .any(|(d, fit, f)| (d - 8.0).abs() < 1e-6 && !fit && f == &[8]),
        "the ⌀8 bore on face 8: {got:?}"
    );
}

/// One fit naming two holes' stages of different roles (⌀26 counterbore and far step on hole A,
/// faces 6 and 8, over a ⌀16 bore on face 13; ⌀26 counterbore on hole B, face 7, over a ⌀10
/// bore on face 9) is each stage's size: the H7 on every face named, never on a bore, and no
/// stage size dropped (the review of #168).
#[test]
fn a_fit_on_stages_of_two_roles_is_on_each_stage() {
    let got = with_fit("parts/counterbore_two_roles.step", &json!([6, 7, 8]));
    for face in [6, 7, 8] {
        assert!(
            got.iter()
                .any(|(d, fit, f)| (d - 26.0).abs() < 1e-6 && *fit && f.contains(&face)),
            "⌀26 H7 on face {face}: {got:?}"
        );
    }
    for (d, face) in [(16.0, 13), (10.0, 9)] {
        assert!(
            got.iter()
                .any(|(v, _, f)| (v - d).abs() < 1e-6 && f == &vec![face]),
            "the ⌀{d} bore on face {face}: {got:?}"
        );
    }
    assert!(
        !got.iter()
            .any(|(d, fit, _)| (d - 26.0).abs() < 1e-6 && !fit),
        "no untoleranced ⌀26 beside the fitted ones: {got:?}"
    );
}

/// A fit on one counterbore of a hole pattern is that counterbore's alone (#440): the pattern's
/// General counterbore size stays on the other members only, never on the face answered beside
/// the fit, and every bore keeps its size. Two holes (⌀8 bores, faces 8 and 9, counterbored ⌀14,
/// faces 6 and 7, at x = ±30), recognised as one pattern.
#[test]
fn a_fit_on_one_counterbore_of_a_pattern_leaves_the_pattern_size_on_the_rest() {
    let fixture = "parts/counterbore_pattern.step";
    let expected = [
        (14.0, true, vec![6]),
        (14.0, false, vec![7]),
        (8.0, false, vec![8, 9]),
    ];
    assert_sizes(&with_fit(fixture, &json!([6])), &expected, "fit on [6]");
    let expected = [(14.0, true, vec![6, 7]), (8.0, false, vec![8, 9])];
    assert_sizes(
        &with_fit(fixture, &json!([6, 7])),
        &expected,
        "fit on [6, 7]",
    );
    // Three holes (⌀8 bores, faces 9 to 11, counterbored ⌀14, faces 6 to 8, from build123d:
    // `Box(120, 40, 12)` less `Cylinder(4, 12)` and a 4 deep `Cylinder(7, 4)` at x = -40, 0, 40):
    // the General stays on the two counterbores not answered.
    let fixture = "parts/counterbore_pattern_three.step";
    let expected = [
        (14.0, false, vec![6, 8]),
        (14.0, true, vec![7]),
        (8.0, false, vec![9, 10, 11]),
    ];
    assert_sizes(
        &with_fit(fixture, &json!([7])),
        &expected,
        "fit on [7] of three",
    );
    // Two holes whose ⌀26 counterbores are each two faces ([6, 7] and [8, 9], over ⌀16 bores on
    // 10 and 11), from build123d with each counterbore cut as two unmerged half cylinders: a fit
    // on one face of one is on that whole counterbore, and the General stays on the other.
    let fixture = "parts/counterbore_pattern_split.step";
    let expected = [
        (26.0, true, vec![6, 7]),
        (26.0, false, vec![8, 9]),
        (16.0, false, vec![10, 11]),
    ];
    assert_sizes(
        &with_fit(fixture, &json!([6])),
        &expected,
        "fit on [6] of a split",
    );
    assert_sizes(
        &with_fit(fixture, &json!([6, 7])),
        &expected,
        "fit on [6, 7] of a split",
    );
}

/// A fit on part of a counterbore whose cylinder is two faces (6 and 7, over a ⌀16 bore on face
/// 8) is the whole counterbore's size (#441): one ⌀26 H7 on both faces, with no General ⌀26
/// beside it. Built with build123d as `Box(70, 70, 30)` less `Cylinder(8, 30)`, less a ⌀26 × 7
/// counterbore cut as two halves by OpenCascade's `BRepAlgoAPI_Cut`, unmerged.
#[test]
fn a_fit_on_part_of_a_split_counterbore_is_on_the_whole_stage() {
    let fixture = "parts/counterbore_split_stage.step";
    let expected = [(26.0, true, vec![6, 7]), (16.0, false, vec![8])];
    assert_sizes(&with_fit(fixture, &json!([6])), &expected, "fit on [6]");
    assert_sizes(
        &with_fit(fixture, &json!([6, 7])),
        &expected,
        "fit on [6, 7]",
    );
}

/// A fit written on two stages of one hole is reported once per stage, each with the faces it
/// is on, not as the whole hole twice (#441). A bore's size keeps the hole's name.
#[test]
fn a_stage_fit_is_reported_on_its_own_faces() {
    let bare = load(
        &common::fixtures().join("parts/counterbore_both_ends.step"),
        None,
    )
    .unwrap();
    let list = json!({"fill": {
        "part.material": "Aluminium 6082-T6",
        "extra.stages": {"faces": [6, 7], "kind": "fit", "value": "H7"},
        "extra.bore": {"faces": [10], "kind": "fit", "value": "H7"},
    }});
    let written = apply(&bare, &edits::parse_value(list).unwrap()).unwrap();
    let sizes: Vec<&String> = written
        .report
        .written
        .iter()
        .filter(|w| w.starts_with('Ø'))
        .collect();
    assert_eq!(
        sizes,
        [
            "Ø16 H7 on holes:6.7.10",
            "Ø26 H7 on holes:6.7.10 faces [6]",
            "Ø26 H7 on holes:6.7.10 faces [7]",
        ],
        "{:?}",
        written.report.written
    );
}

/// A fit on one bore of a counterbored hole pattern is that bore's alone (#443): the pattern's
/// General bore size stays on the other members, never dropped with nothing reported, and the
/// counterbores keep theirs.
#[test]
fn a_fit_on_one_bore_of_a_pattern_leaves_the_pattern_bore_size_on_the_rest() {
    // Two holes: ⌀8 bores on faces 8 and 9, ⌀14 counterbores on 6 and 7.
    let expected = [
        (14.0, false, vec![6, 7]),
        (8.0, true, vec![8]),
        (8.0, false, vec![9]),
    ];
    let got = with_fit("parts/counterbore_pattern.step", &json!([8]));
    assert_sizes(&got, &expected, "fit on [8]");
    // Three: ⌀8 bores on 9 to 11, ⌀14 counterbores on 6 to 8; the middle bore answered.
    let expected = [
        (14.0, false, vec![6, 7, 8]),
        (8.0, false, vec![9, 11]),
        (8.0, true, vec![10]),
    ];
    let got = with_fit("parts/counterbore_pattern_three.step", &json!([10]));
    assert_sizes(&got, &expected, "fit on [10] of three");
    // Split counterbores ([6, 7] and [8, 9]) over ⌀16 bores on 10 and 11.
    let expected = [
        (26.0, false, vec![6, 7, 8, 9]),
        (16.0, true, vec![10]),
        (16.0, false, vec![11]),
    ];
    let got = with_fit("parts/counterbore_pattern_split.step", &json!([10]));
    assert_sizes(&got, &expected, "fit on [10] of a split");
}

/// The same on a plain grid (#443 review): `plate.step`'s six ⌀6.6 holes (faces 6, 7, 8, 10,
/// 11, 13) under the general tolerance, one of them fitted. The edit list was refused on main,
/// the grid's General dropped for the fit leaving its "general" answer writing nothing.
#[test]
fn a_fit_on_one_hole_of_a_general_grid_leaves_the_grid_size_on_the_rest() {
    let bare = load(&common::fixtures().join("parts/plate.step"), None).unwrap();
    let analysis = api::analyse(&bare).unwrap();
    let grid = "hole.function:hole_patterns.grid:6.7.8.10.11.13";
    let suggested: Vec<&str> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .filter(|id| *id != grid)
        .collect();
    let mut fill = serde_json::Map::new();
    fill.insert("part.material".into(), json!("6061-T6"));
    fill.insert("part.locating".into(), json!("± dimensions"));
    fill.insert(grid.into(), json!("general"));
    fill.insert(
        "extra.fit".into(),
        json!({"faces": [6], "kind": "fit", "value": "H7"}),
    );
    let list = json!({"fill": fill, "accept_suggestions": suggested});
    let written = apply(&bare, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    assert!(
        written.report.not_written.is_empty(),
        "{:?}",
        written.report.not_written
    );
    let got: Vec<_> = sizes(&load_bytes("saved.step", written.bytes).unwrap())
        .into_iter()
        .filter(|s| (s.0 - 6.6).abs() < 1e-6)
        .collect();
    let expected = [(6.6, true, vec![6]), (6.6, false, vec![7, 8, 10, 11, 13])];
    assert_sizes(&got, &expected, "fit on [6] of the grid");
}

/// `fixture` written with an H7 fit on `faces` and no general tolerance, its provenance renamed
/// so the ⌀8 H7 reads as the file's own.
fn own_size(fixture: &str, faces: Value, fit: &str) -> specify_pmi::part::LoadedPart {
    let bare = load(&common::fixtures().join(fixture), None).unwrap();
    let list = json!({"fill": {
        "part.material": "Aluminium 6082-T6",
        "extra.fit": {"faces": faces, "kind": "fit", "value": fit},
    }});
    let first = apply(&bare, &edits::parse_value(list).unwrap()).unwrap();
    let text = String::from_utf8(first.bytes)
        .unwrap()
        .replace("specify-core:written:v1", "another-tool:v1");
    load_bytes("own.step", text.into_bytes()).unwrap()
}

/// The gap rows with a suggestion but the hole locations and `but`.
fn suggested<'a>(analysis: &'a Value, but: &str) -> Vec<&'a str> {
    analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .filter(|id| *id != but)
        .collect()
}

/// The depths written from the top face (2), `(nominal, floor faces)`, in face order.
fn depths(saved: &specify_pmi::part::LoadedPart) -> Vec<(f64, Vec<u64>)> {
    let stated = api::analyse(saved).unwrap();
    let mut out: Vec<(f64, Vec<u64>)> = stated["existing"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "Location_LinearDistance" && faces(&e["faces"]) == [2])
        .map(|e| (e["value"].as_f64().unwrap(), faces(&e["faces2"])))
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

fn assert_depths(got: &[(f64, Vec<u64>)], expected: &[(f64, Vec<u64>)], what: &str) {
    assert_eq!(got.len(), expected.len(), "{what}: {got:?}");
    for (g, e) in got.iter().zip(expected) {
        assert!(
            (g.0 - e.0).abs() < 1e-6 && g.1 == e.1,
            "{what}: {got:?}, expected {expected:?}"
        );
    }
}

/// A re-write of a file that states a size on every member of a pattern offers the pattern's
/// general sizes it would otherwise leave unwritten (#450, #451): the file's own ⌀8 H7 on bores
/// 8 and 9 states the pattern's hole function, so no function answer approves the ⌀14
/// counterbore (faces 6 and 7) or its 6 depth (to floors 10 and 11). Their own row,
/// `hole.general_sizes`, suggests writing them. Unanswered they are listed, as #450 lists them;
/// accepted they are written; decided none, nothing is written or listed, then or after.
#[test]
fn a_rewrite_offers_the_general_sizes_a_files_own_size_leaves_unapproved() {
    let own = own_size("parts/counterbore_pattern.step", json!([8, 9]), "H7");
    assert_sizes(
        &sizes(&own),
        &[(8.0, true, vec![8, 9])],
        "the file's own size",
    );
    let analysis = api::analyse(&own).unwrap();
    let id = "hole.general_sizes:hole_patterns.set:6.7.8.9";
    let row = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no {id}: {}", analysis["table"]));
    assert_eq!(
        (&row["state"], &row["suggestion"], &row["open"]),
        (&json!("gap"), &json!("general"), &json!(true)),
        "{row}"
    );
    assert_eq!(faces(&row["faces"]), [6, 7, 8, 9], "{row}");
    let question = api::questions(&analysis, &serde_json::Map::new())
        .unwrap()
        .into_iter()
        .find(|q| q.id == id)
        .unwrap();
    assert_eq!(
        question.prompt,
        "The file states these holes' function (⌀8 H7). Write its ⌀14 counterbore, 6 deep, \
         under the general tolerance?"
    );
    assert_eq!(question.label(), "General sizes: ⌀14 counterbore, 6 deep");
    assert!(
        suggested(&analysis, "").contains(&"part.general_tolerance"),
        "{analysis}"
    );
    let write = |part: &specify_pmi::part::LoadedPart, but: &str, none: &[&str]| {
        let analysis = api::analyse(part).unwrap();
        let list = json!({
            "fill": {"part.locating": "± dimensions"},
            "none": none,
            "accept_suggestions": suggested(&analysis, but),
        });
        apply(part, &edits::parse_value(list).unwrap())
            .unwrap_or_else(|f| panic!("refused: {f:#?}"))
    };
    // Unanswered: listed, as #450 lists them.
    let written = write(&own, id, &[]);
    let not = &written.report.not_written;
    let unapproved = |nominal: &str| {
        not.iter().any(|l| {
            l.starts_with(&format!("general size {nominal} faces [6, 7, 8, 9]:"))
                && l.ends_with("the file states this hole's function (⌀8 H7), so no answer approves its general size")
        })
    };
    // The General ⌀8 is the file's own size on both bores: nothing to list.
    assert!(unapproved("14") && unapproved("6"), "{not:?}");
    assert_eq!(not.len(), 2, "{not:?}");
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    assert_sizes(
        &sizes(&saved),
        &[(8.0, true, vec![8, 9])],
        "after the general tolerance",
    );
    assert_depths(&depths(&saved), &[], "no depth unanswered");
    // Accepted: the counterbore's size and depth are written, and nothing is listed.
    let written = write(&own, "", &[]);
    assert!(
        written.report.not_written.is_empty(),
        "{:?}",
        written.report.not_written
    );
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    assert_sizes(
        &sizes(&saved),
        &[(14.0, false, vec![6, 7]), (8.0, true, vec![8, 9])],
        "accepted",
    );
    assert_depths(&depths(&saved), &[(6.0, vec![10, 11])], "accepted");
    // Once written the row reads stated, by the two sizes it wrote, and is not asked again.
    let reopened = api::analyse(&saved).unwrap();
    let rows: Vec<&Value> = reopened["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"] == "hole.general_sizes")
        .collect();
    assert_eq!(rows.len(), 1, "{}", reopened["table"]);
    assert_eq!(
        (&rows[0]["id"], &rows[0]["state"], &rows[0]["open"]),
        (&json!(id), &json!("stated"), &json!(false)),
        "{}",
        rows[0]
    );
    assert_eq!(faces(&rows[0]["faces"]), [6, 7, 8, 9], "{}", rows[0]);
    assert_eq!(
        rows[0]["requirements"].as_array().unwrap().len(),
        2,
        "{}",
        rows[0]
    );
    // Decided none: nothing written or listed, and the decision is read back and kept.
    let written = write(&own, id, &[id]);
    assert!(
        written.report.not_written.is_empty(),
        "{:?}",
        written.report.not_written
    );
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    assert_sizes(&sizes(&saved), &[(8.0, true, vec![8, 9])], "none");
    assert_depths(&depths(&saved), &[], "none");
    let reopened = api::analyse(&saved).unwrap();
    let row = reopened["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no {id}: {}", reopened["table"]));
    assert_eq!(row["state"], "decided_none", "{row}");
    // "general" over that decision is a change, not a replay: refused until it is cleared, then
    // written (#451 review).
    let over = json!({"fill": {id: "general"}});
    let refused = apply(&saved, &edits::parse_value(over).unwrap())
        .err()
        .unwrap_or_else(|| panic!("{id} = general over decided none was not refused"));
    assert!(
        format!("{refused:?}").contains("clear it first"),
        "{refused:?}"
    );
    let cleared = json!({"clear": [id], "fill": {id: "general"}});
    let written = apply(&saved, &edits::parse_value(cleared).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    let rewritten = load_bytes("cleared.step", written.bytes).unwrap();
    assert_sizes(
        &sizes(&rewritten),
        &[(14.0, false, vec![6, 7]), (8.0, true, vec![8, 9])],
        "general after clearing none",
    );
    assert_depths(
        &depths(&rewritten),
        &[(6.0, vec![10, 11])],
        "general after clearing none",
    );
    // Planned again (a fit added on the counterbores), the depth decided none is not listed.
    let again = json!({"fill": {"extra.fit": {"faces": [6, 7], "kind": "fit", "value": "H7"}}});
    let written = apply(&saved, &edits::parse_value(again).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    assert!(
        written.report.not_written.is_empty(),
        "{:?}",
        written.report.not_written
    );
}

/// A file's own size on one hole of a group is that hole's alone (#449, Paul): with ⌀8 H7 on
/// bore 9 of `counterbore_pattern_three.step` (the file's, its provenance renamed) and an added
/// H8 on bore 10, the group's function is still asked, and its General ⌀8 is written on bore
/// 11, the only hole nothing else answers. Before #449 the H7 stated the function for all three
/// and bore 11 had no size. Bore 9's own counterbore (face 6) and its 4 depth (to floor 12) are
/// the file's hole's: offered by that hole's `hole.general_sizes` row (#451), listed while it
/// is unanswered, written once it is accepted, neither once it is decided none.
#[test]
fn a_files_own_size_on_one_hole_leaves_the_others_to_the_groups_answer() {
    let own = own_size("parts/counterbore_pattern_three.step", json!([9]), "H7");
    let analysis = api::analyse(&own).unwrap();
    let rows = analysis["table"]["rows"].as_array().unwrap();
    let function = rows
        .iter()
        .find(|r| r["id"].as_str().unwrap().starts_with("hole.function:"))
        .unwrap();
    assert_eq!(function["state"], "gap", "{function}");
    let id = "hole.general_sizes:holes:6.9";
    let row = rows.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(
        (&row["state"], &row["suggestion"]),
        (&json!("gap"), &json!("general")),
        "{row}"
    );
    let question = api::questions(&analysis, &serde_json::Map::new())
        .unwrap()
        .into_iter()
        .find(|q| q.id == id)
        .unwrap();
    assert_eq!(
        question.prompt,
        "The file states this hole's function (⌀8 H7). Write its ⌀14 counterbore, 4 deep, \
         under the general tolerance?"
    );
    let write = |but: &str, none: &[&str]| {
        let list = json!({"fill": {
            "part.locating": "± dimensions",
            "extra.fit": {"faces": [10], "kind": "fit", "value": "H8"},
        }, "none": none, "accept_suggestions": suggested(&analysis, but)});
        apply(&own, &edits::parse_value(list).unwrap())
            .unwrap_or_else(|f| panic!("refused: {f:#?}"))
    };
    let of = |saved: &[(f64, bool, Vec<u64>)], nominal: f64| -> Vec<_> {
        saved
            .iter()
            .filter(|s| (s.0 - nominal).abs() < 1e-6)
            .cloned()
            .collect()
    };
    for (but, none) in [(id, vec![]), ("", vec![]), (id, vec![id])] {
        let what = match (but, none.is_empty()) {
            ("", _) => "accepted",
            (_, true) => "unanswered",
            _ => "none",
        };
        let written = write(but, &none);
        let reason = ": the file sizes this hole itself, so no answer approves its general size";
        let listed = [
            format!("general size 4 on hole:6.9 faces [6]{reason}"),
            format!("general size 14 on hole:6.9 faces [6]{reason}"),
        ];
        if what == "unanswered" {
            assert_eq!(written.report.not_written, listed, "{what}");
        } else {
            assert!(
                written.report.not_written.is_empty(),
                "{what}: {:?}",
                written.report.not_written
            );
        }
        let saved = load_bytes("saved.step", written.bytes).unwrap();
        let diameters = sizes(&saved);
        assert_sizes(
            &of(&diameters, 8.0),
            &[
                (8.0, true, vec![9]),
                (8.0, true, vec![10]),
                (8.0, false, vec![11]),
            ],
            &format!("{what}: the file's H7, the added H8, the group's General"),
        );
        let (fourteen, depth) = if what == "accepted" {
            (
                vec![(14.0, false, vec![6]), (14.0, false, vec![7, 8])],
                vec![(4.0, vec![12]), (4.0, vec![13, 14])],
            )
        } else {
            (vec![(14.0, false, vec![7, 8])], vec![(4.0, vec![13, 14])])
        };
        assert_sizes(&of(&diameters, 14.0), &fourteen, what);
        assert_depths(&depths(&saved), &depth, what);
    }
}

/// A fit on one hole of a grid whose function is answered (clearance, ⌀6.6 H11 on all six of
/// `plate.step`'s holes) wins on that hole (#448, Paul): face 6 is ⌀6.6 H7 alone, and the
/// grid's H11 is on the other five, as #440 and #443 narrow a General.
#[test]
fn a_fit_on_one_hole_of_an_answered_grid_narrows_the_grids_fit() {
    let bare = load(&common::fixtures().join("parts/plate.step"), None).unwrap();
    let analysis = api::analyse(&bare).unwrap();
    let grid = "hole.function:hole_patterns.grid:6.7.8.10.11.13";
    let row = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == grid)
        .unwrap();
    assert_eq!(row["suggestion"], "clearance:M6", "{row}");
    let suggested: Vec<&str> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .collect();
    let list = json!({"fill": {
        "part.material": "6061-T6",
        "part.locating": "± dimensions",
        "extra.fit": {"faces": [6], "kind": "fit", "value": "H7"},
    }, "accept_suggestions": suggested});
    let written = apply(&bare, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    assert!(
        written.report.not_written.is_empty(),
        "{:?}",
        written.report.not_written
    );
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    let stated = api::analyse(&saved).unwrap();
    let mut got: Vec<(f64, String, Vec<u64>)> = stated["existing"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| {
            e["type"] == "Size_Diameter" && (e["value"].as_f64().unwrap() - 6.6).abs() < 1e-6
        })
        .map(|e| {
            (
                6.6,
                e["fit"].as_str().unwrap_or("").to_string(),
                faces(&e["faces"]),
            )
        })
        .collect();
    got.sort_by(|a, b| a.2.cmp(&b.2));
    assert_eq!(
        got.iter()
            .map(|g| (g.1.as_str(), g.2.clone()))
            .collect::<Vec<_>>(),
        [("H7", vec![6]), ("H11", vec![7, 8, 10, 11, 13])],
        "{got:?}"
    );
}

/// The same with the added fit on every hole (#448 review): the fits are the size there, and
/// the grid's H11 is reported, not written beside them. And on a counterbored pattern whose
/// group answer is a fit, an added fit on one bore narrows it (H8 on the other).
#[test]
fn added_fits_on_every_hole_replace_the_groups_fit_and_say_so() {
    let fits = |fixture: &str, group: &str, answer: &str, named: Value| {
        let bare = load(&common::fixtures().join(fixture), None).unwrap();
        let analysis = api::analyse(&bare).unwrap();
        let suggested: Vec<&str> = analysis["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
            .map(|r| r["id"].as_str().unwrap())
            .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
            .filter(|id| *id != group)
            .collect();
        let mut fill = serde_json::Map::new();
        fill.insert("part.material".into(), json!("6061-T6"));
        fill.insert("part.locating".into(), json!("± dimensions"));
        fill.insert(group.into(), json!(answer));
        fill.insert(
            "extra.fit".into(),
            json!({"faces": named, "kind": "fit", "value": "H7"}),
        );
        let list = json!({"fill": fill, "accept_suggestions": suggested});
        let written = apply(&bare, &edits::parse_value(list).unwrap())
            .unwrap_or_else(|f| panic!("{fixture}: refused: {f:#?}"));
        let saved = load_bytes("saved.step", written.bytes).unwrap();
        let stated = api::analyse(&saved).unwrap();
        let mut got: Vec<(String, Vec<u64>)> = stated["existing"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "Size_Diameter" && e["fit"].is_string())
            .map(|e| (e["fit"].as_str().unwrap().to_string(), faces(&e["faces"])))
            .collect();
        got.sort_by(|a, b| a.1.cmp(&b.1));
        (got, written.report.not_written)
    };
    let (got, not) = fits(
        "parts/plate.step",
        "hole.function:hole_patterns.grid:6.7.8.10.11.13",
        "clearance:M6",
        json!([6, 7, 8, 10, 11, 13]),
    );
    assert_eq!(
        got,
        [("H7".to_string(), vec![6, 7, 8, 10, 11, 13])],
        "{got:?}"
    );
    assert!(
        not.iter().any(|l| l.ends_with(
            "an added fit or the file states the size on every hole this answer covers"
        )),
        "{not:?}"
    );
    let (got, not) = fits(
        "parts/counterbore_pattern.step",
        "hole.function:hole_patterns.set:6.7.8.9",
        "fit:H8",
        json!([8]),
    );
    assert_eq!(
        got,
        [("H7".to_string(), vec![8]), ("H8".to_string(), vec![9])],
        "{got:?}"
    );
    assert!(not.is_empty(), "{not:?}");
}

/// An added fit on the counterbore of the hole the file sizes is written there, and that hole's
/// counterbore is not listed as unwritten (#449 review): the file's ⌀8 H8 on bore 9 of
/// `counterbore_pattern_three.step`, plus an added H7 on counterbore 6 of the same hole.
#[test]
fn an_added_fit_on_a_file_sized_holes_stage_is_not_listed_as_unwritten() {
    let bare = load(
        &common::fixtures().join("parts/counterbore_pattern_three.step"),
        None,
    )
    .unwrap();
    let list = json!({"fill": {
        "part.material": "Aluminium 6082-T6",
        "extra.fit": {"faces": [9], "kind": "fit", "value": "H8"},
    }});
    let first = apply(&bare, &edits::parse_value(list).unwrap()).unwrap();
    let text = String::from_utf8(first.bytes)
        .unwrap()
        .replace("specify-core:written:v1", "another-tool:v1");
    let own = load_bytes("own.step", text.into_bytes()).unwrap();
    let analysis = api::analyse(&own).unwrap();
    let suggested: Vec<&str> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .collect();
    let list = json!({"fill": {
        "part.locating": "± dimensions",
        "extra.fit": {"faces": [6], "kind": "fit", "value": "H7"},
    }, "accept_suggestions": suggested});
    let written = apply(&own, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    // Nor is its 4 depth (to floor 12), which the fit leaves General: the hole's
    // `hole.general_sizes` row, accepted, writes it (#451).
    let not = &written.report.not_written;
    assert!(not.is_empty(), "{not:?}");
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    let fourteen: Vec<_> = sizes(&saved)
        .into_iter()
        .filter(|s| (s.0 - 14.0).abs() < 1e-6)
        .collect();
    assert_sizes(
        &fourteen,
        &[(14.0, true, vec![6]), (14.0, false, vec![7, 8])],
        "the added H7 and the group's General",
    );
    assert_depths(
        &depths(&saved),
        &[(4.0, vec![12]), (4.0, vec![13, 14])],
        "the file-sized hole's depth and the group's",
    );
}

/// A hole's General sizes decided none carry to a revision that offers the same row (#451), as
/// every decided none does: carried from the file written with them none onto the file before.
#[test]
fn general_sizes_decided_none_carry() {
    let own = own_size("parts/counterbore_pattern.step", json!([8, 9]), "H7");
    let id = "hole.general_sizes:hole_patterns.set:6.7.8.9";
    let list = json!({"fill": {"part.locating": "± dimensions"}, "none": [id]});
    let decided = apply(&own, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    let outcome = specify_pmi::carry::carry_bytes(
        ("old.step", decided.bytes),
        ("new.step", own.bytes.to_vec()),
    )
    .unwrap();
    let report = &outcome.report;
    assert!(
        report
            .decided_none
            .iter()
            .any(|c| c.old == id && c.new == id),
        "{report:#?}"
    );
    let carried = load_bytes("carried.step", outcome.bytes.unwrap()).unwrap();
    let analysis = api::analyse(&carried).unwrap();
    let row = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    assert_eq!(row["state"], "decided_none", "{row}");
}

/// An accepted `hole.general_sizes` row reopens stated, by the sizes it wrote, and carry
/// restates it on the new revision: its ⌀14 and 6 deep are carried, the row stated there too
/// (#451). Re-sending its answer to the saved file changes nothing.
#[test]
fn general_sizes_general_carry() {
    let own = own_size("parts/counterbore_pattern.step", json!([8, 9]), "H7");
    let id = "hole.general_sizes:hole_patterns.set:6.7.8.9";
    let analysis = api::analyse(&own).unwrap();
    let list = json!({
        "fill": {"part.locating": "± dimensions"},
        "accept_suggestions": suggested(&analysis, ""),
    });
    let written = apply(&own, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    let saved = load_bytes("saved.step", written.bytes.clone()).unwrap();
    let reopened = api::analyse(&saved).unwrap();
    let row = reopened["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no {id}: {}", reopened["table"]));
    assert_eq!(
        (&row["state"], &row["open"]),
        (&json!("stated"), &json!(false)),
        "{row}"
    );
    let texts: Vec<&str> = row["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts.len(), 2, "{row}");
    // Its answer sent again, as a fill or accepted, changes nothing.
    let again = json!({"fill": {id: "general"}});
    let same = apply(&saved, &edits::parse_value(again).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    assert!(same.unchanged, "{:?}", same.report);
    // Carried onto the revision without them: the row restated, its sizes written there.
    let outcome = specify_pmi::carry::carry_bytes(
        ("old.step", written.bytes),
        ("new.step", own.bytes.to_vec()),
    )
    .unwrap();
    let report = &outcome.report;
    assert!(
        report
            .not_carried
            .iter()
            .all(|c| !format!("{c:?}").contains("14")),
        "{report:#?}"
    );
    let carried = load_bytes("carried.step", outcome.bytes.unwrap()).unwrap();
    assert_sizes(
        &sizes(&carried),
        &[(14.0, false, vec![6, 7]), (8.0, true, vec![8, 9])],
        "carried",
    );
    assert_depths(&depths(&carried), &[(6.0, vec![10, 11])], "carried");
    let analysis = api::analyse(&carried).unwrap();
    let row = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    assert_eq!(row["state"], "stated", "{row}");
}

/// A `hole.general_sizes` answer is `general` or `none` (#451): any other is refused, naming
/// the row and both answers, never taken as none (which would drop its sizes unsaid).
#[test]
fn a_general_sizes_answer_other_than_general_or_none_is_refused() {
    let own = own_size("parts/counterbore_pattern.step", json!([8, 9]), "H7");
    let id = "hole.general_sizes:hole_patterns.set:6.7.8.9";
    let list = json!({"fill": {"part.locating": "± dimensions", id: "bogus"}});
    let failures = match apply(&own, &edits::parse_value(list).unwrap()) {
        Ok(w) => panic!("written: {:?}", w.report),
        Err(f) => format!("{f:?}"),
    };
    assert!(
        failures.contains(id)
            && failures.contains("\\\"general\\\"")
            && failures.contains("\\\"none\\\""),
        "{failures}"
    );
    assert!(!failures.contains("datums"), "{failures}");
}

/// One General size two holes' rows offer together (CTC-02's ⌀12 pair, each hole sized by
/// NIST: their bore 25 deep), answered `general` on one and `none` on the other, is planned per
/// hole: written on the first alone, nothing listed or dropped unsaid (#451).
#[test]
fn a_size_two_rows_answer_differently_is_planned_per_hole() {
    let part = load(
        &common::fixtures().join("nist/nist_ctc_02_asme1_ap242.stp.gz"),
        None,
    )
    .unwrap();
    let (a, b) = (
        "hole.general_sizes:holes:0.632.633.634",
        "hole.general_sizes:holes:97.448.620.621",
    );
    let analysis = api::analyse(&part).unwrap();
    for id in [a, b] {
        assert!(
            analysis["table"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["id"] == id && r["state"] == "gap"),
            "{id}"
        );
    }
    let list = json!({"fill": {"part.material": "6061-T6", "part.general_tolerance": "ISO 2768-m", a: "general"}, "none": [b]});
    let written = apply(&part, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    assert!(
        !written
            .report
            .not_written
            .iter()
            .any(|l| l.starts_with("general size 25 ")),
        "{:?}",
        written.report.not_written
    );
    let saved = load_bytes("saved.step", written.bytes).unwrap();
    let reopened = api::analyse(&saved).unwrap();
    // The depths Specify wrote, by the holes they measure.
    let measured: Vec<Vec<u64>> = reopened["existing"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| {
            e["type"] == "Location_LinearDistance"
                && e["value"].as_f64().is_some_and(|v| (v - 25.0).abs() < 1e-6)
                && e.get("measures").is_some()
        })
        .map(|e| faces(&e["measures"]))
        .collect();
    assert!(measured.contains(&vec![0, 632, 633, 634]), "{measured:?}");
    assert!(!measured.iter().any(|m| m.contains(&620)), "{measured:?}");
    let state = |id: &str| {
        reopened["table"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .map(|r| r["state"].clone())
    };
    assert_eq!(state(a), Some(json!("stated")));
    assert_eq!(
        state(b),
        Some(json!("decided_none")),
        "{}",
        reopened["resume"]
    );
}
