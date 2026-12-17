//! Two revisions of an assembly compared part by part: gramil's, with its shaft and drive
//! plate changed (tests/fixtures/revisions/gramil_assembly.py).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use specify_pmi::part::load_all;
use specify_pmi::revision::assembly;

fn fixture(which: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "tests/fixtures/revisions/gramil_assembly.{which}.step.gz"
    ))
}

fn dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "specify-pmi-assembly-{name}-{}",
        std::process::id()
    ))
}

fn diff(out: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_specify-pmi"))
        .arg("diff")
        .args([fixture("old"), fixture("new")])
        .args(["--title", "gramil_assembly.step", "-o"])
        .arg(out)
        .args(extra)
        .output()
        .unwrap()
}

fn json_file(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_parts_pair_by_name_and_only_the_two_changed_parts_are_changed() {
    let (old, new) = (
        load_all(&fixture("old")).unwrap(),
        load_all(&fixture("new")).unwrap(),
    );
    let a = assembly::diff(&old, &new).unwrap();
    assert_eq!(a.parts.len(), 12);
    let changed: Vec<&str> = a
        .parts
        .iter()
        .filter(|p| p.status == "changed")
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(changed, ["GRM-02 shaft", "GRM-04 drive plate"]);
    assert_eq!(
        a.parts.iter().filter(|p| p.status == "unchanged").count(),
        10
    );
    let retainer = a
        .parts
        .iter()
        .find(|p| p.name == "GRM-06 blade retainer")
        .unwrap();
    assert_eq!(
        (
            retainer.old.as_ref().unwrap().instances,
            retainer.new.as_ref().unwrap().instances
        ),
        (4, 4)
    );
    assert_eq!(a.verdict, "ok");
    assert_eq!(
        a.summary,
        "2 parts changed (GRM-02 shaft, GRM-04 drive plate), 10 unchanged."
    );
}

#[test]
fn the_command_line_writes_the_parts_table_each_changed_part_and_the_picture() {
    let out = dir("report");
    let viewer = "https://draftwright.io/diff?repo=o/r&base=b&head=h&path=a.step";
    let run = diff(&out, &["--viewer", viewer]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let printed: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(printed["verdict"], "ok");
    let md = std::fs::read_to_string(out.join("report.md")).unwrap();
    assert!(
        md.starts_with(
            "### gramil_assembly.step: Specify\n\n✅ 2 parts changed (GRM-02 shaft, GRM-04 drive \
             plate), 10 unchanged.\n\n![The assembly: changed, re-counted and moved parts in orange, \
             added in green, removed in red](model.png)\n\n| Part | Quantity | Change |\n|---|---|---|\n\
             | GRM-02 shaft | 1 | ✅ changed |\n| GRM-04 drive plate | 1 | ✅ changed |\n\n\
             10 other parts are unchanged.\n\n#### GRM-02 shaft\n\n"
        ),
        "{md}"
    );
    assert!(
        md.contains("#### GRM-04 drive plate\n\n✅ 1 hole changed."),
        "{md}"
    );
    assert!(
        md.contains(&format!(
            "[Turn GRM-04 drive plate round in 3D]({viewer}&part=GRM-04%20drive%20plate)"
        )),
        "{md}"
    );
    assert!(md.contains(": diameter 2.2 → 2.4\n"), "{md}");
    assert!(
        md.contains("#### GRM-02 shaft\n\n✅ 1 hole changed."),
        "{md}"
    );
    assert!(md.contains(": depth 2.5 → 3.5\n"), "{md}");
    assert_eq!(md.matches("](model.png)").count(), 1, "one picture");
    let png = std::fs::read(out.join("model.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 1824);
    let report = json_file(out.join("report.json"));
    assert_eq!(report["parts"].as_array().unwrap().len(), 12);
    assert_eq!(report["parts"][1]["report"]["verdict"], "ok");
    // Diff reads the files' PMI only and writes no answers (ADR P11).
    assert!(!out.join("answers.json").exists());
}

#[test]
fn one_part_of_an_assembly_is_still_compared_on_its_own() {
    let out = dir("part");
    let run = diff(&out, &["--part", "5"]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let md = std::fs::read_to_string(out.join("report.md")).unwrap();
    assert!(
        md.starts_with("### gramil_assembly.step: Specify\n\n✅ 1 hole changed."),
        "{md}"
    );
    assert!(!md.contains("| Part |"), "{md}");
    assert!(json_file(out.join("report.json")).get("parts").is_none());
}

fn part_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/parts/{name}"))
}

/// `parts/assembly.step` (a plate, and a pin placed twice) with *edit* made to its text.
fn variant(name: &str, edit: impl Fn(&str) -> String) -> PathBuf {
    let text = std::fs::read_to_string(part_fixture("assembly.step")).unwrap();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("assembly-{name}.step"));
    std::fs::write(&path, edit(&text)).unwrap();
    path
}

fn compared(old: &Path, new: &Path) -> assembly::Assembly {
    assembly::diff(&load_all(old).unwrap(), &load_all(new).unwrap()).unwrap()
}

fn statuses(a: &assembly::Assembly) -> Vec<(&str, &str)> {
    a.parts
        .iter()
        .map(|p| (p.name.as_str(), p.status))
        .collect()
}

#[test]
fn each_kind_of_part_change_is_named_and_counted() {
    let base = part_fixture("assembly.step");
    let same = compared(&base, &base);
    assert_eq!(
        statuses(&same),
        [("plate", "unchanged"), ("pin", "unchanged")]
    );
    assert_eq!(same.summary, "No part changed (2 unchanged).");

    let moved = variant("moved", |t| {
        t.replace(
            "#24 = CARTESIAN_POINT('',(30.,0.,5.));",
            "#24 = CARTESIAN_POINT('',(40.,0.,5.));",
        )
    });
    let a = compared(&base, &moved);
    assert_eq!(statuses(&a), [("plate", "unchanged"), ("pin", "moved")]);
    assert_eq!(a.summary, "1 part moved (pin), 1 unchanged.");
    assert_eq!(a.parts[1].gone.len(), 1, "one placement went");

    // The second pin's placement taken out.
    let fewer = variant("fewer", |t| {
        let i = t.find("#1267 = CONTEXT").unwrap();
        let j = i + t[i..].find("ENDSEC;").unwrap();
        format!("{}{}", &t[..i], &t[j..])
    });
    let a = compared(&base, &fewer);
    assert_eq!(statuses(&a), [("plate", "unchanged"), ("pin", "quantity")]);
    assert_eq!(a.summary, "1 part quantity changed (pin), 1 unchanged.");
    let pin = &a.parts[1];
    assert_eq!(
        (
            pin.old.as_ref().unwrap().instances,
            pin.new.as_ref().unwrap().instances
        ),
        (2, 1)
    );
    assert_eq!(pin.gone.len(), 1);

    let renamed = variant("renamed", |t| {
        t.replace(
            "PRODUCT('plate','plate'",
            "PRODUCT('base plate','base plate'",
        )
    });
    let a = compared(&base, &renamed);
    assert_eq!(
        statuses(&a),
        [
            ("base plate", "added"),
            ("pin", "unchanged"),
            ("plate", "removed")
        ]
    );
    assert_eq!(
        a.summary,
        "1 part added (base plate), 1 removed (plate), 1 unchanged."
    );

    // A single part against an assembly: its part is paired by name like any other.
    let a = compared(&part_fixture("plate.step"), &base);
    assert_eq!(
        statuses(&a),
        [
            ("plate", "added"),
            ("pin", "added"),
            ("COMPOUND", "removed")
        ]
    );
}

#[test]
fn a_part_turned_round_in_its_own_frame_is_moved_not_unchanged() {
    let fixture = |which: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "tests/fixtures/revisions/plate_turned.{which}.step.gz"
        ))
    };
    let a = compared(&fixture("old"), &fixture("new"));
    assert_eq!(statuses(&a), [("plate", "moved"), ("block", "unchanged")]);
    assert_eq!(a.summary, "1 part moved (plate), 1 unchanged.");
    // The square block fits turned 90° as well as it lies: its tie is said, though it has no
    // section of its own.
    let md = a.markdown("plate_turned.step", None, None);
    assert!(
        md.contains(
            "**block** (unchanged): Matched in the file's frame; a 90° turn about Z fits equally."
        ),
        "{md}"
    );
}

fn decode_png(png: &[u8]) -> (usize, usize, Vec<[i32; 3]>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let pixels = buf[..info.buffer_size()]
        .chunks(3)
        .map(|p| [p[0] as i32, p[1] as i32, p[2] as i32])
        .collect();
    (info.width as usize, info.height as usize, pixels)
}

#[test]
fn a_renamed_part_s_ghost_does_not_tint_the_part_in_its_place() {
    let base = part_fixture("assembly.step");
    let renamed = variant("renamed-picture", |t| {
        t.replace(
            "PRODUCT('plate','plate'",
            "PRODUCT('base plate','base plate'",
        )
    });
    let (old, new) = (load_all(&base).unwrap(), load_all(&renamed).unwrap());
    let a = assembly::diff(&old, &new).unwrap();
    let (w, _h, pixels) = decode_png(&a.picture(&old, &new, 300));
    let panel = (w - w / 76) / 2;
    let after: Vec<[i32; 3]> = pixels
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % w >= w - panel)
        .map(|(_, p)| p)
        .collect();
    // In After, the added plate is green and the pins grey: nothing red, orange or brown.
    let green = after.iter().filter(|p| p[1] > p[0] + 60).count();
    let reddish = after.iter().filter(|p| p[0] > p[1] + 30).count();
    assert!(green > after.len() / 10, "{green} green of {}", after.len());
    assert_eq!(reddish, 0);
}

#[test]
fn an_assembly_with_one_part_removed_and_one_added_colours_each_on_its_panel() {
    // Old: plate + pin at (-30, 0, 5) (left side of panel).
    let old_path = variant("one-removed-old", |t| {
        let i = t.find("#1267 = CONTEXT").unwrap();
        let j = i + t[i..].find("ENDSEC;").unwrap();
        format!("{}{}", &t[..i], &t[j..])
    });
    // New: plate + peg at (30, 0, 5) (right side of panel).
    let new_path = variant("one-added-new", |t| {
        let i = t.find("#1261 = CONTEXT").unwrap();
        let j = i + t[i..].find("#1267 = CONTEXT").unwrap();
        format!("{}{}", &t[..i], &t[j..]).replace("PRODUCT('pin','pin'", "PRODUCT('peg','peg'")
    });
    let (old, new) = (load_all(&old_path).unwrap(), load_all(&new_path).unwrap());
    let a = assembly::diff(&old, &new).unwrap();
    assert_eq!(
        statuses(&a),
        [("plate", "unchanged"), ("peg", "added"), ("pin", "removed"),]
    );
    let (w, h, pixels) = decode_png(&a.picture(&old, &new, 600));
    let panel = (w - w / 76) / 2;
    let right_x = w - panel;
    let (mut before_left_red, mut before_right_reddish, mut before_green) =
        (0usize, 0usize, 0usize);
    let (mut after_opaque_red, mut after_left_green, mut after_right_green) =
        (0usize, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let p = pixels[y * w + x];
            let opaque_red = p[0] > 4 * p[1] && p[1] <= 42 && p[0] > 90;
            let reddish = p[0] > p[1] + 20;
            let green = p[1] > p[0] + 60 && p[1] > p[2] + 40;
            let orange = p[0] > p[1] + 30 && p[1] > p[2] + 30;
            assert!(!orange, "no changed/moved orange at {x},{y}: {p:?}");
            if x < panel {
                before_green += usize::from(green);
                if x < panel / 2 {
                    before_left_red += usize::from(opaque_red);
                } else {
                    before_right_reddish += usize::from(reddish);
                }
            } else if x >= right_x {
                after_opaque_red += usize::from(opaque_red);
                if x < right_x + panel / 2 {
                    after_left_green += usize::from(green);
                } else {
                    after_right_green += usize::from(green);
                }
            }
        }
    }
    assert!(
        before_left_red > 500 && before_left_red > after_opaque_red * 4,
        "removed pin solid red in Before: before={before_left_red}, after={after_opaque_red}"
    );
    assert_eq!(
        before_right_reddish, 0,
        "unchanged plate stays grey in Before"
    );
    assert_eq!(before_green, 0, "added peg absent in Before");
    assert_eq!(after_left_green, 0);
    assert!(
        after_right_green > 50,
        "added peg green in After: {after_right_green}"
    );
}

#[test]
fn a_moved_part_is_red_in_before_only_at_its_gone_placement() {
    let base = part_fixture("assembly.step");
    let moved = variant("moved-picture", |t| {
        t.replace(
            "#24 = CARTESIAN_POINT('',(30.,0.,5.));",
            "#24 = CARTESIAN_POINT('',(40.,0.,5.));",
        )
    });
    let (old, new) = (load_all(&base).unwrap(), load_all(&moved).unwrap());
    let a = assembly::diff(&old, &new).unwrap();
    assert_eq!(statuses(&a), [("plate", "unchanged"), ("pin", "moved")]);
    assert_eq!(a.parts[1].gone, [1]);
    let (w, h, pixels) = decode_png(&a.picture(&old, &new, 600));
    let panel = (w - w / 76) / 2;
    let right_x = w - panel;
    let (mut before_left_reddish, mut before_right_red, mut before_orange) =
        (0usize, 0usize, 0usize);
    let (mut after_opaque_red, mut after_orange) = (0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let p = pixels[y * w + x];
            let opaque_red = p[0] > 4 * p[1] && p[1] <= 42 && p[0] > 90;
            let reddish = p[0] > p[1] + 20;
            let orange = p[0] > p[1] + 30 && p[1] > p[2] + 30;
            if x < panel {
                before_orange += usize::from(orange);
                if x < panel / 2 {
                    before_left_reddish += usize::from(reddish);
                } else {
                    before_right_red += usize::from(opaque_red);
                }
            } else if x >= right_x {
                after_opaque_red += usize::from(opaque_red);
                after_orange += usize::from(orange);
            }
        }
    }
    assert_eq!(
        before_left_reddish, 0,
        "unmoved pin placement stays grey in Before"
    );
    assert!(
        before_right_red > 500 && before_right_red > after_opaque_red * 4,
        "moved pin's gone placement is solid red in Before: before={before_right_red}, after={after_opaque_red}"
    );
    assert_eq!(before_orange, 0);
    assert!(
        after_orange > 100,
        "moved pin is orange in After: {after_orange}"
    );
}

/// A part whose requirements changed and that also lost a placement is `changed`, which does not
/// say so: Before still shows the placement that went.
#[test]
fn a_placement_lost_by_a_part_with_only_pmi_changes_is_red_in_before() {
    let base = part_fixture("assembly.step");
    let moved = variant("pmi-and-moved-picture", |t| {
        t.replace(
            "#24 = CARTESIAN_POINT('',(30.,0.,5.));",
            "#24 = CARTESIAN_POINT('',(40.,0.,5.));",
        )
    });
    let (old, new) = (load_all(&base).unwrap(), load_all(&moved).unwrap());
    let mut a = assembly::diff(&old, &new).unwrap();
    // As the comparison leaves a part whose PMI changed.
    a.parts[1].status = "changed";
    a.parts[1].gone.clear();
    let (w, h, pixels) = decode_png(&a.picture(&old, &new, 600));
    let panel = (w - w / 76) / 2;
    let red = |from: usize, to: usize| {
        (0..h)
            .flat_map(|y| (from..to).map(move |x| y * w + x))
            .filter(|&i| pixels[i][0] > pixels[i][1] + 20)
            .count()
    };
    assert_eq!(red(0, panel / 2), 0, "the pin still in its place is grey");
    assert!(red(panel / 2, panel) > 500, "the lost placement is red");
}

/// A requirement changed in one part, with no geometry changed, reaches the assembly's verdict.
#[test]
fn a_requirement_changed_in_one_part_makes_the_assembly_decide() {
    use specify_pmi::{api, writer};
    let base = load_all(&part_fixture("assembly.step")).unwrap();
    let pin = base.len() - 1;
    let with = |material: &str| {
        let answers = serde_json::json!({ "part.material": material });
        let answers = answers.as_object().unwrap().clone();
        let analysis = api::analyse(&base[pin]).unwrap();
        let intent = api::apply(&analysis, &answers, true).unwrap();
        let bytes = writer::write_bytes(&base[pin], &intent, Some(&answers)).unwrap();
        let path = dir(&format!("material-{material}")).with_extension("step");
        std::fs::write(&path, bytes.0).unwrap();
        let parts = load_all(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        parts
    };
    let (steel, brass) = (with("steel"), with("brass"));
    let same = assembly::diff(&steel, &steel).unwrap();
    assert_eq!(same.verdict, "ok");
    let added = assembly::diff(&base, &steel).unwrap();
    assert_eq!(added.verdict, "ok", "{}", added.summary);
    let changed = assembly::diff(&steel, &brass).unwrap();
    let marks: Vec<_> = changed
        .parts
        .iter()
        .map(|p| {
            (
                p.status,
                p.revised.as_ref().map(|r| r.verdict.as_str()).unwrap(),
            )
        })
        .collect();
    assert_eq!(marks, [("unchanged", "ok"), ("changed", "decide")]);
    assert_eq!(changed.verdict, "decide", "{}", changed.summary);
}
