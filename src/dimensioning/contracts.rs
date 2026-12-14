//! Answered location contracts stated to the planner (joint list 3.1). Which answers are
//! contracts, their tolerance and their datums are Specify's; the locations a contract states
//! are quiddity's (`Input::contracts`, claims `contract:<generated id>`).
use std::collections::{BTreeMap, BTreeSet};

use quiddity::dimensioning::{self as shared, Contract, Input, Kind, Required, Support, Tolerance};
use serde_json::{Map, Value, json};

use crate::rules::Intent;

use super::{contract, ids, location_contract, overlaps, support};

/// An answered hole location: a `hole.location` row (a contract, or an old snapshot's
/// per-member row) or a `hole.position` row's Basic locations.
pub(super) fn answered_location(r: &Map<String, Value>) -> bool {
    r.get("kind").and_then(Value::as_str) == Some("location")
        && r.get("question")
            .and_then(Value::as_str)
            .is_some_and(|q| q.starts_with("hole.position:") || q.starts_with("hole.location:"))
}

fn answered(r: &Map<String, Value>) -> bool {
    answered_location(r)
        || r.get("kind").and_then(Value::as_str) == Some("position")
            && r.get("question")
                .and_then(Value::as_str)
                .is_some_and(|q| q.starts_with("hole.position:"))
}

/// One contract and the answered rows it comes from (as location contracts, in intent order).
pub(super) struct Answered {
    pub contract: Contract,
    rows: Vec<Map<String, Value>>,
}

/// The contracts the answers make. A hole belongs to the first answer that names it; answers
/// with the same tolerance from the same datum planes make one contract.
pub(super) fn contracts(input: &Input, intent: &Intent) -> Vec<Answered> {
    // Plane datums only: a location measures from a datum plane, never a datum axis.
    let planes: Vec<(String, Vec<usize>)> = intent
        .datums
        .iter()
        .filter_map(|d| Some((d.get("letter")?.as_str()?.to_owned(), ids(d, "faces"))))
        .filter(|(_, faces)| {
            !faces.is_empty()
                && input
                    .planes
                    .iter()
                    .any(|p| faces.iter().all(|f| p.support.faces.contains(f)))
        })
        .collect();
    let answers: Vec<&Map<String, Value>> =
        intent.requirements.iter().filter(|r| answered(r)).collect();
    // The datum planes of each question: those a row names (a contract's `datums`, a
    // position's frame), or, for an old snapshot's per-member rows, those it measures from.
    let mut datums: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for r in &answers {
        let question = r.get("question").and_then(Value::as_str).unwrap_or("");
        let named: Vec<&str> = r
            .get("datums")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        // A position whose file already states its locations (a frame change in place)
        // locates from no datums.
        if r.get("locations_stated") == Some(&json!(true)) {
            datums.entry(question).or_default();
            continue;
        }
        let mut reference = ids(r, "reference");
        reference.sort_unstable();
        let entry = datums.entry(question).or_default();
        for (letter, faces) in &planes {
            let mut sorted = faces.clone();
            sorted.sort_unstable();
            if named.contains(&letter.as_str())
                || (answered_location(r) && !reference.is_empty() && reference == sorted)
            {
                entry.insert(letter.clone());
            }
        }
    }
    let mut out: BTreeMap<String, Answered> = BTreeMap::new();
    for h in &input.holes {
        let Some(r) = answers
            .iter()
            .find(|r| overlaps(&ids(r, "faces"), &h.support.faces))
        else {
            continue;
        };
        let answer = location_contract(r);
        let question = answer.get("question").and_then(Value::as_str).unwrap_or("");
        let labels: Vec<String> = datums
            .get(question)
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let tolerance = contract(&answer);
        let entry = out
            .entry(json!([tolerance, labels]).to_string())
            .or_insert_with(|| Answered {
                contract: Contract::new(vec![], tolerance, labels),
                rows: vec![],
            });
        entry.contract.members.push(h.support.feature.clone());
    }
    for a in out.values_mut() {
        let members: Vec<&[usize]> = input
            .holes
            .iter()
            .filter(|h| a.contract.members.contains(&h.support.feature))
            .map(|h| h.support.faces.as_slice())
            .collect();
        a.rows = answers
            .iter()
            .filter(|r| members.iter().any(|m| overlaps(&ids(r, "faces"), m)))
            .map(|r| location_contract(r))
            .collect();
    }
    out.into_values().collect()
}

/// The answered row a contract claim is written as, for one member hole: the first answer on
/// the claim's target hole, else the first answer on any hole it covers, named for that hole.
pub(super) fn authority(
    input: &Input,
    contracts: &[Answered],
    r: &Required,
) -> Option<Map<String, Value>> {
    let covered: Vec<&quiddity::dimensioning::Hole> = input
        .holes
        .iter()
        .filter(|h| r.covers.contains(&h.support.feature))
        .collect();
    let a = contracts.iter().find(|a| {
        covered
            .iter()
            .any(|h| a.contract.members.contains(&h.support.feature))
    })?;
    let target = match &r.kind {
        Kind::Location { to, .. } => covered.iter().find(|h| h.support.feature == to.feature),
        _ => None,
    };
    let (row, hole) = target
        .and_then(|h| {
            a.rows
                .iter()
                .find(|row| overlaps(&ids(row, "faces"), &h.support.faces))
                .map(|row| (row, *h))
        })
        .or_else(|| {
            a.rows.iter().find_map(|row| {
                let faces = ids(row, "faces");
                covered
                    .iter()
                    .find(|h| overlaps(&faces, &h.support.faces))
                    .map(|h| (row, *h))
            })
        })?;
    let mut row = row.clone();
    row.insert(
        "feature".into(),
        json!(hole.support.feature.replacen("hole:", "holes:", 1)),
    );
    Some(row)
}

/// Answers win over General where the planner cannot say so itself (D8 and a stated size on
/// part of a planned group): a General diameter on an answered hole, or a General location
/// of a hole a position or an answered location locates, is reported, not written.
pub(super) fn drop_general_conflicts(
    required: &mut Vec<Required>,
    input: &Input,
    intent: &Intent,
    group_supports: &[Support],
    general_sizes: &BTreeSet<String>,
    unresolved: &mut Vec<Map<String, Value>>,
) {
    // A General stage diameter is that of the holes whose stage of its role an answered size
    // names (#168): replaced there by the answer, as specified-wins replaces one covering
    // the same holes. Over a pattern answered on some members only, it stays on the rest (#440).
    let answered: Vec<Vec<usize>> = intent
        .requirements
        .iter()
        .filter(|row| {
            row.get("kind").and_then(Value::as_str) == Some("size")
                && row.get("general") != Some(&json!(true))
                && row.get("stored") != Some(&json!(true))
        })
        .map(|row| ids(row, "faces"))
        .collect();
    // The file's own sizes (not those Specify wrote), by faces and whether a diameter. A hole
    // with one on any of its faces is the file's (#449, Paul): a group's General sizes are not
    // its to approve. The file's own size stays alone where it states that role; the hole's
    // other General sizes are listed, as #450 lists a stated hole's (#451 offers them).
    let file_sizes: Vec<(Vec<usize>, bool)> = intent
        .requirements
        .iter()
        .filter(|row| {
            row.get("kind").and_then(Value::as_str) == Some("size")
                && row.get("stored") == Some(&json!(true))
                && row.get("specify_written") != Some(&json!(true))
        })
        .map(|row| {
            (
                ids(row, "faces"),
                row.get("size_kind").and_then(Value::as_str) == Some("diameter"),
            )
        })
        .collect();
    // Every size the file states, whoever wrote it: one on a file-sized hole's stage is that
    // stage's, so nothing is listed or offered for it (a reopened file Specify wrote, #451).
    let stated_sizes: Vec<(Vec<usize>, bool)> = intent
        .requirements
        .iter()
        .filter(|row| {
            row.get("kind").and_then(Value::as_str) == Some("size")
                && row.get("stored") == Some(&json!(true))
        })
        .map(|row| {
            (
                ids(row, "faces"),
                row.get("size_kind").and_then(Value::as_str) == Some("diameter"),
            )
        })
        .collect();
    // And every length the file states, by the holes it measures: a depth Specify planned
    // names them (one to a point on the axis has no face there), any other by the faces at
    // its ends.
    let stated_lengths: Vec<(Vec<usize>, f64)> = intent
        .requirements
        .iter()
        .filter(|row| {
            row.get("kind").and_then(Value::as_str) == Some("location")
                && row.get("stored") == Some(&json!(true))
        })
        .filter_map(|row| {
            let on = if row.contains_key("measures") {
                ids(row, "measures")
            } else {
                let mut on = ids(row, "faces");
                on.extend(ids(row, "reference"));
                on
            };
            Some((on, row.get("distance")?.as_f64()?))
        })
        .collect();
    let file_sized = |h: &shared::Hole| {
        file_sizes
            .iter()
            .any(|(faces, _)| faces.iter().any(|f| h.support.faces.contains(f)))
    };
    // The General sizes a hole's `hole.general_sizes` row approves (#451), each planned for the
    // approved holes alone, as the planner names a size of its own (`dim:<feature>/<role>`).
    let mut approved: Vec<Required> = Vec::new();
    let general_sizes_row =
        |hole: &str| format!("hole.general_sizes:{}", hole.replacen("hole:", "holes:", 1));
    required.retain_mut(|r| {
        let Kind::Size { role, .. } = &r.kind else {
            return true;
        };
        let role = role.clone();
        let diameter = role.ends_with(".diameter");
        if r.tolerance != Tolerance::General || !(diameter || role.ends_with(".depth")) {
            return true;
        }
        // The faces of a hole's `role`: its stage's, or for the bore its faces off its stages.
        let role_faces = |h: &shared::Hole| -> Vec<usize> {
            if role.starts_with("bore.") {
                let stages: BTreeSet<usize> = h
                    .details
                    .iter()
                    .flat_map(|d| d.stage.iter().copied())
                    .collect();
                h.support
                    .faces
                    .iter()
                    .copied()
                    .filter(|f| !stages.contains(f))
                    .collect()
            } else {
                h.details
                    .iter()
                    .filter(|d| d.role == role)
                    .flat_map(|d| d.stage.iter().copied())
                    .collect()
            }
        };
        let covered: Vec<&shared::Hole> = input
            .holes
            .iter()
            .filter(|h| r.covers.contains(&h.support.feature))
            .collect();
        let sized: Vec<&&shared::Hole> = covered.iter().filter(|h| file_sized(h)).collect();
        // Only past some holes: a row on the file's holes alone is #450's to list, by the
        // file's own sizes.
        if !sized.is_empty() && sized.len() < covered.len() {
            let mut listed: Vec<(String, Vec<usize>)> = Vec::new();
            for h in &sized {
                let faces = role_faces(h);
                // A size the file states there, or for a diameter an answer (an added fit)
                // written there: a fit on a counterbore leaves its depth General (#451).
                let states_it = stated_sizes.iter().any(|(on, is_diameter)| {
                    *is_diameter == diameter && on.iter().any(|f| faces.contains(f))
                }) || (diameter
                    && answered
                        .iter()
                        .any(|on| on.iter().any(|f| faces.contains(f))))
                    || (!diameter
                        && stated_lengths.iter().any(|(on, d)| {
                            (d - r.nominal).abs() < 1e-4
                                && on
                                    .iter()
                                    .any(|f| faces.contains(f) || h.support.faces.contains(f))
                        }));
                if !states_it {
                    listed.push((h.support.feature.clone(), faces));
                }
            }
            let (written, listed): (Vec<_>, Vec<_>) = listed
                .into_iter()
                .partition(|(h, _)| general_sizes.contains(&general_sizes_row(h)));
            if !written.is_empty() {
                let holes: Vec<String> = written.into_iter().map(|(h, _)| h).collect();
                let feature = if holes.len() == 1 {
                    holes[0].clone()
                } else {
                    format!("multiple[{}]", holes.join(","))
                };
                let mut own = r.clone();
                own.id = format!("dim:{feature}/{role}");
                if let Kind::Size { feature: f, .. } = &mut own.kind {
                    *f = feature;
                }
                own.count = holes.len();
                own.covers = holes;
                approved.push(own);
            }
            if !listed.is_empty() {
                let holes: Vec<&str> = listed.iter().map(|(h, _)| h.as_str()).collect();
                let rows: Vec<String> = holes.iter().map(|h| general_sizes_row(h)).collect();
                let faces: Vec<usize> =
                    listed.iter().flat_map(|(_, f)| f.iter().copied()).collect();
                let nominal = (r.nominal * 1e4).round() / 1e4;
                unresolved.push(
                    json!({"kind": "size", "feature": holes.join(","), "faces": faces,
                    "nominal": r.nominal, "listed": true, "role": role,
                    "general_sizes": rows,
                    "not_written_reason": format!(
                        "general size {nominal} on {} faces {faces:?}: the file sizes this hole \
                         itself, so no answer approves its general size",
                        holes.join(",")
                    )})
                    .as_object()
                    .unwrap()
                    .clone(),
                );
            }
            let rest: Vec<String> = covered
                .iter()
                .filter(|h| !file_sized(h))
                .map(|h| h.support.feature.clone())
                .collect();
            let narrowed = if rest.len() == 1 {
                rest[0].clone()
            } else {
                format!("multiple[{}]", rest.join(","))
            };
            if let Kind::Size { feature, .. } = &mut r.kind {
                *feature = narrowed;
            }
            r.count = rest.len();
            r.covers = rest;
        }
        let role = &role;
        if role.starts_with("bore.") {
            return true;
        }
        // An answered stage (#168, #440) is a diameter's.
        if !role.ends_with(".diameter") {
            return true;
        }
        let named = |hole: &&shared::Hole| {
            let stage: Vec<usize> = hole
                .details
                .iter()
                .filter(|d| &d.role == role)
                .flat_map(|d| d.stage.iter().copied())
                .collect();
            // Any of them: an answer on part of a stage is written on the whole stage
            // (`answered_roles`, `step_stages`), so it is that hole's (#441's split stages).
            !stage.is_empty()
                && stage.iter().any(|f| {
                    answered
                        .iter()
                        .any(|faces| faces.contains(f) && stage_roles(input, faces).contains(role))
                })
        };
        let covered: Vec<&shared::Hole> = input
            .holes
            .iter()
            .filter(|h| r.covers.contains(&h.support.feature))
            .collect();
        let rest: Vec<String> = covered
            .iter()
            .filter(|h| !named(h))
            .map(|h| h.support.feature.clone())
            .collect();
        if rest.is_empty() {
            return false;
        }
        if rest.len() < covered.len() {
            // Its own group, as `specified_rows` names one: the pattern's (shared with the
            // pattern's other sizes) would carry the narrowed members for them all.
            let narrowed = if rest.len() == 1 {
                rest[0].clone()
            } else {
                format!("multiple[{}]", rest.join(","))
            };
            if let Kind::Size { feature, .. } = &mut r.kind {
                *feature = narrowed;
            }
            r.count = rest.len();
            r.covers = rest;
        }
        true
    });
    required.extend(approved);
    required.retain_mut(|r| {
        if r.tolerance != Tolerance::General { return true; }
        let requested = match &r.kind {
            Kind::Size { role,.. } if role == "bore.diameter" => "size",
            Kind::Location { to,.. } if !to.plane => "location",
            _ => return true,
        };
        // The faces of each answer this General conflicts with.
        // A location contract's own lines are the planner's (`covered_by_contracts`).
        let answers: Vec<Vec<usize>> = intent.requirements.iter().filter(|row| !answered_location(row)).filter_map(|row| {
            let kind = row.get("kind").and_then(Value::as_str);
            let position = requested == "location" && kind == Some("position")
                && matches!(&r.kind, Kind::Location { from, to, .. }
                    if !from.faces.is_empty() && !to.faces.is_empty());
            if (kind != Some(requested) && !position)
                || row.get("general") == Some(&json!(true)) { return None; }
            if requested == "size" && row.get("size_kind").and_then(Value::as_str)
                .is_some_and(|kind| kind != "diameter") { return None; }
            // A size on a counterbore's or step's faces only is that stage's, not the bore's
            // (#168): the bore keeps its General diameter.
            if requested == "size" && !stage_roles(input, &ids(row, "faces")).is_empty() {
                return None;
            }
            if let Kind::Location { direction,.. } = &r.kind
                && let Some(reference) = support(input,&ids(row,"reference"),group_supports)
                && let Some(plane) = input.planes.iter().find(|p| p.support == reference)
                && shared::axis_direction(plane.axis) != *direction { return None; }
            let mut faces = ids(row,"faces");
            if faces.is_empty() && let Some(feature) = row.get("feature").and_then(Value::as_str)
                && (feature.starts_with("holes:") || feature.starts_with("hole_patterns.")) {
                faces = feature.rsplit(':').next().unwrap_or("").split('.')
                    .filter_map(|n| n.parse().ok()).collect();
            }
            Some(faces)
        }).collect();
        // The covered holes an answer is on: for a size, on the hole's bore, not only on its
        // stages (a fit across one hole's counterbore and another's plain bore, #450).
        let on_bore = |faces: &[usize], h: &shared::Hole| {
            let on: Vec<usize> = faces.iter().copied().filter(|f| h.support.faces.contains(f)).collect();
            !on.is_empty() && (requested != "size" || stage_roles(input, &on).is_empty())
        };
        let hit: Vec<&String> = r.covers.iter().filter(|id| input.holes.iter().any(|h|
            &h.support.feature == *id
            && answers.iter().any(|faces| on_bore(faces, h))
            && match &r.kind {
                Kind::Location { to,.. } => overlaps(&to.faces,&h.support.faces),
                _ => true,
            })).collect();
        if hit.is_empty() {
            return true;
        }
        // A General bore size over a group answered on some members only stays on the rest
        // (#443), under a feature of its own as a narrowed stage size is (#440). A file's own
        // size on a member is that hole's alone (#449, Paul), as an answer is.
        if requested == "size" && hit.len() < r.covers.len() {
            let rest: Vec<String> = r.covers.iter().filter(|id| !hit.contains(id)).cloned().collect();
            let narrowed = if rest.len() == 1 {
                rest[0].clone()
            } else {
                format!("multiple[{}]", rest.join(","))
            };
            if let Kind::Size { feature, .. } = &mut r.kind {
                *feature = narrowed;
            }
            r.count = rest.len();
            r.covers = rest;
            return true;
        }
        unresolved.push(json!({"kind":requested, "feature":r.covers.join(","),
            "faces":[], "nominal":r.nominal,
            "not_written_reason":format!("shared planner {}: General contract conflicts with an answered requirement; retained answered intent instead",r.id)})
            .as_object().unwrap().clone());
        false
    });
}

/// The stage diameters an answered size on `faces` is, read as `specified_rows` reads it: over
/// every hole its faces touch, and empty unless all its faces are stage faces.
fn stage_roles(input: &Input, faces: &[usize]) -> Vec<String> {
    let holes: BTreeSet<String> = input
        .holes
        .iter()
        .filter(|h| overlaps(faces, &h.support.faces))
        .map(|h| h.support.feature.clone())
        .collect();
    super::specified::answered_roles(input, &holes, faces)
}
