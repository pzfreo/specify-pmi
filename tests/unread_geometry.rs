//! An edge or face haecceity cannot resolve is named to the user (#482).
//! `fixtures/unread_edge.step` is quiddity's synthetic `broken/unresolved_open_curve.step`: a
//! radius-10 cylinder whose seam is a `HYPERBOLA`, which haecceity does not read.

mod common;

use serde_json::{Map, Value, json};
use specify_pmi::part::{self, LoadedPart};
use specify_pmi::{api, features, revision};

fn text() -> String {
    std::fs::read_to_string(common::fixtures().join("unread_edge.step")).unwrap()
}

fn load(text: &str) -> LoadedPart {
    part::load_bytes("part.step", text.as_bytes().to_vec()).unwrap()
}

/// The same part with its seam the straight line it should be.
fn sound() -> String {
    let text = text();
    let line = "#59 = LINE('',#60,#61);";
    let out = text.replace("#59 = HYPERBOLA('',#81,10.,5.);", line);
    assert!(out != text);
    out
}

fn problems(analysis: &Value) -> Vec<Value> {
    let review = api::review(analysis, &Map::new()).unwrap();
    let mut all = review["problems"].as_array().unwrap().clone();
    all.retain(|p| p["code"] == "unread_edges");
    all
}

#[test]
fn an_unread_edge_is_named_in_the_analysis_and_the_review() {
    let (analysis, warnings) = api::analyse_reporting(&load(&text())).unwrap();
    let unread = analysis["unread_edges"].as_array().unwrap();
    assert_eq!(unread.len(), 1, "{unread:?}");
    assert_eq!(unread[0]["entity"], json!(55));
    assert_eq!(unread[0]["faces"], json!([0]));
    let named = format!("edge {} (#55, on face 0)", unread[0]["edge"]);
    let told: Vec<&String> = warnings.iter().filter(|w| w.contains(&named)).collect();
    assert_eq!(told.len(), 1, "{warnings:?}");

    let found = problems(&analysis);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["severity"], "warning");
    assert_eq!(found[0]["faces"], json!([0]));
    assert!(found[0]["message"].as_str().unwrap().contains(&named));
}

#[test]
fn a_part_whose_edges_are_all_read_gives_no_warning() {
    let loaded = load(&sound());
    let (analysis, warnings) = api::analyse_reporting(&loaded).unwrap();
    assert!(analysis.get("unread_edges").is_none());
    assert!(warnings.iter().all(|w| !w.contains("couldn't be read")));
    assert!(problems(&analysis).is_empty());
    let same = revision::diff(&loaded, &loaded).unwrap();
    assert!(serde_json::to_value(&same).unwrap().get("unread").is_none());
}

#[test]
fn several_edges_are_each_named() {
    let edges = [
        json!({"edge": 3, "entity": 55, "faces": [0]}),
        json!({"edge": 8, "entity": 90, "faces": [1, 4]}),
    ];
    let note = features::unread_edges_note(&edges).unwrap();
    assert!(note.starts_with("2 edges "), "{note}");
    assert!(note.contains("edge 3 (#55, on face 0); edge 8 (#90, on faces 1, 4)"));
    assert_eq!(features::unread_edges_note(&[]), None);
}

#[test]
fn diff_says_which_revision_has_the_unread_edge() {
    let (old, new) = (load(&sound()), load(&text()));
    let revised = revision::diff(&old, &new).unwrap();
    assert_eq!(revised.unread.len(), 1, "{:?}", revised.unread);
    assert!(revised.unread[0].starts_with("In the new part, 1 edge couldn't be read"));
    assert!(revised.markdown("part", None).contains(&revised.unread[0]));
}

/// The sound part with both its flat faces on surfaces haecceity does not read.
fn faceless() -> String {
    let mut text = sound();
    for (plane, frame, id) in [("#43", "#44", "#900"), ("#93", "#94", "#901")] {
        let was = format!("{plane} = PLANE('',{frame});");
        assert!(text.contains(&was));
        text = text.replace(
            &was,
            &format!("{plane} = OFFSET_SURFACE('',{id},0.,.F.);\n{id} = PLANE('',{frame});"),
        );
    }
    text
}

const BOTH_FACES: &str = "2 faces couldn't be read: face 1 (#105); face 2 (#109)";

#[test]
fn a_refused_part_names_every_unread_face() {
    let why = api::analyse_reporting(&load(&faceless()))
        .unwrap_err()
        .to_string();
    assert!(why.contains(BOTH_FACES), "{why}");
}

#[test]
fn an_assembly_names_the_unread_geometry_of_every_part() {
    // Unchanged, added and removed: none has a section of its own in the report.
    for (old, new, status, says, times) in [
        (
            vec![text()],
            vec![text()],
            "unchanged",
            "(#55, on face 0)",
            2,
        ),
        (vec![], vec![text()], "added", "(#55, on face 0)", 1),
        (vec![text()], vec![], "removed", "(#55, on face 0)", 1),
        (vec![], vec![faceless()], "added", BOTH_FACES, 1),
    ] {
        let read =
            |texts: &[String]| -> Vec<LoadedPart> { texts.iter().map(|t| load(t)).collect() };
        let (old, new) = (read(&old), read(&new));
        let compared = revision::assembly::diff(&old, &new).unwrap();
        assert_eq!(compared.parts.len(), 1);
        assert_eq!(compared.parts[0].status, status);
        let shown = revision::assembly_diff(&old, &new, &compared, "assembly");
        for told in [
            &shown["report"]["parts"][0]["unread"],
            &shown["parts"][0]["unread"],
            &shown["markdown"],
        ] {
            let told = told.to_string();
            assert_eq!(told.matches(says).count(), times, "{status}: {told}");
        }
    }
    let good = [load(&sound())];
    let compared = revision::assembly::diff(&good, &good).unwrap();
    let shown = revision::assembly_diff(&good, &good, &compared, "assembly");
    assert!(!shown.to_string().contains("unread"), "{shown}");
}

#[test]
fn carry_says_which_file_has_the_unread_edge() {
    let bytes = |text: String| text.into_bytes();
    for (old, new, which) in [(text(), sound(), "old"), (sound(), text(), "new")] {
        let done =
            specify_pmi::carry::carry_bytes(("old.step", bytes(old)), ("new.step", bytes(new)))
                .unwrap();
        let unread = &done.report.unread;
        assert_eq!(unread.len(), 1, "{unread:?}");
        assert!(unread[0].starts_with(&format!("In the {which} part, 1 edge couldn't be read")));
        assert!(done.report.markdown().contains(&unread[0]));
    }
}

#[test]
fn the_command_line_warns_on_analyse_write_and_diff() {
    let dir = std::env::temp_dir().join(format!("specify-unread-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = |name: &str| dir.join(name);
    std::fs::write(at("bad.step"), text()).unwrap();
    std::fs::write(at("good.step"), sound()).unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_specify-pmi"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        let (shown, err) = (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        );
        assert!(out.status.success(), "{args:?}: {shown}{err}");
        (shown, err)
    };
    let named = "(#55, on face 0)";
    let (_, err) = run(&["analyse", "bad.step", "-o", "a.json"]);
    assert!(err.contains(named), "{err}");
    let (_, err) = run(&["analyse", "good.step", "-o", "b.json"]);
    assert!(!err.contains("couldn't be read"), "{err}");
    let (_, err) = run(&["diff", "good.step", "bad.step", "-o", "d"]);
    assert_eq!(err.matches(named).count(), 1, "{err}");
    // An answer, a decided none, and a list that changes nothing: each written its own way.
    for edits in [
        "{\"part.material\": \"steel\"}",
        "{\"none\": [\"part.coating\"]}",
        "{}",
    ] {
        std::fs::write(at("edits.json"), edits).unwrap();
        let (shown, _) = run(&["write", "bad.step", "edits.json", "-o", "w.step"]);
        assert_eq!(shown.matches(named).count(), 1, "{edits}: {shown}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
