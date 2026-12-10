//! The drawing's interview choices: its length units and dimensioning standard.

use serde_json::{Map, Value};

use crate::rule_sources::{DRAWING_STANDARD, DRAWING_UNITS, Rule};
use crate::rules::{Question, Result, invalid};

pub(crate) const UNITS: &str = "part.units";
pub(crate) const STANDARD: &str = "part.standard";

pub(crate) fn is_choice(id: &str) -> bool {
    matches!(id, UNITS | STANDARD)
}

/// One of the two length systems an interview can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LengthSystem {
    Millimetres,
    Inches,
}

impl LengthSystem {
    fn code(self) -> &'static str {
        match self {
            Self::Millimetres => "mm",
            Self::Inches => "in",
        }
    }
}

/// Propose from the part's geometry unit. A person's choice also works on a STEP whose
/// geometry is in the other system. The standard follows that choice until given explicitly.
pub(crate) fn questions(
    analysis: &Map<String, Value>,
    answers: &Map<String, Value>,
) -> Result<[Question; 2]> {
    let from_file = if analysis.get("declared_length_unit").and_then(Value::as_str) == Some("inch")
    {
        LengthSystem::Inches
    } else {
        LengthSystem::Millimetres
    };
    let units = ["mm", "in"];
    let standards = ["ASME Y14.5-2018", "ASME Y14.5-2009", "ISO GPS"];
    let choice = |id: &str, options: &[&str]| -> Result<Option<&str>> {
        let Some(value) = answers.get(id) else {
            return Ok(None);
        };
        let Some(value) = value.as_str().filter(|value| options.contains(value)) else {
            return invalid(format!("{id}: choose {}", options.join(", ")));
        };
        Ok(Some(value))
    };
    let length = choice(UNITS, &units)?.unwrap_or(from_file.code());
    choice(STANDARD, &standards)?;
    let question = |id: &str,
                    prompt: &str,
                    default: &str,
                    options: &[&str],
                    why: &str,
                    basis: &str,
                    source: &'static Rule| Question {
        default: Some(Value::from(default)),
        options: options.iter().map(|s| (*s).into()).collect(),
        why: why.into(),
        basis: basis.into(),
        source: Some(source),
        attention: "refine",
        ..Question::new(id.into(), "choice", prompt.into(), Vec::new())
    };
    Ok([
        question(
            UNITS,
            "Which length units does the drawing use?",
            from_file.code(),
            &units,
            "Set this from the drawing when it uses a different unit than the STEP geometry.",
            "Inches for inch STEP geometry, millimetres otherwise.",
            &DRAWING_UNITS,
        ),
        question(
            STANDARD,
            "Which dimensioning standard governs the drawing?",
            if length == "in" {
                standards[0]
            } else {
                standards[2]
            },
            &standards,
            "Choose the standard the drawing states.",
            "Proposed from the drawing's length units.",
            &DRAWING_STANDARD,
        ),
    ])
}
