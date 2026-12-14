//! The `hole.general_sizes:<feature>` rows (#451): the General sizes the plan gives a hole
//! whose function the file states, which no function answer approves (#449, #450). One row per
//! such hole or group, suggesting they are written under the general tolerance.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::records::GENERAL_SIZES;
use super::{Ctx, GENERAL, Intent, NONE, Question};

/// What one row offers: the file's values that state the function, the sizes (by planner role
/// and nominal) and their faces.
#[derive(Default)]
struct Offer {
    values: Vec<String>,
    sizes: Vec<(String, f64)>,
    faces: BTreeSet<i64>,
}

impl Offer {
    fn add(&mut self, values: &[String], role: &str, nominal: f64, row: &Map<String, Value>) {
        for v in values {
            if !self.values.contains(v) {
                self.values.push(v.clone());
            }
        }
        if !self
            .sizes
            .iter()
            .any(|(r, n)| r == role && (n - nominal).abs() < 1e-9)
        {
            self.sizes.push((role.to_string(), nominal));
        }
        self.faces.extend(
            row.get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64),
        );
    }
}

/// The rows `intent` (planned with the questions' defaults, before approval) offers: each
/// General size [`Ctx::unapproved_general`] would list, and each the planner lists on a hole
/// the file sizes in a group it sizes only partly (`listed`, #449).
pub(super) fn questions(ctx: &Ctx<'_>, intent: &Intent) -> Vec<Question> {
    let mut offers: BTreeMap<String, Offer> = BTreeMap::new();
    let general = |r: &Map<String, Value>| r.get("general") == Some(&Value::Bool(true));
    for row in intent
        .general
        .iter()
        .chain(intent.requirements.iter().filter(|r| general(r)))
    {
        if !general(row)
            || row.get("kind").and_then(Value::as_str) != Some("size")
            || row.contains_key("not_written_reason")
        {
            continue;
        }
        let Some(unapproved) = ctx.unapproved_general(row) else {
            continue;
        };
        let role = row
            .get("planner")
            .and_then(|p| p.pointer("/required/kind/size/role"))
            .and_then(Value::as_str)
            .unwrap_or("size.size");
        let Some(nominal) = row.get("nominal").and_then(Value::as_f64) else {
            continue;
        };
        for id in &unapproved.rows {
            offers
                .entry(id.clone())
                .or_default()
                .add(&unapproved.values, role, nominal, row);
        }
    }
    let functions = ctx.file_functions();
    for row in intent
        .requirements
        .iter()
        .filter(|r| r.get("listed") == Some(&Value::Bool(true)))
    {
        let (Some(role), Some(nominal)) = (
            row.get("role").and_then(Value::as_str),
            row.get("nominal").and_then(Value::as_f64),
        ) else {
            continue;
        };
        for id in super::general_sizes_rows(row) {
            let values: Vec<String> = functions
                .iter()
                .filter(|(_, _, row)| row == id)
                .map(|(_, value, _)| value.to_string())
                .collect();
            offers
                .entry(id.to_string())
                .or_default()
                .add(&values, role, nominal, row);
        }
    }
    offers
        .into_iter()
        .map(|(id, offer)| question(id, offer))
        .collect()
}

/// A stage's name in a prompt: `counterbore`, `mouth chamfer`, `step`.
fn stage_name(stage: &str) -> String {
    match stage.split('.').next().unwrap_or(stage) {
        "steps" => "step".into(),
        "far_steps" => "far step".into(),
        other => other.replace('_', " "),
    }
}

/// The sizes as a drawing would name them: `⌀14 counterbore, 6 deep; bore 10 deep`.
pub(crate) fn describe(sizes: &[(String, f64)]) -> String {
    let mut stages: Vec<(&str, Vec<(&str, f64)>)> = Vec::new();
    for (role, nominal) in sizes {
        let (stage, quantity) = role.rsplit_once('.').unwrap_or((role.as_str(), ""));
        match stages.iter_mut().find(|(s, _)| *s == stage) {
            Some((_, q)) => q.push((quantity, *nominal)),
            None => stages.push((stage, vec![(quantity, *nominal)])),
        }
    }
    stages
        .into_iter()
        .map(|(stage, mut quantities)| {
            let name = stage_name(stage);
            quantities.sort_by_key(|(q, _)| *q != "diameter");
            quantities
                .iter()
                .enumerate()
                .map(|(i, (quantity, n))| {
                    let n = crate::pyfmt::g(*n);
                    let named = |what: String| {
                        if i == 0 {
                            format!("{name} {what}")
                        } else {
                            what
                        }
                    };
                    match *quantity {
                        "diameter" => format!("⌀{n} {name}"),
                        "depth" => named(format!("{n} deep")),
                        "angle" => named(format!("{n}°")),
                        other => named(format!("{} {n}", other.replace('_', " "))),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn question(id: String, offer: Offer) -> Question {
    let feature = id
        .strip_prefix(GENERAL_SIZES)
        .and_then(|f| f.strip_prefix(':'))
        .unwrap_or("")
        .to_string();
    let (whose, which) = if feature.starts_with("hole_patterns") {
        ("these holes'", "these holes")
    } else {
        ("this hole's", "this hole")
    };
    let sizes = describe(&offer.sizes);
    let pause = if sizes.contains(',') { "," } else { "" };
    let stated = if offer.values.is_empty() {
        format!("The file sizes {which} itself.")
    } else {
        format!(
            "The file states {whose} function ({}).",
            offer.values.join("; ")
        )
    };
    let mut q = Question::new(
        id,
        "choice",
        format!("{stated} Write its {sizes}{pause} under the general tolerance?"),
        offer.faces.into_iter().collect(),
    );
    q.title = Some(sizes);
    q.feature = Some(feature);
    q.options = vec![GENERAL.into(), NONE.into()];
    q.default = Some(Value::from(GENERAL));
    q.why = "The file sizes this hole itself, so no answer to its function approves the sizes \
             the plan gives it under the general tolerance. Write them, or decide none."
        .into();
    q.basis = "Measured on the part under the general tolerance.".into();
    q.source = Some(&crate::rule_sources::GENERAL_DIMENSION);
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_named_by_stage() {
        let sizes = [
            ("counterbore.diameter".to_string(), 14.0),
            ("counterbore.depth".to_string(), 6.0),
            ("bore.depth".to_string(), 10.5),
        ];
        assert_eq!(describe(&sizes), "⌀14 counterbore, 6 deep; bore 10.5 deep");
        assert_eq!(
            describe(&[("countersink.angle".to_string(), 90.0)]),
            "countersink 90°"
        );
    }

    #[test]
    fn the_row_suggests_general_and_names_its_sizes() {
        let offer = Offer {
            values: vec!["⌀8 H7".into()],
            sizes: vec![
                ("counterbore.diameter".into(), 14.0),
                ("counterbore.depth".into(), 6.0),
            ],
            faces: [6, 7].into_iter().collect(),
        };
        let q = question("hole.general_sizes:hole_patterns.set:6.7.8.9".into(), offer);
        assert_eq!(
            q.prompt,
            "The file states these holes' function (⌀8 H7). Write its ⌀14 counterbore, 6 \
             deep, under the general tolerance?"
        );
        assert_eq!(q.default, Some(Value::from("general")));
        assert_eq!(q.options, ["general", "none"]);
        assert_eq!(q.faces, [6, 7]);
        assert_eq!(q.label(), "General sizes: ⌀14 counterbore, 6 deep");
    }
}
