//! The matching behind the report, for a caller that compares it with its own (#229): where every
//! old face went, and the motion the parts were matched under.

use std::collections::BTreeMap;

use quiddity::correspondence::{self as qc, Class, Correspondence};
use serde::Serialize;

/// The report's optional members, asked for with [`super::DiffOptions::face_map`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Matching {
    /// Every old face, those of no feature included, and what it is in the new part, under the
    /// motion of `alignment`: on a symmetric part another of its `alternatives` can pair like
    /// faces the other way round.
    pub face_map: BTreeMap<usize, FaceTarget>,
    /// The new faces that are nowhere in `face_map`, neither a match nor a candidate.
    pub new_faces: Vec<usize>,
    /// The motion the parts were matched under; `None` (`null`) when none was found, and the
    /// faces were matched without one.
    pub alignment: Option<Alignment>,
}

/// What an old face is in the new part: in JSON a face, `null`, or a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum FaceTarget {
    /// The new face it was matched to, unchanged or changed.
    Face(usize),
    /// None: the face is gone.
    Gone,
    /// The new faces it could be, one or more: which one can't be told.
    Candidates(Vec<usize>),
}

/// A proper rigid motion (never a reflection), old part to new: `new = rotation × old +
/// translation`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Motion {
    /// The rotation's rows.
    pub rotation: [[f64; 3]; 3],
    /// Millimetres.
    pub translation: [f64; 3],
}

/// The motion taken, and the others that fit as well.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Alignment {
    /// `mm`, whatever units the files are in. Both frames are the parts' own, before any
    /// placement in an assembly.
    pub unit: &'static str,
    #[serde(flatten)]
    pub motion: Motion,
    /// quiddity found another motion that fits as well as the one taken, which is the one nearest
    /// the identity.
    pub one_of_several: bool,
    /// Those others, each a whole motion old to new like the one taken, not relative to it.
    pub alternatives: Vec<Motion>,
    /// More motions fit than `alternatives` lists, for certain: it was cut at
    /// [`qc::MAX_ALTERNATIVES`], or a turn is free. In the JSON only when true: without it the list
    /// can still lack some, as it holds those quiddity found.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub more_alternatives: bool,
    /// Both parts are bodies of revolution: any turn about this line of the new part fits as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<Axis>,
}

/// A line of the new part, millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Axis {
    pub point: [f64; 3],
    pub direction: [f64; 3],
}

impl Matching {
    pub(super) fn of(corr: &Correspondence) -> Matching {
        Matching {
            face_map: corr
                .faces
                .iter()
                .map(|e| {
                    let target = match (e.class, e.new) {
                        (Class::Ambiguous, _) => FaceTarget::Candidates(e.candidates.clone()),
                        (_, Some(face)) => FaceTarget::Face(face),
                        (_, None) => FaceTarget::Gone,
                    };
                    (e.old, target)
                })
                .collect(),
            new_faces: corr.new_faces.clone(),
            alignment: corr.alignment.found.then(|| Alignment::of(&corr.alignment)),
        }
    }
}

impl Alignment {
    fn of(a: &qc::Alignment) -> Alignment {
        let listed = a.alternative_motions.len();
        Alignment {
            unit: "mm",
            motion: Motion {
                rotation: a.rotation,
                translation: a.translation,
            },
            one_of_several: a.symmetric,
            alternatives: a
                .alternative_motions
                .iter()
                .map(|m| Motion {
                    rotation: m.r,
                    translation: m.t,
                })
                .collect(),
            more_alternatives: match a.fold {
                Some(turns) => listed + 1 < turns,
                None => {
                    a.axisymmetric || a.symmetric && (listed == 0 || listed >= qc::MAX_ALTERNATIVES)
                }
            },
            axis: a.axis.map(|[point, direction]| Axis { point, direction }),
        }
    }
}
