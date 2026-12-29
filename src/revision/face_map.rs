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
    /// Another motion fits as well as the one taken, which is the one nearest the identity.
    pub one_of_several: bool,
    /// The others, each a whole motion old to new like the one taken, not relative to it.
    pub alternatives: Vec<Motion>,
    /// Whether `alternatives` is known to hold every other motion that fits. False when it was cut
    /// at [`qc::MAX_ALTERNATIVES`], when a turn is free, and when faces of both parts changed, so
    /// that it can't be told.
    pub alternatives_complete: bool,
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
    pub(super) fn of(corr: &Correspondence, new: &qc::Fingerprints) -> Matching {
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
            alignment: corr.alignment.found.then(|| Alignment::of(corr, new)),
        }
    }
}

impl Alignment {
    fn of(corr: &Correspondence, new: &qc::Fingerprints) -> Alignment {
        let a = &corr.alignment;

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
            alternatives_complete: complete(corr, new),
            axis: a.axis.map(|[point, direction]| Axis { point, direction }),
        }
    }
}

/// Whether no motion but those listed can fit as well. quiddity does not say, so this is true only
/// where it can be told:
/// - every face of one of the two parts kept its surface. Otherwise other faces can agree on
///   another shift just as well (a plate made longer at either end), which quiddity does not list;
/// - with others listed, the turn is fixed, neither by repeats about an axis (`fold`, whose
///   end-for-end flips are not listed) nor left free, and the list was not cut;
/// - one motion after another gives a third of them, as a part's symmetries do: the search
///   samples a large part, and a list that lacks one fails this.
fn complete(corr: &Correspondence, new: &qc::Fingerprints) -> bool {
    let a = &corr.alignment;
    let kept: Vec<[f64; 3]> = corr
        .faces
        .iter()
        .filter(|e| e.class == Class::Carried || e.trimmed)
        .filter_map(|e| Some(new.faces.get(e.new?)?.axis.unwrap_or_default()))
        .collect();
    if kept.len() < corr.faces.len() && kept.len() < new.faces.len() {
        return false;
    }
    if !a.symmetric {
        return true;
    }
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    // Two directions (planes' normals, cylinders' axes) that are not parallel leave no turn free.
    let first = kept.iter().find(|d| dot(**d, **d) > 0.5);
    let turn_fixed = first.is_some_and(|f| {
        kept.iter()
            .any(|d| dot(*d, *d) > 0.5 && dot(*f, *d).abs() < 0.99)
    });
    let listed = &a.alternative_motions;
    if a.fold.is_some()
        || a.axisymmetric
        || !turn_fixed
        || !(1..qc::MAX_ALTERNATIVES).contains(&listed.len())
    {
        return false;
    }
    // Each motion after the one taken undone: the symmetries of the new part.
    let mut symmetries = vec![Motion {
        rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        translation: [0.0; 3],
    }];
    symmetries.extend(listed.iter().map(|m| {
        let rotation = [0, 1, 2].map(|i| [0, 1, 2].map(|j| dot(m.r[i], a.rotation[j])));
        Motion {
            rotation,
            translation: [0, 1, 2].map(|i| m.t[i] - dot(rotation[i], a.translation)),
        }
    }));
    symmetries.iter().all(|x| {
        symmetries.iter().all(|y| {
            let turned = y.rotation;
            let rotation = [0, 1, 2]
                .map(|i| [0, 1, 2].map(|j| (0..3).map(|k| x.rotation[i][k] * turned[k][j]).sum()));
            let translation =
                [0, 1, 2].map(|i| dot(x.rotation[i], y.translation) + x.translation[i]);
            symmetries.iter().any(|z| {
                (0..3).all(|i| {
                    (z.translation[i] - translation[i]).abs() < 0.01 * new.scale
                        && (0..3).all(|j| {
                            let got: f64 = rotation[i][j];
                            (z.rotation[i][j] - got).abs() < 0.01
                        })
                })
            })
        })
    })
}
