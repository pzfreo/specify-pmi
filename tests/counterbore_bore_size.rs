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

/// A re-write of a file that states a size on every member of a pattern lists the pattern's
/// general sizes it cannot write (#450): the file's own ⌀8 H7 on bores 8 and 9 states the
/// pattern's hole function, so no answer approves the ⌀14 counterbore or its depth; they were
/// dropped with nothing said. The file is `counterbore_pattern.step` written with the H7 alone
/// and no general tolerance, its provenance renamed so the ⌀8 reads as the file's own.
#[test]
fn a_rewrite_lists_the_general_sizes_a_files_own_size_leaves_unapproved() {
    let bare = load(
        &common::fixtures().join("parts/counterbore_pattern.step"),
        None,
    )
    .unwrap();
    let list = json!({"fill": {
        "part.material": "Aluminium 6082-T6",
        "extra.fit": {"faces": [8, 9], "kind": "fit", "value": "H7"},
    }});
    let first = apply(&bare, &edits::parse_value(list).unwrap()).unwrap();
    let text = String::from_utf8(first.bytes)
        .unwrap()
        .replace("specify-core:written:v1", "another-tool:v1");
    let own = load_bytes("own.step", text.into_bytes()).unwrap();
    assert_sizes(
        &sizes(&own),
        &[(8.0, true, vec![8, 9])],
        "the file's own size",
    );
    let analysis = api::analyse(&own).unwrap();
    let suggested: Vec<&str> = analysis["table"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .collect();
    assert!(
        suggested.contains(&"part.general_tolerance"),
        "{suggested:?}"
    );
    let list = json!({"fill": {"part.locating": "± dimensions"}, "accept_suggestions": suggested});
    let written = apply(&own, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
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
    let got: Vec<_> = sizes(&load_bytes("saved.step", written.bytes).unwrap())
        .into_iter()
        .filter(|s| (s.0 - 8.0).abs() < 1e-6)
        .collect();
    assert_sizes(
        &got,
        &[(8.0, true, vec![8, 9])],
        "after the general tolerance",
    );
}

/// A file's own size on one hole of a group is that hole's alone (#449, Paul): with ⌀8 H7 on
/// bore 9 of `counterbore_pattern_three.step` (the file's, its provenance renamed) and an added
/// H8 on bore 10, the group's function is still asked, and its General ⌀8 is written on bore
/// 11, the only hole nothing else answers. Before #449 the H7 stated the function for all three
/// and bore 11 had no size. Bore 9's own counterbore and depth are the file's hole's: listed.
#[test]
fn a_files_own_size_on_one_hole_leaves_the_others_to_the_groups_answer() {
    let bare = load(
        &common::fixtures().join("parts/counterbore_pattern_three.step"),
        None,
    )
    .unwrap();
    let list = json!({"fill": {
        "part.material": "Aluminium 6082-T6",
        "extra.fit": {"faces": [9], "kind": "fit", "value": "H7"},
    }});
    let first = apply(&bare, &edits::parse_value(list).unwrap()).unwrap();
    let text = String::from_utf8(first.bytes)
        .unwrap()
        .replace("specify-core:written:v1", "another-tool:v1");
    let own = load_bytes("own.step", text.into_bytes()).unwrap();
    let analysis = api::analyse(&own).unwrap();
    let rows = analysis["table"]["rows"].as_array().unwrap();
    let function = rows
        .iter()
        .find(|r| r["id"].as_str().unwrap().starts_with("hole.function:"))
        .unwrap();
    assert_eq!(function["state"], "gap", "{function}");
    let suggested: Vec<&str> = rows
        .iter()
        .filter(|r| r["state"] == "gap" && !r["suggestion"].is_null())
        .map(|r| r["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("location:") && !id.starts_with("hole.position:"))
        .collect();
    let list = json!({"fill": {
        "part.locating": "± dimensions",
        "extra.fit": {"faces": [10], "kind": "fit", "value": "H8"},
    }, "accept_suggestions": suggested});
    let written = apply(&own, &edits::parse_value(list).unwrap())
        .unwrap_or_else(|f| panic!("refused: {f:#?}"));
    // Bore 9's hole (counterbore 6) is the file's: its counterbore size and depth are listed,
    // not approved by the group's answer (#451 offers them).
    let reason = ": the file sizes this hole itself, so no answer approves its general size";
    assert_eq!(
        written.report.not_written,
        [
            format!("general size 4 on hole:6.9 faces [6]{reason}"),
            format!("general size 14 on hole:6.9 faces [6]{reason}"),
        ],
    );
    let saved = sizes(&load_bytes("saved.step", written.bytes).unwrap());
    let of = |nominal: f64| -> Vec<_> {
        saved
            .iter()
            .filter(|s| (s.0 - nominal).abs() < 1e-6)
            .cloned()
            .collect()
    };
    assert_sizes(
        &of(8.0),
        &[
            (8.0, true, vec![9]),
            (8.0, true, vec![10]),
            (8.0, false, vec![11]),
        ],
        "the file's H7, the added H8, the group's General",
    );
    assert_sizes(
        &of(14.0),
        &[(14.0, false, vec![7, 8])],
        "the other two counterbores",
    );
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
    let not = &written.report.not_written;
    assert!(
        !not.iter().any(|l| l.starts_with("general size 14 ")),
        "{not:?}"
    );
    let saved = sizes(&load_bytes("saved.step", written.bytes).unwrap());
    let fourteen: Vec<_> = saved
        .into_iter()
        .filter(|s| (s.0 - 14.0).abs() < 1e-6)
        .collect();
    assert_sizes(
        &fourteen,
        &[(14.0, true, vec![6]), (14.0, false, vec![7, 8])],
        "the added H7 and the group's General",
    );
}
