//! Revisions: what changed from one revision of a part's STEP file to the next, and how the
//! requirements each file's PMI states changed with it.
//!
//! quiddity's correspondence (`quiddity::correspondence::correspond`) aligns the two parts and
//! classifies each recognised feature and face as carried, adapted, ambiguous, orphaned or new.
//!
//! The requirements are read only from the PMI in the two files (ADR P11: the file's PMI is the
//! only copy), whoever wrote it. Stored decisions only inform the list of new gaps. Each old requirement is paired
//! with a new one through the face matching and its kind, by characteristic number where the new
//! file continues the old file's number history: a change of limits keeps its number and reads
//! `changed`; a different measurement is one removed and another added. A requirement the new
//! file states on a feature that moved or changed size is listed for a person to check.
//!
//! [`picture`] draws Before and After panels coloured by what changed.

use std::collections::{BTreeMap, BTreeSet};

use quiddity::correspondence::{self as qc, Class, Correspondence};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::api::{self, Result};
use crate::features::Feature;
use crate::part::LoadedPart;
use haecceity::Part;

pub mod assembly;
mod face_map;
mod pmi;
pub use face_map::{Alignment, Axis, FaceTarget, Matching, Motion};
pub(crate) use pmi::FaceChanged;

mod pmi_picture;
mod treatments;

/// What one old face is in the new part.
#[derive(Clone, Debug, PartialEq)]
enum Bind {
    To(usize),
    Orphaned,
    Ambiguous(Vec<usize>),
}

#[derive(Clone, Debug, Serialize)]
pub struct Revised {
    /// `ok`: no requirement needs checking and none was changed or removed (one added, or only
    /// numbered differently, is `ok`); `decide`: a requirement the new file states is on a feature
    /// that moved or changed size, rests on a face that moved, changed, is gone or can't be told
    /// (or a datum's face only trimmed), or a requirement of the old file is changed or removed.
    pub verdict: String,
    pub summary: String,
    /// The new file's requirements on a feature that moved or changed size, or resting on a face
    /// that changed (see [`Check::face`]), to be checked.
    pub check: Vec<Check>,
    pub features: Vec<FeatureChange>,
    /// Face-level changes no entry of `features` explains: each changed, removed, new or
    /// ambiguous face that none of the features' faces covers, with the geometry to see it by.
    pub other_faces: Vec<FaceChange>,
    /// How many faces the correspondence found unchanged (carried), whether or not a feature
    /// holds them.
    pub unchanged_faces: usize,
    /// Faces left out of `other_faces` as the context of a feature's change: a face that only
    /// changed area beside a face a feature holds, or a new or removed face all of whose
    /// neighbours a feature holds. Faces a feature holds are counted nowhere here: they are in
    /// `features`.
    pub context_faces: usize,
    /// The whole part's volume, area, box and face count, before and after.
    pub measures: Measures,
    /// Requirement changes on pmiScene identities, plus deprecated legacy comparisons.
    pub pmi: Pmi,
    /// Another rigid motion fits the old part onto the new one as well as the one taken (a
    /// symmetric part): the tie is broken by the file's frame, and the report says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_tie: Option<FrameTie>,
    /// The edges of either part that couldn't be read, a sentence for each part that has any:
    /// what is compared beside them can be wrong. The verdict does not count them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
    /// `face_map`, `new_faces` and `alignment`, only when asked for ([`DiffOptions::face_map`]).
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub matching: Option<Matching>,
    /// Information only: the features new in this revision (no counterpart in the old part) that
    /// have neither PMI nor a stored decision. It never changes the verdict or `check`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub new_unstated: Vec<Unstated>,
    /// Each new face's class (`changed` or `new`; faces carried unchanged are left out), and the
    /// old faces that are gone or moved, for [`picture`].
    #[serde(skip)]
    pub faces: BTreeMap<usize, &'static str>,
    #[serde(skip)]
    pub gone: Vec<usize>,
    #[serde(skip)]
    pub correspondence: Option<Correspondence>,
    /// Each old face that changed (#408), for `carry` to apply the same rules.
    #[serde(skip)]
    pub(crate) face_changes: BTreeMap<usize, FaceChanged>,
    /// The part did not move in its own frame: no move was found, or it is rounding, or the old
    /// part lies on itself after it (a screw turned about its axis).
    #[serde(skip)]
    pub still: bool,
    #[serde(skip)]
    pmi_before: Vec<pmi_picture::Graphic>,
    #[serde(skip)]
    pmi_graphics: Vec<pmi_picture::Graphic>,
    #[serde(skip)]
    check_lines: Vec<String>,
}

/// A symmetric part's tie, broken by the file's frame: the motion nearest the identity is taken
/// (none, when the part fits as it stands), though another fits as well.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FrameTie {
    /// The motion taken, in words; `None` when the parts were matched in the file's frame.
    pub motion: Option<String>,
    /// The other motion that fits as well, relative to the one taken (`a 180° turn about Z`),
    /// when it can be named.
    pub alternative: Option<String>,
    /// The report's sentence.
    pub note: String,
}

/// A feature new in this revision that the new file's PMI states nothing on (see
/// [`Revised::new_unstated`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Unstated {
    /// Its id on the new part, as in `features`.
    pub feature: String,
    /// The feature in words, as a drawing names it (`Ø8 × 4 through hole`).
    pub what: String,
}

/// One face's change that no feature of the report explains (see [`Revised::other_faces`]).
/// Positions are in the new part's frame: where an alignment of the parts was found, the old face
/// is moved by it first, so a part that moved as a whole does not read as every face offset.
/// Where none was found (a part with too few features to anchor it) the faces are compared in the
/// parts' own frames, class `moved`, and an offset then includes any rigid motion of the part.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FaceChange {
    /// `adapted` (the face is still there, changed), `moved` (the same face, found elsewhere:
    /// only where no alignment of the parts was found, so each is compared in its own frame),
    /// `orphaned` (gone), `ambiguous` (several new faces fit it equally) or `new`.
    pub class: String,
    /// The face's index on the old part, none for a new face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<usize>,
    /// The face's index on the new part, none for a removed or ambiguous face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<usize>,
    /// For an ambiguous face, the new faces that fit it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<usize>,
    /// `plane`, `cylinder`, `cone`, `torus` or `other`: the new face's, the old face's when it is
    /// gone.
    pub kind: String,
    /// The old kind, where the face became another kind of surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was_kind: Option<String>,
    /// The area before and after, mm², where the face is on both parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<[f64; 2]>,
    /// The area of a new or removed face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_area: Option<f64>,
    /// A plane's outward normal on the new part (the old part's for a removed one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<[f64; 3]>,
    /// A plane's signed move along its normal, mm: positive outward, away from the material.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    /// How far the plane's normal turned, degrees, when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tilt: Option<f64>,
    /// A cylinder's or torus's radius before and after, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<[f64; 2]>,
    /// The radius of a new or removed cylinder or torus, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_radius: Option<f64>,
    /// A surface of revolution's axis direction on the new part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    /// How far its axis moved sideways, mm, as the vector from the old axis to the new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis_move: Option<[f64; 3]>,
    /// The face's area centroid (the new one's; the old one's for a removed face).
    pub at: [f64; 3],
    /// The same surface in the same place, only its boundary changed (quiddity's
    /// `Entry::trimmed`).
    #[serde(skip)]
    trimmed: bool,
}

/// A requirement the new file states on a feature that moved or changed size, or on, measured
/// from or citing a datum on a face that changed: it still applies, but what was chosen for the
/// old geometry may not suit the new.
#[derive(Clone, Debug, Serialize)]
pub struct Check {
    /// The requirement's characteristic number in the new file, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// Its id, as in `pmi.items` and the new file's `pmiScene`.
    pub id: String,
    /// The requirement as the PMI list names it (`⌀6.6 H7`).
    pub requirement: String,
    /// The changed feature on the new part; empty where the requirement is listed for a face.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub feature: String,
    pub changes: BTreeMap<String, qc::Change>,
    /// The part's axis its feature lies along, as for [`FeatureChange::axis`].
    #[serde(skip)]
    pub axis: Option<usize>,
    /// The face that changed, where the requirement is listed for one rather than a feature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<pmi::FaceCheck>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FeatureChange {
    /// `adapted`, `ambiguous`, `orphaned`, `new`, or `replaced` (one feature in place of
    /// another, see [`FeatureChange::became`]), or `continued` (an existing chamfer
    /// carrying round new fillets; `candidates` includes its extension records).
    pub class: String,
    pub family: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<String, qc::Change>,
    /// The feature in words, as a drawing names it (`Ø5 × 30 through hole`): the old one's, or
    /// the new one's when it is new.
    pub what: String,
    /// For a feature `replaced` by another in its place (a pattern re-laid, a hole now
    /// counterbored): the new one in words.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub became: String,
    /// Where it is (the old one, or the new one when it is new), in the part's coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 3]>,
    /// Where it is, as a person finds it on the part.
    pub place: Place,
    /// The part's axis it lies along, if any: its move along it is its length changing.
    #[serde(skip)]
    pub axis: Option<usize>,
    /// For an ambiguous one: its candidates in the same place on the new part, so that alike
    /// features read as merged (`2× R3 fillets … are now one`), split or paired.
    #[serde(skip)]
    pub there: Vec<String>,
    /// Its faces on the new part (its candidates' when ambiguous) and on the old, for
    /// [`view`].
    #[serde(skip)]
    pub new_faces: Vec<usize>,
    #[serde(skip)]
    pub old_faces: Vec<usize>,
}

/// Where a feature is, in words a person can find it by: the side of the part it is on, what
/// it sits in, and how far it is from an axis or corner they can see.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Place {
    /// `on the −Y side, in the Ø70 boss around the Ø45 hole`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub on: String,
    /// `X +27, Z −10`: along the part's axes, from `from`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub offset: String,
    /// `its axis`, `the Ø45 hole's axis` or `the −X, −Y corner`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
}

/// The PMI in the two files.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Pmi {
    /// Requirement changes, using pmiScene identities, numbers and review statuses.
    pub items: Vec<PmiItemChange>,
    /// Exact comparison documents, included only with `DiffOptions::scenes`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenes: Option<PmiScenes>,
}

/// The compared documents, shaped as `pmiScene`, in each part's local frame.
#[derive(Clone, Debug, Serialize)]
pub struct PmiScenes {
    pub old: Value,
    pub new: Value,
}

/// Optional report payloads. Default JSON omits the scene documents.
#[derive(Clone, Copy, Debug, Default)]
pub struct DiffOptions {
    pub scenes: bool,
    /// Where every old face went and the motion taken ([`Revised::matching`]).
    pub face_map: bool,
}

/// Mesh face anchors, in the same form as scene links.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FaceAnchor {
    pub face: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PmiFaces {
    pub old: Vec<FaceAnchor>,
    pub new: Vec<FaceAnchor>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PmiItemChange {
    pub class: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    pub id: String,
    /// Present only for paired items whose old identity differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_id: Option<String>,
    pub faces: PmiFaces,
    pub kind: String,
    pub status: String,
    pub on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Beside a `retired` reason (a code), why the item comes from the plans' comparison:
    /// `carried requirement differs from the new file`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What a PMI item is on, in words: the smallest feature holding its faces, else its faces.
fn pmi_on(faces: &[usize], features: &[Feature]) -> String {
    if faces.is_empty() {
        return "the part".into();
    }
    features
        .iter()
        .filter(|f| !EVIDENCE.contains(&f.family.as_str()))
        .filter(|f| !f.faces.is_empty() && faces.iter().all(|i| f.faces.contains(i)))
        .min_by_key(|f| f.faces.len())
        .map(|f| describe(f).0)
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| {
            let list: Vec<String> = faces.iter().map(usize::to_string).collect();
            format!(
                "face{} {}",
                if faces.len() > 1 { "s" } else { "" },
                list.join(", ")
            )
        })
}

#[derive(Clone, Debug, Serialize)]
pub struct Measures {
    pub old: Size,
    pub new: Size,
}

/// A part's size: its solids' volume (mm³) and area (mm²), `None` where a face's mass can't be
/// computed, and the box around them (mm, in the part's own coordinates). A part of open sheets
/// has no volume, and its faces' area and box.
#[derive(Clone, Debug, Serialize)]
pub struct Size {
    pub volume: Option<f64>,
    pub area: Option<f64>,
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub faces: usize,
}

/// The whole part's measures. A part of open sheets has no solid and so no volume; its area is
/// its faces' and its box the whole part's.
fn size(part: &Part) -> Size {
    if part.solids.is_empty() {
        let areas: Option<Vec<f64>> = (0..part.faces.len())
            .map(|f| part.face_moments(f).map(|m| m.area))
            .collect();
        let b = part.bounds();
        let known = !part.faces.is_empty() && b.min.iter().chain(&b.max).all(|x| x.is_finite());
        let (min, max) = if known {
            (b.min, b.max)
        } else {
            ([0.0; 3], [0.0; 3])
        };
        return Size {
            volume: None,
            area: areas.map(|a| a.iter().sum()),
            min,
            max,
            faces: part.faces.len(),
        };
    }
    let solids = 0..part.solids.len();
    let mass: Option<Vec<(f64, f64)>> = solids.clone().map(|i| part.solid_mass(i)).collect();
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for i in solids {
        let b = part.solid_bounds(i);
        for k in 0..3 {
            min[k] = min[k].min(b.min[k]);
            max[k] = max[k].max(b.max[k]);
        }
    }
    if min.iter().any(|x| !x.is_finite()) {
        (min, max) = ([0.0; 3], [0.0; 3]);
    }
    Size {
        volume: mass.as_ref().map(|m| m.iter().map(|(v, _)| v).sum()),
        area: mass.as_ref().map(|m| m.iter().map(|(_, a)| a).sum()),
        min,
        max,
        faces: part.faces.len(),
    }
}

/// A value in a report: a string as it is, a number as a size, a point as coordinates.
fn fmt(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), num),
        other => xyz(other).map_or_else(|| other.to_string(), |p| point(&p)),
    }
}

/// A change in words, its move apart: `depth 10 → 12`.
fn sizes(c: &BTreeMap<String, qc::Change>) -> String {
    // A surface's control points are not a size a person reads.
    if c.keys().any(|k| k.contains("support.")) {
        return "reshaped".to_string();
    }
    c.iter()
        .filter(|(k, _)| k.as_str() != "position" && !CONTEXT.contains(&k.as_str()))
        .map(|(k, c)| {
            let k = k.strip_prefix("sizes.").unwrap_or(k).replace('_', " ");
            format!("{k} {} → {}", fmt(&c.old), fmt(&c.new))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// A move along the part's axes: `X −15`. Not along its own axis when its length changed
/// there: its middle moves as it grows.
fn moved(changes: &BTreeMap<String, qc::Change>, axis: Option<usize>) -> Option<String> {
    let lengthened = ["sizes.height", "sizes.depth"]
        .iter()
        .any(|k| changes.contains_key(*k));
    let c = changes.get("position")?;
    let (a, b) = (xyz(&c.old)?, xyz(&c.new)?);
    // The move a person sees: components a tenth of the largest or less are the feature
    // riding along a drafted or curved face.
    let largest = (0..3).map(|i| (b[i] - a[i]).abs()).fold(0.0, f64::max);
    let shift: Vec<String> = (0..3)
        .filter(|&i| (b[i] - a[i]).abs() >= 0.05 && (b[i] - a[i]).abs() > largest / 10.0)
        .filter(|&i| !(lengthened && axis == Some(i)))
        .map(|i| format!("{} {}", AXES[i], signed(b[i] - a[i])))
        .collect();
    (!shift.is_empty()).then(|| shift.join(", "))
}

/// Where several are, or nothing when there are too many to read.
fn places(at: &[Option<[f64; 3]>]) -> String {
    let points: Option<Vec<String>> = at.iter().map(|p| p.as_ref().map(point)).collect();
    match points {
        Some(p) if !p.is_empty() && p.len() <= 4 => {
            let (last, rest) = p.split_last().expect("not empty");
            if rest.is_empty() {
                format!(" at {last}")
            } else {
                format!(" at {} and {last}", rest.join(", "))
            }
        }
        _ => String::new(),
    }
}

/// A quantity with its thousands grouped, whole from 100 up: `438,357`, `5.01`.
fn amount(x: f64) -> String {
    if x.abs() < 100.0 {
        return num(x);
    }
    let digits = format!("{:.0}", x.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if x < 0.0 { format!("-{out}") } else { out }
}

/// Families that are facts about faces, not features a person answers for: they follow every
/// change to the faces around them.
const EVIDENCE: [&str; 4] = ["risers", "step_levels", "fillet_chains", "fillet_groups"];

/// Families that border the features a person names: they change as those do.
const ROUNDS: [&str; 5] = [
    "fillets",
    "blends",
    "chamfers",
    "freeform_surfaces",
    "cylindrical_profiles",
];

/// Whole-body contexts may co-own every face with an individual feature, or with
/// another classification. They must each keep their own fingerprint identity.
const BODY_CLASSIFICATIONS: [&str; 5] = [
    "plates",
    "polygonal_stock",
    "thin_wall_bodies",
    "sheet_metal_bodies",
    "turned_bodies",
];

/// The quiddity record of each feature: the one whose defining faces it shares most.
fn records(features: &[Feature], prints: &qc::Fingerprints) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for record in &prints.features {
        let best = features
            .iter()
            // #123: co-owning bodies keep their own identities. Preserve the shared
            // representative for a physical feature's dimensional and section views,
            // so fold() can keep one description with plain measurements.
            .filter(|f| {
                f.family == record.family
                    || (!BODY_CLASSIFICATIONS.contains(&f.family.as_str())
                        && !BODY_CLASSIFICATIONS.contains(&record.family.as_str()))
            })
            .filter(|f| !f.faces.is_empty())
            .map(|f| {
                (
                    f,
                    f.faces.iter().filter(|i| record.faces.contains(i)).count(),
                )
            })
            .filter(|(f, n)| *n > 0 && *n == f.faces.len().min(record.faces.len()))
            // The most faces shared, then same family, then the smallest feature: a hole, not its pattern.
            .max_by_key(|(f, n)| {
                (
                    *n,
                    f.family == record.family,
                    std::cmp::Reverse(f.faces.len()),
                )
            });
        if let Some((f, _)) = best {
            out.entry(record.id.clone()).or_insert_with(|| f.id.clone());
        }
    }
    out
}

/// A length as a drawing writes it: to two decimals, without trailing zeros.
fn num(x: f64) -> String {
    let s = format!("{:.2}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// A point to a tenth of a millimetre: `(57.7, -85, 10)`.
fn point(p: &[f64; 3]) -> String {
    let c = |x: f64| {
        let s = format!("{:.1}", x);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".to_string()
        } else {
            s.to_string()
        }
    };
    format!("({}, {}, {})", c(p[0]), c(p[1]), c(p[2]))
}

fn xyz(v: &Value) -> Option<[f64; 3]> {
    match v.as_array()?.as_slice() {
        [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

/// Alike changes to alike features, which read as one line of the report: what they share, the
/// changes and their indices.
type AlikeChanges<'a> = (
    (&'a str, &'a str, String, &'a str, &'a str, &'a str),
    Vec<&'a FeatureChange>,
    Vec<usize>,
);

/// *features* in the groups the report lists them in: `2× Ø5 × 30 through holes removed`.
fn alike_changes(features: &[FeatureChange]) -> Vec<AlikeChanges<'_>> {
    let mut groups: Vec<AlikeChanges> = Vec::new();
    for (i, f) in features.iter().enumerate() {
        let key = (
            f.class.as_str(),
            f.what.as_str(),
            sizes(&f.changes),
            f.place.on.as_str(),
            f.place.from.as_str(),
            f.became.as_str(),
        );
        match groups.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, fs, is)) => {
                fs.push(f);
                is.push(i);
            }
            None => groups.push((key, vec![f], vec![i])),
        }
    }
    groups
}

/// The new features ambiguous ones could be, in their place, each once.
fn there<'a>(fs: &[&'a FeatureChange]) -> BTreeSet<&'a str> {
    fs.iter()
        .flat_map(|f| f.there.iter().map(String::as_str))
        .collect()
}

/// What changed in the part, counted by family: `2 holes removed`, `1 boss changed`, `2 holes
/// became 1`. Everything the report lists under "What changed" is counted here, whatever its
/// class: this is empty only when that list is.
fn counted(features: &[FeatureChange]) -> Vec<String> {
    // Rounds and surfaces follow the features they border: counted together, after them.
    let follows = |family: &str| ROUNDS.contains(&family);
    let mut rounds = 0;
    let mut counts: Vec<((&str, &str), usize)> = Vec::new();
    // Features that don't pair one to one, by family and whether they became fewer or more.
    type Unpaired<'a> = ((&'a str, std::cmp::Ordering), usize, BTreeSet<&'a str>);
    let mut unpaired: Vec<Unpaired> = Vec::new();
    for ((class, ..), fs, _) in &alike_changes(features) {
        if *class == "ambiguous" {
            let there = there(fs);
            let way = match there.len() {
                0 => std::cmp::Ordering::Equal,
                now => now.cmp(&fs.len()),
            };
            // One line can hold several families, alike in words and place: its new features are
            // counted with the first.
            for (n, f) in fs.iter().enumerate() {
                let family = f.family.as_str();
                if follows(family) && way.is_ne() {
                    rounds += 1;
                    continue;
                }
                let key = (family, way);
                let there = there.iter().copied().filter(|_| n == 0);
                match unpaired.iter_mut().find(|(k, ..)| *k == key) {
                    Some((_, was, now)) => {
                        *was += 1;
                        now.extend(there);
                    }
                    None => unpaired.push((key, 1, there.collect())),
                }
            }
            continue;
        }
        for f in fs {
            if follows(&f.family) {
                rounds += 1;
                continue;
            }
            let done = match *class {
                "orphaned" => "removed",
                "new" => "added",
                "adapted"
                    if f.changes
                        .keys()
                        .all(|k| k == "position" || k == "adjacency") =>
                {
                    "moved"
                }
                _ => "changed",
            };
            let key = (f.family.as_str(), done);
            match counts.iter_mut().find(|(k, _)| *k == key) {
                Some((_, n)) => *n += 1,
                None => counts.push((key, 1)),
            }
        }
    }
    let mut part: Vec<String> = counts
        .iter()
        .map(|((family, done), n)| format!("{} {done}", plural_of(*n, &singular(family))))
        .collect();
    for ((family, way), was, now) in &unpaired {
        let features = plural_of(*was, &singular(family));
        part.push(if way.is_eq() || now.is_empty() || now.len() == *was {
            format!("{features} can't be matched one to one")
        } else {
            format!("{features} became {}", now.len())
        });
    }
    if rounds > 0 {
        let rounds = if rounds == 1 {
            "1 round or surface".to_string()
        } else {
            format!("{rounds} rounds and surfaces")
        };
        part.push(if part.is_empty() {
            format!("{rounds} changed")
        } else {
            format!("{rounds} with them")
        });
    }
    part
}

/// The changes to faces no feature explains, counted: `1 other face moved`, `2 other faces
/// removed`, or `1 face moved` as *name* has it. A face only trimmed or extended by its
/// neighbours' changes is left out, unless *all* asks for those where there is no other: the
/// summary then has nothing else to say.
fn counted_faces(faces: &[FaceChange], name: &str, all: bool) -> Vec<String> {
    let counts = |trimmed: bool| {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for c in faces.iter().filter(|c| c.trimmed == trimmed) {
            let done = match c.class.as_str() {
                "orphaned" => "removed",
                "new" => "added",
                "ambiguous" => "can't be told",
                "moved" => "moved",
                _ if c.offset.is_some_and(|d| d.abs() >= 0.005)
                    || c.tilt.is_some()
                    || c.axis_move
                        .is_some_and(|m| m.iter().any(|x| x.abs() >= 0.005)) =>
                {
                    "moved"
                }
                _ => "changed",
            };
            match counts.iter_mut().find(|(d, _)| *d == done) {
                Some((_, n)) => *n += 1,
                None => counts.push((done, 1)),
            }
        }
        counts
    };
    let mut said = counts(false);
    if said.is_empty() && all {
        said = counts(true);
    }
    // What they are is said once: `1 other face removed, 2 added`.
    said.into_iter()
        .enumerate()
        .map(|(i, (done, n))| {
            let many = if i == 0 {
                plural_of(n, name)
            } else {
                n.to_string()
            };
            match done {
                "can't be told" => format!("{many} can't be matched one to one"),
                _ => format!("{many} {done}"),
            }
        })
        .collect()
}

/// Whether the listed faces only divide the same surfaces otherwise: every one is a plane that
/// was removed or added, and on each plane as much area went as came, about the same middle. The
/// part's volume, area and box must be the same too.
fn only_divided(faces: &[FaceChange], measures: &Measures) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.005;
    let (o, n) = (&measures.old, &measures.new);
    let same = |a: Option<f64>, b: Option<f64>| a.zip(b).is_some_and(|(a, b)| near(a, b));
    if !same(o.volume, n.volume)
        || !same(o.area, n.area)
        || !(0..3).all(|k| near(o.max[k] - o.min[k], n.max[k] - n.min[k]))
    {
        return false;
    }
    // Per plane (its normal and offset): the area that came less the area that went, and the
    // same of its first moment.
    let mut planes: Vec<([f64; 3], f64, f64, [f64; 3])> = Vec::new();
    for c in faces.iter().filter(|c| !c.trimmed) {
        let sign = match c.class.as_str() {
            "new" => 1.0,
            "orphaned" => -1.0,
            _ => return false,
        };
        let (Some(normal), Some(area)) = (c.normal, c.only_area) else {
            return false;
        };
        let offset: f64 = (0..3).map(|k| normal[k] * c.at[k]).sum();
        let moment = c.at.map(|x| sign * area * x);
        match planes.iter_mut().find(|(m, d, ..)| {
            (0..3).all(|k| (m[k] - normal[k]).abs() < 1e-5) && (d - offset).abs() < 0.001
        }) {
            Some((_, _, a, first)) => {
                *a += sign * area;
                for k in 0..3 {
                    first[k] += moment[k];
                }
            }
            None => planes.push((normal, offset, sign * area, moment)),
        }
    }
    let size = (0..3).map(|k| o.max[k] - o.min[k]).fold(0.0, f64::max);
    !planes.is_empty()
        && planes.iter().all(|(_, _, area, moment)| {
            area.abs() < 0.005 && moment.iter().all(|m| m.abs() < 0.005 * size.max(1.0))
        })
}

/// Whether the two parts are one geometry, and if so whether the whole part moved: the same to the
/// last bit, or found so by quiddity. Its finding is not enough where it compares too little: a
/// free-form face, which it compares by area to 1e-3, middle and mean direction, so that a ripple
/// can leave those the same (pzfreo/quiddity#1000); a face of no solid, whose free edges nothing
/// compares; or something unread or unmeasured.
fn same_geometry(corr: &Correspondence, parts: [&LoadedPart; 2]) -> Option<bool> {
    use haecceity::geom::Surface;
    let [old, new] = parts;
    if old.part.same_brep(&new.part) {
        return Some(false);
    }
    let same = matches!(
        corr.verdict,
        qc::Verdict::Unchanged | qc::Verdict::Symmetric
    ) && corr.alignment.found
        && parts.iter().all(|p| {
            !p.part.solids.is_empty()
                && crate::features::unread_notes(p).is_empty()
                && crate::features::unmeasured_faces(p).is_empty()
                && p.part.faces.iter().all(|f| {
                    f.solid.is_some()
                        && matches!(
                            f.surface,
                            Surface::Plane { .. }
                                | Surface::Cylinder { .. }
                                | Surface::Cone { .. }
                                | Surface::Sphere { .. }
                                | Surface::Torus { .. }
                        )
                })
        });
    // A symmetric part saved turned fills the same space: quiddity says it lies on itself, and
    // has not moved. Any other motion counts, also one too small for the report to give in words.
    same.then_some(corr.self_fit != Some(true))
}

/// The part's sizes along the axes that changed, as the report's table has them: `Z +0.65`.
fn grown(old: &Size, new: &Size) -> Vec<String> {
    (0..3)
        .filter_map(|k| {
            let d = (new.max[k] - new.min[k]) - (old.max[k] - old.min[k]);
            (d.abs() >= 0.005)
                .then(|| format!("{} {}{}", AXES[k], if d > 0.0 { "+" } else { "" }, num(d)))
        })
        .collect()
}

/// Whether an alignment turns the part, however little: its box then says nothing of its shape.
fn turned_at_all(a: &qc::Alignment) -> bool {
    a.found
        && (0..3)
            .any(|i| (0..3).any(|j| (a.rotation[i][j] - f64::from(u8::from(i == j))).abs() > 1e-5))
}

/// The first of the whole part's measures that changed, by the report's table: its box (not that
/// of a part that was turned), volume or area. For when nothing else is found to have changed.
fn measure_changed(m: &Measures, turned: bool) -> Option<String> {
    let grown = grown(&m.old, &m.new);
    if !turned && !grown.is_empty() {
        return Some(format!("the bounding box did ({} mm)", grown.join(", ")));
    }
    let by = |old: Option<f64>, new: Option<f64>| {
        let d = new? - old?;
        (d.abs() >= 0.005).then(|| format!("{}{}", if d > 0.0 { "+" } else { "" }, amount(d)))
    };
    if let Some(d) = by(m.old.volume, m.new.volume) {
        return Some(format!("the volume did ({d} mm³)"));
    }
    by(m.old.area, m.new.area).map(|d| format!("the surface area did ({d} mm²)"))
}

/// A count of a thing: `1 answer`, `3 answers`.
fn plural_of(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {}", several(one))
    }
}

/// One of a family, in words: `holes` → `hole`, `hole_patterns` → `hole pattern`,
/// `thin_wall_bodies` → `thin wall body`.
fn singular(family: &str) -> String {
    let one = if let Some(stem) = family.strip_suffix("ies") {
        format!("{stem}y")
    } else if family.ends_with("sses") {
        family[..family.len() - 2].to_string()
    } else {
        family.strip_suffix('s').unwrap_or(family).to_string()
    };
    one.replace('_', " ")
}

/// Several of a thing in words: `hole` → `holes`, `boss` → `bosses`.
fn several(one: &str) -> String {
    if let Some(rest) = one.strip_prefix("face groove ") {
        return format!("face grooves {rest}");
    }
    if let Some(rest) = one.strip_prefix("pattern of ") {
        return format!("patterns of {rest}");
    }
    if let Some((noun, finish)) = one.split_once(", ") {
        return format!("{}, {finish}", several(noun));
    }
    if let Some(stem) = one.strip_suffix("body") {
        return format!("{stem}bodies");
    }
    if one.ends_with('s') {
        format!("{one}es")
    } else {
        format!("{one}s")
    }
}

const AXES: [&str; 3] = ["X", "Y", "Z"];

/// A signed length to a tenth: `+27`, `−10`.
fn signed(x: f64) -> String {
    let s = num((x * 10.0).round() / 10.0);
    match s.strip_prefix('-') {
        Some(rest) => format!("−{rest}"),
        None => format!("+{s}"),
    }
}

/// Where a feature's record puts it: its location, point, centre or its first hole's.
fn position(r: &Map<String, Value>) -> Option<[f64; 3]> {
    r.get("location")
        .or_else(|| r.get("at"))
        .or_else(|| r.get("center"))
        .or_else(|| r.get("axis_point"))
        .or_else(|| r.get("path").and_then(|p| p.get("center")))
        .and_then(xyz)
        .or_else(|| {
            r.get("holes")
                .and_then(|h| h.get(0))
                .and_then(|h| h.get("location"))
                .and_then(xyz)
        })
}

/// Where a feature sits on its part, from quiddity's placement of its record
/// (`quiddity::placement`), the records it names read as specify-pmi's feature IDs.
#[derive(Clone, Debug, Default)]
struct Placed {
    /// The part axis its axis runs along.
    part_axis: Option<usize>,
    /// The ways along that axis, out of the part, it reaches the part's extreme.
    opens_on: Vec<[f64; 3]>,
    through: bool,
    /// The bosses it lies in, smallest first.
    hosts: Vec<String>,
    /// The features on its axis line.
    coaxial_with: Vec<String>,
    /// For a round: the bosses it rounds, smallest first.
    rounds: Vec<String>,
}

/// Each feature's place (see [`Placed`]): the placement of the record that maps to it (of
/// its own family when several do; *records* maps record IDs to feature IDs).
fn placed(
    part: &Part,
    recognition: &qc::Recognition,
    features: &[Feature],
    records: &BTreeMap<String, String>,
) -> BTreeMap<String, Placed> {
    let ids = |rs: &[String]| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in rs.iter().filter_map(|r| records.get(r)) {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        out
    };
    let mut out: BTreeMap<String, (bool, Placed)> = BTreeMap::new();
    for p in quiddity::placement::placements(part, recognition) {
        let Some(id) = records.get(&p.record) else {
            continue;
        };
        let own = features
            .iter()
            .find(|f| &f.id == id)
            .is_some_and(|f| p.record.split('/').next() == Some(f.family.as_str()));
        if out.get(id).is_some_and(|(was_own, _)| *was_own || !own) {
            continue;
        }
        out.insert(
            id.clone(),
            (
                own,
                Placed {
                    part_axis: p.part_axis,
                    opens_on: p.opens_on.clone(),
                    through: p.through,
                    hosts: ids(&p.hosts),
                    coaxial_with: ids(&p.coaxial_with),
                    rounds: ids(&p.rounds),
                },
            ),
        );
    }
    out.into_iter().map(|(id, (_, p))| (id, p)).collect()
}

/// The place of an axial feature (its record states an axis direction, or a pattern's first
/// hole's does): its own, or a pattern's first member's.
fn place_of<'a>(f: &Feature, placed: &'a BTreeMap<String, Placed>) -> Option<&'a Placed> {
    let first = f
        .record
        .get("holes")
        .and_then(|h| h.get(0))
        .and_then(Value::as_object);
    let axial = f
        .record
        .get("axis")
        .or_else(|| first.and_then(|h| h.get("axis")))
        .and_then(xyz)
        .is_some();
    if !axial {
        return None;
    }
    placed
        .get(&f.id)
        .filter(|p| p.part_axis.is_some())
        .or_else(|| f.members.first().and_then(|m| placed.get(m)))
        .filter(|p| p.part_axis.is_some())
}

/// The part axis an axial feature runs along: quiddity's placement `part_axis` (see
/// [`place_of`]), for a notch or channel without a cylinder too.
fn axis_of(f: &Feature, placed: &BTreeMap<String, Placed>) -> Option<usize> {
    place_of(f, placed).and_then(|p| p.part_axis)
}

/// A feature's diameter as its record states it (a pattern's: its first hole's).
fn diameter(r: &Map<String, Value>) -> f64 {
    r.get("holes")
        .and_then(|h| h.get(0))
        .and_then(|h| h.get("diameter"))
        .and_then(Value::as_f64)
        .or_else(|| r.get("diameter").and_then(Value::as_f64))
        .unwrap_or(0.0)
}

fn locate(f: &Feature, all: &[Feature], size: &Size, placed: &BTreeMap<String, Placed>) -> Place {
    let find = |id: &String| all.iter().find(|g| &g.id == id);
    // A round: the smallest boss whose edge it rounds.
    if matches!(f.family.as_str(), "fillets" | "blends") {
        return match placed
            .get(&f.id)
            .and_then(|p| p.rounds.first())
            .and_then(find)
        {
            Some(boss) => Place {
                on: format!("round the Ø{} boss", num(diameter(&boss.record))),
                ..Place::default()
            },
            None => Place::default(),
        };
    }
    let (Some(p), Some(k)) = (position(&f.record), axis_of(f, placed)) else {
        return Place::default();
    };
    let unplaced = Placed::default();
    let at = place_of(f, placed).unwrap_or(&unplaced);
    let d = diameter(&f.record);
    // Its side of the part: the ends of the part's box it reaches, or a boss's way out.
    let sign = |way: [f64; 3]| if way[k] > 0.0 { "+" } else { "−" };
    let side = if f.family == "bosses" {
        f.record
            .get("axis")
            .and_then(xyz)
            .map(|a| format!("on the {}{} side", sign(a), AXES[k]))
    } else if at.through {
        Some(format!("through the part along {}", AXES[k]))
    } else {
        at.opens_on
            .first()
            .map(|&way| format!("on the {}{} side", sign(way), AXES[k]))
    };
    let mut on = side.unwrap_or_default();
    // How far another feature's axis is from this one's, square to it.
    let across = |q: [f64; 3]| {
        (0..3)
            .filter(|&i| i != k)
            .map(|i| (q[i] - p[i]).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    // Parallel features: their axis's distance from this one's.
    let parallel = |family: &'static str| {
        all.iter()
            .filter(move |g| g.family == family && g.id != f.id)
            .filter_map(move |g| {
                let q = position(&g.record)?;
                (axis_of(g, placed) == Some(k)).then(|| (q, diameter(&g.record), across(q)))
            })
    };
    let offset = |from: [f64; 3], sign: bool| {
        (0..3)
            .filter(|&i| i != k && (p[i] - from[i]).abs() >= 0.05)
            .map(|i| {
                let d = p[i] - from[i];
                let d = if sign {
                    signed(d)
                } else {
                    num((d * 10.0).round() / 10.0)
                };
                format!("{} {d}", AXES[i])
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let join = |on: &mut String, text: String| {
        if !on.is_empty() {
            on.push_str(", ");
        }
        on.push_str(&text);
    };
    // The smallest boss it sits in, and the bore through that boss.
    if let Some(boss) = at.hosts.first().and_then(find)
        && let Some(q) = position(&boss.record)
    {
        let db = diameter(&boss.record);
        let bore = placed
            .get(&boss.id)
            .into_iter()
            .flat_map(|b| &b.coaxial_with)
            .filter_map(find)
            .filter(|h| h.family == "holes")
            .map(|h| diameter(&h.record))
            .filter(|dh| *dh < db && *dh > d)
            .max_by(f64::total_cmp);
        join(
            &mut on,
            match bore {
                Some(dh) => format!("in the Ø{} boss around the Ø{} hole", num(db), num(dh)),
                None => format!("in the Ø{} boss", num(db)),
            },
        );
        // On the boss's axis: quiddity's placement says so.
        if at.coaxial_with.contains(&boss.id) {
            return Place {
                on,
                ..Place::default()
            };
        }
        return Place {
            on,
            offset: offset(q, true),
            from: "its axis".into(),
        };
    }
    // Else a larger hole it sits near.
    if let Some((q, dh, _)) = parallel("holes")
        .filter(|(_, dh, r)| *dh >= 2.0 * d && *r < *dh)
        .min_by(|a, b| a.2.total_cmp(&b.2))
    {
        return Place {
            on,
            offset: offset(q, true),
            from: format!("the Ø{} hole's axis", num(dh)),
        };
    }
    // Else the corner of the part's box.
    let corner = (0..3)
        .filter(|&i| i != k)
        .map(|i| format!("−{}", AXES[i]))
        .collect::<Vec<_>>()
        .join(", ");
    Place {
        on,
        offset: offset(size.min, false),
        from: format!("the {corner} corner"),
    }
}

/// A feature in words, as a drawing names it (`Ø5 × 30 through hole`), and where it is.
/// Keys of a feature's changes that are its surroundings, not the feature: what it borders.
const CONTEXT: [&str; 2] = ["adjacency", "neighbourhood"];

/// The pairs of features (by specify-pmi's IDs) that describe one feature twice: quiddity's
/// pocket and section-recess twins (`Fingerprints::twins`), through the records' features.
fn twins(prints: &qc::Fingerprints, records: &BTreeMap<String, String>) -> BTreeSet<[String; 2]> {
    prints
        .twins()
        .into_iter()
        .filter_map(|[a, b]| Some([records.get(&a)?.clone(), records.get(&b)?.clone()]))
        .collect()
}

/// The changes read as a person would say them, not as features were paired:
///
/// - one line for a feature recognised twice (the same faces, as two records: a pocket by its
///   depth and by its section), the record whose sizes read as words kept;
/// - a pattern laid out again (another count, circle or spacing) as one pattern become
///   another, its holes' own pairings folded into it;
/// - a hole that became another kind of hole in its place (counterbored, blind) as that.
///
/// Which records are twins (*twins*, old and new) and which new hole or pattern is in an old
/// one's place (*replacements*, old ID to new) are quiddity's findings; this only words them.
fn fold(
    changes: &mut Vec<FeatureChange>,
    old: &[Feature],
    new: &[Feature],
    twins: [&BTreeSet<[String; 2]>; 2],
    replacements: &BTreeMap<String, String>,
) {
    let find = |fs: &'_ [Feature], id: &str| fs.iter().find(|f| f.id == id).cloned();

    // The same faces recognised twice: the record with plain sizes, not a section's sides.
    let plain = |c: &FeatureChange| {
        c.changes
            .keys()
            .filter(|k| k.matches('.').count() > 1)
            .count()
    };
    let mut kept: Vec<FeatureChange> = Vec::new();
    for c in changes.drain(..) {
        match kept.iter_mut().find(|k| {
            let twinned = |a: &Option<String>,
                           b: &Option<String>,
                           pairs: &BTreeSet<[String; 2]>| {
                match (a, b) {
                    (Some(a), Some(b)) => {
                        pairs.contains(&[a.clone(), b.clone()])
                            || pairs.contains(&[b.clone(), a.clone()])
                    }
                    _ => false,
                }
            };
            k.class == c.class
                && k.old.is_some()
                && ((k.family == c.family && k.old == c.old && k.new == c.new)
                    || (twinned(&k.old, &c.old, twins[0]) && twinned(&k.new, &c.new, twins[1])))
        }) {
            Some(k) => {
                // Keep the section wording used by the old shared representative,
                // with the plain measurements and the full pocket support link.
                let wording = (k.family != c.family).then(|| {
                    if c.family == "section_recesses" {
                        c.what.clone()
                    } else {
                        k.what.clone()
                    }
                });
                if plain(&c) < plain(k) {
                    *k = c;
                }
                if let Some(wording) = wording {
                    k.what = wording;
                }
            }
            None => kept.push(c),
        }
    }
    *changes = kept;

    // A pattern laid out again: the old one gone or unpaired, a new one in its place.
    let mut folded_old: BTreeSet<String> = BTreeSet::new();
    let mut folded_new: BTreeSet<String> = BTreeSet::new();
    for c in changes.iter_mut() {
        if c.family != "hole_patterns" || !matches!(c.class.as_str(), "orphaned" | "ambiguous") {
            continue;
        }
        let Some(was) = c.old.as_deref().and_then(|id| find(old, id)) else {
            continue;
        };
        let Some(now) = replacements
            .get(&was.id)
            .and_then(|id| find(new, id))
            .filter(|f| f.family == "hole_patterns")
        else {
            continue;
        };
        folded_old.extend(was.members.iter().cloned());
        folded_new.extend(now.members.iter().cloned());
        folded_new.insert(now.id.clone());
        let (became, _) = describe(&now);
        c.class = "replaced".into();
        c.new = Some(now.id.clone());
        c.candidates.clear();
        c.became = became;
    }
    changes.retain(|c| {
        let member_old =
            c.family == "holes" && c.old.as_ref().is_some_and(|id| folded_old.contains(id));
        let member_new =
            c.class != "replaced" && c.new.as_ref().is_some_and(|id| folded_new.contains(id));
        let ambiguous_member = c.family == "holes"
            && c.class == "ambiguous"
            && c.candidates.iter().all(|id| folded_new.contains(id));
        !(member_old || member_new || ambiguous_member)
    });

    // A hole that became another kind of hole in its place.
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    for i in 0..changes.len() {
        if changes[i].family != "holes" || changes[i].class != "orphaned" {
            continue;
        }
        let Some(now) = changes[i].old.as_ref().and_then(|id| replacements.get(id)) else {
            continue;
        };
        let Some(j) = (0..changes.len()).find(|&j| {
            !taken.contains(&j)
                && changes[j].class == "new"
                && changes[j].family == "holes"
                && changes[j].new.as_ref() == Some(now)
        }) else {
            continue;
        };
        taken.insert(j);
        let (became, id) = (changes[j].what.clone(), changes[j].new.clone());
        let c = &mut changes[i];
        c.class = "replaced".into();
        c.new = id;
        c.became = became;
    }
    let mut index = 0;
    changes.retain(|_| {
        let keep = !taken.contains(&index);
        index += 1;
        keep
    });

    // A pattern whose holes changed kind "moves" only as its holes' faces do: that is theirs.
    let replaced: BTreeSet<&str> = changes
        .iter()
        .filter(|c| c.class == "replaced" && c.family == "holes")
        .filter_map(|c| c.old.as_deref())
        .collect();
    let knock_on: Vec<bool> = changes
        .iter()
        .map(|c| {
            c.family == "hole_patterns"
                && c.class == "adapted"
                && sizes(&c.changes).is_empty()
                && c.old
                    .as_deref()
                    .and_then(|id| find(old, id))
                    .is_some_and(|p| p.members.iter().any(|m| replaced.contains(m.as_str())))
        })
        .collect();
    let mut index = 0;
    changes.retain(|_| {
        let keep = !knock_on[index];
        index += 1;
        keep
    });
}

/// A chamfer that now runs round new fillets is one change, its old chamfer continued, not its
/// extra faces as new chamfers. Which old chamfers carry on, and which new chamfers continue
/// them, is quiddity's (`Correspondence::continuations`), by specify-pmi's IDs here (*records*:
/// old and new, record ID to feature ID).
fn continue_chamfers(
    changes: &mut Vec<FeatureChange>,
    corr: &Correspondence,
    records: [&BTreeMap<String, String>; 2],
) {
    let mut continued = Vec::new();
    let mut absorbed = BTreeSet::new();
    for c in &corr.continuations {
        let (Some(was), Some(anchor)) = (records[0].get(&c.old), records[1].get(&c.anchor)) else {
            continue;
        };
        // Never turn a resized, removed or ambiguously matched bevel into a continuation.
        if changes.iter().any(|x| x.old.as_ref() == Some(was)) {
            continue;
        }
        let extensions: Vec<String> = c
            .extensions
            .iter()
            .filter_map(|id| records[1].get(id))
            .filter(|id| {
                changes
                    .iter()
                    .any(|x| x.class == "new" && x.new.as_ref() == Some(*id))
            })
            .cloned()
            .collect();
        if extensions.is_empty() {
            continue;
        }
        let candidates: Vec<_> = std::iter::once(anchor.clone())
            .chain(extensions.iter().cloned())
            .collect();
        absorbed.extend(extensions);
        continued.push(FeatureChange {
            class: "continued".into(),
            family: "chamfers".into(),
            old: Some(was.clone()),
            new: Some(anchor.clone()),
            candidates,
            changes: BTreeMap::new(),
            what: "chamfer".into(),
            became: String::new(),
            at: None,
            place: Place::default(),
            axis: None,
            there: Vec::new(),
            new_faces: Vec::new(),
            old_faces: Vec::new(),
        });
    }
    changes
        .retain(|c| !(c.class == "new" && c.new.as_ref().is_some_and(|id| absorbed.contains(id))));
    changes.extend(continued);
}

fn describe(f: &Feature) -> (String, Option<[f64; 3]>) {
    let r = &f.record;
    let n = |k: &str| r.get(k).and_then(Value::as_f64);
    let at = position(r);
    let hole = |h: &Map<String, Value>| {
        let n = |k: &str| h.get(k).and_then(Value::as_f64);
        let mut finishes = Vec::new();
        let mut step = |v: &Value, word: &str| {
            if let (Some(d), Some(depth)) = (v["diameter"].as_f64(), v["depth"].as_f64()) {
                finishes.push(format!("{word} Ø{} × {} deep", num(d), num(depth)));
            }
        };
        for (key, word) in [("cbore", "counterbored"), ("spotface", "spotfaced")] {
            if let Some(v) = h.get(key) {
                step(v, word);
            }
        }
        if let Some(steps) = h.get("outer_steps").and_then(Value::as_array) {
            for v in steps {
                step(v, "counterbored");
            }
        }
        if let Some(v) = h.get("csink").filter(|v| !v.is_null()) {
            let mut finish = "countersunk".to_string();
            if let Some(d) = v["major_diameter"].as_f64() {
                finish += &format!(" Ø{}", num(d));
            }
            if let Some(angle) = v["included_angle"].as_f64() {
                finish += &format!(" × {}°", num(angle));
            }
            if let Some(depth) = v["depth"].as_f64() {
                finish += &format!(", {} deep", num(depth));
            }
            finishes.push(finish);
        }
        let d = n("diameter").map(|d| format!("Ø{}", num(d)));
        // A finished through hole's bore depth excludes the mouth enlargement: call it
        // through and give each enlargement's own depth, rather than imply a shorter hole.
        let depth = n("depth").filter(|_| finishes.is_empty() || h["bottom"] != "through");
        let size = match (d, depth) {
            (Some(d), Some(depth)) => format!("{d} × {} ", num(depth)),
            (Some(d), None) => format!("{d} "),
            _ => String::new(),
        };
        let kind = match h.get("bottom").and_then(Value::as_str) {
            Some("through") => "through hole",
            Some(_) => "blind hole",
            None => "hole",
        };
        let finish = if finishes.is_empty() {
            String::new()
        } else {
            format!(", {}", finishes.join(", "))
        };
        format!("{size}{kind}{finish}")
    };
    let what = if let Some(description) = f.description() {
        description
    } else {
        match f.family.as_str() {
            "holes" => hole(r),
            "hole_patterns" => {
                let holes = r.get("holes").and_then(Value::as_array);
                let count = holes.map_or(0, Vec::len);
                let first = holes.and_then(|h| h.first()).and_then(Value::as_object);
                let each = first.map_or_else(|| "holes".to_string(), |h| several(&hole(h)));
                match n("diameter").filter(|_| f.id.contains("bolt_circle")) {
                    Some(d) => format!("pattern of {count} × {each} on a Ø{} circle", num(d)),
                    None => format!("pattern of {count} × {each}"),
                }
            }
            "bosses" => match (n("diameter"), n("height")) {
                (Some(d), Some(h)) => format!("Ø{} × {} boss", num(d), num(h)),
                _ => "boss".into(),
            },
            "fillets" | "blends" => match n("radius") {
                Some(radius) => format!("R{} {}", num(radius), singular(&f.family)),
                None => singular(&f.family),
            },
            "chamfers" => match (n("leg1"), n("leg2"), n("angle")) {
                (Some(a), Some(b), Some(angle)) if (a - b).abs() < 0.01 => {
                    format!("{} × {}° chamfer", num(a), num(angle))
                }
                (Some(a), Some(b), Some(angle)) => {
                    format!("{} × {} × {}° chamfer", num(a), num(b), num(angle))
                }
                _ => "chamfer".into(),
            },
            "slots" => match (n("length"), n("width"), n("d_lo"), n("d_hi")) {
                (Some(l), Some(w), Some(lo), Some(hi)) => {
                    format!("{} × {} × {} slot", num(l), num(w), num(hi - lo))
                }
                (Some(l), Some(w), ..) => format!("{} × {} slot", num(l), num(w)),
                _ => "slot".into(),
            },
            "plates" => match (n("lo"), n("hi")) {
                (Some(lo), Some(hi)) => format!("{} thick plate", num(hi - lo)),
                _ => "plate".into(),
            },
            other => singular(other),
        }
    };
    (what, at)
}

/// What `specify-pmi diff OLD NEW [--part K]` compares, with the parts it loaded (for its
/// picture): one part of each file, or, with no part chosen and a file of several parts (or of a
/// part placed other than once), the two assemblies part by part. The command line's `diff`,
/// MCP's `diff` and `open` and the page's diff session all compare through [`compare`], so they
/// cannot disagree.
pub enum Comparison {
    Part {
        before: Box<LoadedPart>,
        after: Box<LoadedPart>,
        revised: Box<Revised>,
    },
    Assembly {
        before: Vec<LoadedPart>,
        after: Vec<LoadedPart>,
        compared: assembly::Assembly,
    },
}

impl Comparison {
    pub fn verdict(&self) -> &str {
        match self {
            Comparison::Part { revised, .. } => &revised.verdict,
            Comparison::Assembly { compared, .. } => &compared.verdict,
        }
    }

    pub fn summary(&self) -> &str {
        match self {
            Comparison::Part { revised, .. } => &revised.summary,
            Comparison::Assembly { compared, .. } => &compared.summary,
        }
    }

    /// `diff`'s `report.json`.
    pub fn report(&self) -> Value {
        match self {
            Comparison::Part { revised, .. } => serde_json::to_value(revised),
            Comparison::Assembly { compared, .. } => serde_json::to_value(compared),
        }
        .expect("a revision report serialises")
    }

    /// What a viewer needs to show the comparison without comparing again, as WASM `diff()`
    /// returns it: [`part_diff`] or [`assembly_diff`], the Markdown headed `title`.
    pub fn diff_json(&self, title: &str) -> Value {
        match self {
            Comparison::Part {
                before,
                after,
                revised,
            } => part_diff(before, after, revised, title),
            Comparison::Assembly {
                before,
                after,
                compared,
            } => assembly_diff(before, after, compared, title),
        }
    }
}

/// Two revisions of a part compared, for a viewer: `{report, markdown, view}`, the report as
/// `report.json` holds it, as Markdown headed `title` (with no picture), and what a viewer
/// needs to draw the change ([`view`]). WASM `diff()` and the page's `GET diff` give it.
pub fn part_diff(before: &LoadedPart, after: &LoadedPart, revised: &Revised, title: &str) -> Value {
    serde_json::json!({
        "report": serde_json::to_value(revised).expect("a revision report serialises"),
        "markdown": revised.markdown(title, None),
        "view": view(before, after, revised),
    })
}

/// Two revisions of an assembly compared part by part, for a viewer: `{report, markdown,
/// parts}`, the assembly's report and Markdown, and each part's `{name, status, old, new}`
/// with its `report` when it is in both files, and its `markdown` (headed `#### name`) and
/// `view` when it changed, shaped as [`part_diff`]'s.
pub fn assembly_diff(
    before: &[LoadedPart],
    after: &[LoadedPart],
    compared: &assembly::Assembly,
    title: &str,
) -> Value {
    let parts: Vec<Value> = compared
        .parts
        .iter()
        .map(|p| {
            let mut row =
                serde_json::json!({"name": p.name, "status": p.status, "old": p.old, "new": p.new});
            if !p.unread.is_empty() {
                row["unread"] = serde_json::json!(p.unread);
            }
            if let Some(r) = &p.revised {
                row["report"] = serde_json::to_value(r).expect("a revision report serialises");
                if let ("changed", Some(o), Some(n)) = (p.status, &p.old, &p.new) {
                    row["markdown"] = r
                        .markdown_headed(&format!("#### {}", p.name), None, None)
                        .into();
                    row["view"] = view(&before[o.part], &after[n.part], r);
                }
            }
            row
        })
        .collect();
    serde_json::json!({
        "report": serde_json::to_value(compared).expect("an assembly report serialises"),
        "markdown": compared.markdown(title, None, None),
        "parts": parts,
    })
}

/// `diff OLD NEW`: part `part` of each file, or with none, the files' only parts, or their
/// assemblies part by part (see [`Comparison`]). It reads only the PMI in the two files. The
/// caller checks that both files have part `part`.
pub fn compare(
    old: &crate::part::File,
    new: &crate::part::File,
    part: Option<usize>,
    options: DiffOptions,
) -> Result<Comparison> {
    if part.is_none() && (assembly::is_assembly(old) || assembly::is_assembly(new)) {
        let (before, after) = (old.load_all()?, new.load_all()?);
        let compared = assembly::diff_with_options(&before, &after, options)?;
        return Ok(Comparison::Assembly {
            before,
            after,
            compared,
        });
    }
    let (before, after) = (old.load(part)?, new.load(part)?);
    let revised = diff_with_options(&before, &after, options)?;
    Ok(Comparison::Part {
        before: Box::new(before),
        after: Box::new(after),
        revised: Box::new(revised),
    })
}

/// What could not be read of a part's two revisions ([`crate::features::unread_notes`]), each
/// sentence saying which.
pub(crate) fn unread_in(old: Option<&LoadedPart>, new: Option<&LoadedPart>) -> Vec<String> {
    [("old", old), ("new", new)]
        .into_iter()
        .filter_map(|(which, part)| Some((which, part?)))
        .flat_map(|(which, part)| {
            crate::features::unread_notes(part)
                .into_iter()
                .map(move |note| format!("In the {which} part, {note}."))
        })
        .collect()
}

/// What changed from *old* to *new*: the geometry, matched face by face, and the requirements
/// each file's PMI states (ADR P11). Saved decisions only inform the list of new gaps.
pub fn diff(old: &LoadedPart, new: &LoadedPart) -> Result<Revised> {
    diff_with_options(old, new, DiffOptions::default())
}

/// Compare once, optionally retaining the exact scenes in the report JSON.
pub fn diff_with_options(
    old: &LoadedPart,
    new: &LoadedPart,
    options: DiffOptions,
) -> Result<Revised> {
    // One recognition of each part, for both its analysis and its fingerprints.
    let old_q = old.recognition();
    let new_q = new.recognition();
    let (old_analysis, new_analysis) = (
        api::analyse_recognised(old, old_q)?,
        api::analyse_recognised(new, new_q)?,
    );
    let features = |a: &Value| -> Result<Vec<Feature>> {
        serde_json::from_value(a["features"].clone())
            .map_err(|e| api::Error::Analysis(format!("the analysis's features: {e}")))
    };
    let (old_features, new_features) = (features(&old_analysis)?, features(&new_analysis)?);
    let corr = qc::correspond(&old_q.fingerprints, &new_q.fingerprints)
        .map_err(|e| api::Error::Analysis(e.to_string()))?;
    let geometric_faces: BTreeMap<usize, Bind> = corr
        .faces
        .iter()
        .map(|e| {
            let bind = match e.class {
                Class::Carried | Class::Adapted => e.new.map_or(Bind::Orphaned, Bind::To),
                Class::Ambiguous => Bind::Ambiguous(e.candidates.clone()),
                _ => Bind::Orphaned,
            };
            (e.old, bind)
        })
        .collect();
    let (old_size, new_size) = (size(&old.part), size(&new.part));

    // Features, by specify-pmi's IDs.
    let (old_records, new_records) = (
        records(&old_features, &old_q.fingerprints),
        records(&new_features, &new_q.fingerprints),
    );
    // Where each feature sits: quiddity's placements of their records.
    let (old_placed, new_placed) = (
        placed(&old.part, old_q, &old_features, &old_records),
        placed(&new.part, new_q, &new_features, &new_records),
    );
    let family_of = |fs: &[Feature], id: &str| {
        fs.iter()
            .find(|f| f.id == id)
            .map(|f| f.family.clone())
            .unwrap_or_default()
    };
    let mut feature_changes = Vec::new();
    let mut changed: BTreeMap<String, BTreeMap<String, qc::Change>> = BTreeMap::new();
    let mut reached = BTreeSet::new();
    for e in &corr.features {
        let Some(old_id) = old_records.get(&e.old) else {
            continue;
        };
        if EVIDENCE.contains(&family_of(&old_features, old_id).as_str()) {
            continue;
        }
        let new_id = e.new.as_ref().and_then(|n| new_records.get(n)).cloned();
        if let Some(n) = &new_id {
            reached.insert(n.clone());
        }
        // A feature's centroid moves when material is cut from it or its holes are resized; it
        // has moved only when its faces have (see `in_place`).
        let mut changes = e.changes.clone();
        if e.class == Class::Adapted
            && changes.contains_key("position")
            && corr.alignment.found
            && e.moved == Some(false)
        {
            changes.remove("position");
        }
        // Without an alignment quiddity does not compare placement: an unchanged feature whose
        // faces are displaced in the parts' own frames has moved there (its offset then includes
        // any rigid motion of the part, as for faces). A resized one's faces move as it grows.
        let mut class = e.class;
        if !corr.alignment.found
            && e.class == Class::Carried
            && let Some(change) = &e.unaligned_position
        {
            changes.insert("position".into(), change.clone());
            class = Class::Adapted;
        }
        let class = match class {
            Class::Carried => continue,
            // What a feature borders is context, not a change to it: a chamfer whose corners
            // are rounded is the same chamfer.
            Class::Adapted if changes.keys().all(|k| CONTEXT.contains(&k.as_str())) => continue,
            Class::Adapted => "adapted",
            Class::Ambiguous => "ambiguous",
            _ => "orphaned",
        };
        if let Some(n) = &new_id {
            changed.insert(n.clone(), changes.clone());
        }
        let candidates: Vec<String> = e
            .candidates
            .iter()
            .filter_map(|c| new_records.get(c))
            .cloned()
            .collect();
        reached.extend(candidates.iter().cloned());
        let old_feature = old_features.iter().find(|f| &f.id == old_id);
        let (what, at) = old_feature.map_or_else(|| (String::new(), None), describe);
        let place = old_feature
            .map(|f| locate(f, &old_features, &old_size, &old_placed))
            .unwrap_or_default();
        feature_changes.push(FeatureChange {
            class: class.into(),
            family: family_of(&old_features, old_id),
            old: Some(old_id.clone()),
            new: new_id,
            candidates,
            changes,
            what,
            became: String::new(),
            at,
            place,
            axis: old_feature.and_then(|f| axis_of(f, &old_placed)),
            there: Vec::new(),
            new_faces: Vec::new(),
            old_faces: Vec::new(),
        });
    }
    for f in &new_features {
        if !f.faces.is_empty()
            && !EVIDENCE.contains(&f.family.as_str())
            && new_records.values().any(|v| v == &f.id)
            && !reached.contains(&f.id)
        {
            let (what, at) = describe(f);
            let place = locate(f, &new_features, &new_size, &new_placed);
            feature_changes.push(FeatureChange {
                class: "new".into(),
                family: f.family.clone(),
                old: None,
                new: Some(f.id.clone()),
                candidates: Vec::new(),
                changes: BTreeMap::new(),
                what,
                became: String::new(),
                at,
                place,
                axis: axis_of(f, &new_placed),
                there: Vec::new(),
                new_faces: Vec::new(),
                old_faces: Vec::new(),
            });
        }
    }

    fold(
        &mut feature_changes,
        &old_features,
        &new_features,
        [
            &twins(&old_q.fingerprints, &old_records),
            &twins(&new_q.fingerprints, &new_records),
        ],
        // A hole or pattern laid out again or made another kind in its place: quiddity's
        // replacements, by specify-pmi's IDs.
        &corr
            .replacements
            .iter()
            .filter_map(|r| {
                Some((
                    old_records.get(&r.old)?.clone(),
                    new_records.get(&r.new)?.clone(),
                ))
            })
            .collect(),
    );

    treatments::fold_end_chamfers(
        &mut feature_changes,
        &old_features,
        &new_features,
        &qc::end_chamfer_trims(&old.part, &new.part, &new_q.fingerprints, &corr),
        &new_records,
        &new.part,
        &corr,
    );

    continue_chamfers(&mut feature_changes, &corr, [&old_records, &new_records]);

    // An ambiguous feature's candidates in its own place on the new part.
    for f in feature_changes
        .iter_mut()
        .filter(|f| f.class == "ambiguous")
    {
        f.there = f
            .candidates
            .iter()
            .filter(|c| {
                f.place.on.is_empty()
                    || new_features.iter().find(|g| &&g.id == c).is_some_and(|g| {
                        locate(g, &new_features, &new_size, &new_placed).on == f.place.on
                    })
            })
            .cloned()
            .collect();
    }

    // The picture's faces.
    let mut face_class: BTreeMap<usize, &'static str> = BTreeMap::new();
    for n in &corr.new_faces {
        face_class.insert(*n, "new");
    }
    let mut gone: Vec<usize> = corr
        .faces
        .iter()
        .filter(|e| e.class == Class::Orphaned)
        .map(|e| e.old)
        .collect();
    for c in &mut feature_changes {
        let faces_of = |fs: &[Feature], id: &Option<String>| -> Vec<usize> {
            id.as_ref()
                .and_then(|id| fs.iter().find(|f| &f.id == id))
                .map(|f| f.faces.clone())
                .unwrap_or_default()
        };
        c.old_faces = faces_of(&old_features, &c.old);
        c.new_faces = if matches!(c.class.as_str(), "ambiguous" | "continued") {
            let mut faces: Vec<usize> = c
                .candidates
                .iter()
                .flat_map(|id| faces_of(&new_features, &Some(id.clone())))
                .collect();
            faces.sort_unstable();
            faces.dedup();
            faces
        } else {
            faces_of(&new_features, &c.new)
        };
        match c.class.as_str() {
            "adapted" | "continued" => {
                for &i in &c.new_faces {
                    face_class.insert(i, "changed");
                }
                if c.changes.contains_key("position") {
                    gone.extend(faces_of(&old_features, &c.old));
                }
            }
            "ambiguous" => {
                for id in &c.candidates {
                    for i in faces_of(&new_features, &Some(id.clone())) {
                        face_class.insert(i, "ambiguous");
                    }
                }
            }
            "new" => {
                for i in faces_of(&new_features, &c.new) {
                    face_class.insert(i, "new");
                }
            }
            "replaced" => {
                for i in faces_of(&new_features, &c.new) {
                    face_class.insert(i, "changed");
                }
                gone.extend(faces_of(&old_features, &c.old));
            }
            _ => gone.extend(faces_of(&old_features, &c.old)),
        }
    }
    gone.sort_unstable();
    gone.dedup();
    let (other_faces, unchanged_faces, context_faces) = other_faces(
        &corr,
        [&old_analysis, &new_analysis],
        [&old_q.fingerprints, &new_q.fingerprints],
        &feature_changes,
    )?;
    // The faces listed there show in the picture too: changed, with the old face as a ghost.
    // A face only trimmed by its neighbours' moves stays plain, so the moved face stands out.
    for c in &other_faces {
        match (c.class.as_str(), c.old, c.new) {
            ("adapted" | "moved", Some(o), Some(n)) if !c.trimmed => {
                face_class.entry(n).or_insert("changed");
                gone.push(o);
            }
            ("ambiguous", _, _) => {
                for &n in &c.candidates {
                    face_class.entry(n).or_insert("ambiguous");
                }
            }
            _ => {}
        }
    }
    gone.sort_unstable();
    gone.dedup();

    // The PMI: each file's own requirements, compared through the face matching.
    let pmi::Compared {
        items,
        scenes,
        new_file,
        new_ids,
        face_checks,
    } = pmi::diff(
        old,
        new,
        (&old_analysis, &new_analysis),
        &corr,
        (
            &geometric_faces,
            corr.alignment.found.then_some(&corr.alignment.rotation),
        ),
        (&old_features, &new_features),
    )?;
    // The new file's requirements on a feature that moved or changed size: a pattern changes
    // with its members.
    let mut changed_features: BTreeMap<String, BTreeMap<String, qc::Change>> = changed.clone();
    for f in &new_features {
        if !changed_features.contains_key(&f.id)
            && let Some(changes) = f.members.iter().find_map(|m| changed.get(m))
        {
            changed_features.insert(f.id.clone(), changes.clone());
        }
    }
    let mut check = pmi::checks(&changed_features, &new_features, &new_file, &new_placed);
    // Then those resting on a face that changed, each requirement once.
    for c in face_checks {
        if !check.iter().any(|k| k.id == c.id) {
            check.push(c);
        }
    }
    // Information only: new features with neither PMI nor a stored decision on their faces.
    let mut covered = pmi::stated_faces(&new_file);
    if let Some(rows) = new_analysis["table"]["rows"].as_array() {
        for row in rows {
            if row["state"] == "decided_none"
                && let Some(faces) = row["faces"].as_array()
            {
                for face in faces {
                    if let Some(face) = face.as_u64().and_then(|face| usize::try_from(face).ok()) {
                        covered.insert(face);
                    }
                }
            }
        }
    }
    let new_unstated: Vec<Unstated> = feature_changes
        .iter()
        .filter(|c| c.class == "new")
        .filter(|c| !c.new_faces.iter().any(|f| covered.contains(f)))
        .filter_map(|c| {
            Some(Unstated {
                feature: c.new.clone()?,
                what: c.what.clone(),
            })
        })
        .collect();
    for c in &mut check {
        if let Some(id) = new_ids.get(&c.id) {
            c.id = id.clone();
        }
    }
    let check_lines = pmi::check_lines(&check, &new_features);
    let pmi_before = pmi_picture::before_graphics(&items, &scenes);
    let pmi_graphics = pmi_picture::graphics(&items, &scenes);
    let pmi = Pmi {
        items,
        scenes: options.scenes.then_some(scenes),
    };
    let verdict = verdict_of(&check, &pmi.items);
    let plural = |n: usize, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    let measures = Measures {
        old: old_size,
        new: new_size,
    };
    let mut part = counted(&feature_changes);
    // With no feature to list, what there is to say of the geometry is a sentence of its own.
    let mut geometry = None;
    if !part.is_empty() {
        part.append(&mut counted_faces(&other_faces, "other face", false));
    } else if !other_faces.is_empty() {
        geometry = Some(if only_divided(&other_faces, &measures) {
            "No feature changed; the faces are divided differently, volume and surface area are \
             the same."
                .to_string()
        } else {
            let faces = counted_faces(&other_faces, "face", true).join(", ");
            format!("No feature changed, but {faces}.")
        });
    } else if let Some(moved) = same_geometry(&corr, [old, new]) {
        geometry = Some(if moved {
            "Same geometry, moved as a whole.".to_string()
        } else {
            "Same geometry.".to_string()
        });
    } else {
        geometry = measure_changed(&measures, turned_at_all(&corr.alignment))
            .map(|what| format!("No feature changed, but {what}."));
    }
    // Renumbering alone is not a change to a requirement (it is listed after the changes).
    let pmi_changes = pmi.items.iter().filter(|c| c.class != "renumbered").count();
    if pmi_changes > 0 {
        part.push(format!(
            "{} to the PMI",
            plural(pmi_changes, "change", "changes")
        ));
    }
    let renumbered = pmi.items.len() - pmi_changes;
    if renumbered > 0 {
        part.push(format!(
            "{} (requirements unchanged)",
            plural(
                renumbered,
                "characteristic number changed",
                "characteristic numbers changed"
            )
        ));
    }
    if part.is_empty() && geometry.is_none() {
        part.push("No feature changed".to_string());
    }
    let mut summary = geometry.unwrap_or_default();
    if !part.is_empty() {
        let mut part = part.join(", ");
        part[..1].make_ascii_uppercase();
        if !summary.is_empty() {
            summary.push(' ');
        }
        summary.push_str(&format!("{part}."));
    }
    if !check_lines.is_empty() {
        summary.push_str(&format!(
            " {} need{} checking: {}",
            plural_of(check.len(), "requirement"),
            if check.len() == 1 { "s" } else { "" },
            check_lines.join("; ")
        ));
        summary.push('.');
    }
    let alignment = corr.alignment.clone();
    // Whether the motion taken lays the old part onto itself (quiddity compares the faces'
    // surfaces exactly): a symmetric part saved turned has not moved.
    let self_fit = corr.self_fit == Some(true);
    let mut revised = Revised {
        pmi_before,
        pmi_graphics,
        check_lines,
        pmi,
        verdict: verdict.into(),
        summary,
        check,
        features: feature_changes,
        other_faces,
        unchanged_faces,
        context_faces,
        measures,
        frame_tie: None,
        unread: unread_in(Some(old), Some(new)),
        matching: options.face_map.then(|| Matching::of(&corr)),
        new_unstated,
        faces: face_class,
        gone,
        face_changes: pmi::face_changes(&corr, (&old_analysis, &new_analysis)),
        correspondence: Some(corr),
        still: true,
    };
    revised.still = revised.motion().is_none() || self_fit;
    revised.frame_tie = frame_tie(&alignment, revised.motion());
    Ok(revised)
}

/// The faces whose change no feature explains, and how many faces are unchanged: the
/// correspondence's changed, removed, ambiguous and new faces, less those any feature of the
/// report holds (old faces against the features' old faces, new against their new).
///
/// A feature's context is not listed: a face that only trimmed (its area changed, its surface did
/// not) beside a face a feature holds, and a new or removed face all of whose neighbours a
/// feature holds (a counterbore's floor), changed because of that feature.
fn other_faces(
    corr: &Correspondence,
    analyses: [&Value; 2],
    prints: [&qc::Fingerprints; 2],
    features: &[FeatureChange],
) -> Result<(Vec<FaceChange>, usize, usize)> {
    // The analysis's faces, by position (one entry per face). A face with no area or centroid
    // (`unmeasured`) has no entry here: it cannot be compared, so it is never reported.
    struct Face {
        kind: String,
        area: f64,
        centroid: [f64; 3],
        direction: Option<[f64; 3]>,
        radius: Option<f64>,
    }
    let described = |a: &Value| -> Result<Vec<Option<Face>>> {
        let faces: Vec<crate::features::Face> = serde_json::from_value(a["faces"].clone())
            .map_err(|e| api::Error::Analysis(format!("the analysis's faces: {e}")))?;
        Ok(faces
            .into_iter()
            .map(|f| {
                let (area, centroid) = (f.area?, f.centroid?);
                Some(Face {
                    kind: f.kind,
                    area,
                    centroid,
                    direction: f.direction,
                    radius: f.radius,
                })
            })
            .collect())
    };
    let (old_faces, new_faces) = (described(analyses[0])?, described(analyses[1])?);
    let claimed_old: BTreeSet<usize> = features
        .iter()
        .flat_map(|f| &f.old_faces)
        .copied()
        .collect();
    let claimed_new: BTreeSet<usize> = features
        .iter()
        .flat_map(|f| &f.new_faces)
        .copied()
        .collect();
    let a = &corr.alignment;
    let moved = |p: [f64; 3]| -> [f64; 3] {
        if !a.found {
            return p;
        }
        [0, 1, 2].map(|i| {
            a.rotation[i][0] * p[0]
                + a.rotation[i][1] * p[1]
                + a.rotation[i][2] * p[2]
                + a.translation[i]
        })
    };
    let turned = |d: [f64; 3]| -> [f64; 3] {
        if !a.found {
            return d;
        }
        [0, 1, 2]
            .map(|i| a.rotation[i][0] * d[0] + a.rotation[i][1] * d[1] + a.rotation[i][2] * d[2])
    };
    let round = |x: f64| {
        let r = (x * 1e6).round() / 1e6;
        if r == 0.0 { 0.0 } else { r }
    };
    let round3 = |v: [f64; 3]| v.map(round);
    let unclaimed = |old: Option<usize>, new: Option<usize>| {
        !old.is_some_and(|i| claimed_old.contains(&i))
            && !new.is_some_and(|i| claimed_new.contains(&i))
    };
    // A removed, ambiguous or new face: what it was or is. A face of the old part is put where
    // the alignment takes it.
    let alone = |class: &str, old: Option<usize>, new: Option<usize>, f: &Face| {
        let of_old = old.is_some() && new.is_none();
        let direction = f
            .direction
            .map(|d| round3(if of_old { turned(d) } else { d }));
        FaceChange {
            class: class.into(),
            old,
            new,
            candidates: Vec::new(),
            kind: f.kind.clone(),
            was_kind: None,
            area: None,
            only_area: Some(round(f.area)),
            normal: direction.filter(|_| f.kind == "plane"),
            offset: None,
            tilt: None,
            radius: None,
            only_radius: f.radius.map(round),
            axis: direction.filter(|_| f.kind != "plane"),
            axis_move: None,
            at: round3(if of_old {
                moved(f.centroid)
            } else {
                f.centroid
            }),
            trimmed: false,
        }
    };
    // Whether a feature holds a face's neighbour (any of them, or every one) on that side.
    let borders = |side: usize, face: usize, all: bool| {
        let claimed = if side == 0 {
            &claimed_old
        } else {
            &claimed_new
        };
        let Some(print) = prints[side].faces.get(face) else {
            return false;
        };
        let held = |n: &(usize, String)| claimed.contains(&n.0);
        if all {
            !print.neighbours.is_empty() && print.neighbours.iter().all(held)
        } else {
            print.neighbours.iter().any(held)
        }
    };
    let mut out = Vec::new();
    let mut unchanged = 0;
    let mut context = 0;
    for e in &corr.faces {
        match e.class {
            // With no alignment found the correspondence compares no placement: a carried face
            // is the same surface, wherever it is. Here the parts' own frames are compared.
            Class::Carried if a.found => unchanged += 1,
            Class::Orphaned => {
                if unclaimed(Some(e.old), None)
                    && let Some(f) = old_faces.get(e.old).and_then(Option::as_ref)
                {
                    if borders(0, e.old, true) {
                        context += 1;
                    } else {
                        out.push(alone("orphaned", Some(e.old), None, f));
                    }
                }
            }
            Class::Ambiguous => {
                let covered = e.candidates.iter().any(|c| claimed_new.contains(c));
                if unclaimed(Some(e.old), None)
                    && !covered
                    && let Some(f) = old_faces.get(e.old).and_then(Option::as_ref)
                {
                    if borders(0, e.old, true) {
                        context += 1;
                    } else {
                        let mut c = alone("ambiguous", Some(e.old), None, f);
                        c.candidates = e.candidates.clone();
                        out.push(c);
                    }
                }
            }
            Class::Carried | Class::Adapted => {
                let carried = e.class == Class::Carried;
                let Some(n) = e.new else { continue };
                if !unclaimed(Some(e.old), Some(n)) {
                    continue;
                }
                let (Some(was), Some(now)) = (
                    old_faces.get(e.old).and_then(Option::as_ref),
                    new_faces.get(n).and_then(Option::as_ref),
                ) else {
                    continue;
                };
                let mut c = alone(
                    if carried { "moved" } else { "adapted" },
                    Some(e.old),
                    Some(n),
                    now,
                );
                c.only_area = None;
                c.only_radius = None;
                c.area = Some([round(was.area), round(now.area)]);
                c.radius = was
                    .radius
                    .zip(now.radius)
                    .map(|(x, y)| [round(x), round(y)]);
                c.was_kind = (was.kind != now.kind).then(|| was.kind.clone());
                // How the surface moved, and whether it only trimmed, are quiddity's.
                c.offset = e.offset.map(round);
                c.tilt = e.tilt.map(round);
                c.axis_move = e.axis_move.map(round3);
                c.trimmed = e.trimmed;
                let trimmed = c.trimmed;
                if carried {
                    unchanged += usize::from(trimmed);
                    if trimmed {
                        continue;
                    }
                } else if trimmed && (borders(0, e.old, false) || borders(1, n, false)) {
                    context += 1;
                    continue;
                }
                out.push(c);
            }
            Class::New => {}
            // A class this build does not know is reported as it stands, never as a known one.
            _ => {
                if unclaimed(Some(e.old), e.new)
                    && let Some(f) = old_faces.get(e.old).and_then(Option::as_ref)
                {
                    out.push(alone("unrecognised", Some(e.old), e.new, f));
                }
            }
        }
    }
    for &n in &corr.new_faces {
        if unclaimed(None, Some(n))
            && let Some(f) = new_faces.get(n).and_then(Option::as_ref)
        {
            if borders(1, n, true) {
                context += 1;
            } else {
                out.push(alone("new", None, Some(n), f));
            }
        }
    }
    // What moved or changed shape first, then faces only trimmed by their neighbours' changes.
    out.sort_by_key(|c| c.trimmed);
    Ok((out, unchanged, context))
}

/// The tie a symmetric part leaves (see [`FrameTie`]): quiddity found another motion that fits as
/// many anchors and took the one nearest the identity. A turned part's free turn about its axis
/// is no tie: nothing is placed by it. The other motion named is one of quiddity's alternatives
/// (`Alignment::alternative_motions`), as the turn it makes after the motion taken: the smallest
/// turn, and of equal turns the one about Z, then Y, then X, then a skew axis, so the note does
/// not depend on the order quiddity lists them in (which follows the file's face numbering).
fn frame_tie(a: &qc::Alignment, motion: Option<String>) -> Option<FrameTie> {
    if !a.found || !a.symmetric || a.axisymmetric {
        return None;
    }
    let alternative = match a.fold {
        Some(k) if k > 1 => Some(format!(
            "a {}° turn about the part's axis",
            num(360.0 / k as f64)
        )),
        _ => a
            .alternative_motions
            .iter()
            .filter_map(|m| {
                // The other motion relative to the one taken: its rotation times the taken
                // one's transpose.
                let r: [[f64; 3]; 3] = std::array::from_fn(|i| {
                    std::array::from_fn(|j| (0..3).map(|k| m.r[i][k] * a.rotation[j][k]).sum())
                });
                turn(&r)
            })
            .min_by_key(|(degrees, axis)| {
                let rank = ["Z", "Y", "X"].iter().position(|n| n == axis).unwrap_or(3);
                ((degrees * 10.0).round() as i64, rank)
            })
            .map(|(degrees, axis)| format!("a {}° turn about {axis}", num(degrees))),
    };
    let other = alternative
        .clone()
        .unwrap_or_else(|| "another rigid motion".into());
    let note = match &motion {
        None => format!("Matched in the file's frame; {other} fits equally."),
        Some(m) => {
            format!("Matched by the motion nearest the file's frame ({m}); {other} fits equally.")
        }
    };
    Some(FrameTie {
        motion,
        alternative,
        note,
    })
}

/// A rotation's turn in degrees and the axis it is about (`X`, `Y`, `Z` or `a skew axis`); `None`
/// for a turn under half a degree.
fn turn(r: &[[f64; 3]; 3]) -> Option<(f64, String)> {
    let degrees = (((r[0][0] + r[1][1] + r[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0))
        .acos()
        .to_degrees();
    if degrees < 0.5 {
        return None;
    }
    let mut axis = [r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]];
    let mut length = axis.iter().map(|v| v * v).sum::<f64>().sqrt();
    if length < 1e-6 && degrees > 90.0 {
        // At π the skew part vanishes; R + I = 2 n nᵀ. Its largest
        // column gives the axis without dividing by a tiny sine of the turn.
        axis = (0..3)
            .map(|j| std::array::from_fn(|i| r[i][j] + if i == j { 1.0 } else { 0.0 }))
            .max_by(|a: &[f64; 3], b| {
                let norm = |v: &[f64; 3]| v.iter().map(|x| x * x).sum::<f64>();
                norm(a).total_cmp(&norm(b))
            })
            .expect("three columns");
        length = axis.iter().map(|v| v * v).sum::<f64>().sqrt();
    }
    let about = (0..3)
        .find(|&i| length > 1e-9 && (axis[i] / length).abs() > 0.99)
        .map_or_else(|| "a skew axis".to_string(), |i| AXES[i].to_string());
    Some((degrees, about))
}

impl FaceChange {
    /// The change in a line: `face 7 → 7 (plane, normal (0, 0, 1)): moved 5 mm outward`.
    pub fn line(&self) -> String {
        let name = |i: Option<usize>| i.map_or("—".to_string(), |i| i.to_string());
        let faces = if self.candidates.is_empty() {
            format!("face {} → {}", name(self.old), name(self.new))
        } else {
            let any: Vec<String> = self.candidates.iter().map(usize::to_string).collect();
            format!("face {} → one of {}", name(self.old), any.join(", "))
        };
        let vector = |v: &[f64; 3]| format!("({})", v.map(num).join(", "));
        let mut what = vec![self.kind.clone()];
        if let Some(n) = &self.normal {
            what.push(format!("normal {}", vector(n)));
        }
        let mut says = Vec::new();
        match self.class.as_str() {
            "orphaned" => says.push("removed".to_string()),
            "ambiguous" => says.push("can't tell which face it became".to_string()),
            "new" => says.push("added".to_string()),
            _ => {}
        }
        if let Some(was) = &self.was_kind {
            says.push(format!("was a {was}"));
        }
        if let Some(d) = self.offset.filter(|d| d.abs() >= 0.005) {
            says.push(format!(
                "moved {} mm {}",
                num(d.abs()),
                if d > 0.0 { "outward" } else { "inward" }
            ));
        }
        if let Some(t) = self.tilt {
            says.push(format!("turned {}°", num(t)));
        }
        if let Some([a, b]) = self.radius.filter(|[a, b]| (a - b).abs() >= 0.005) {
            says.push(format!("radius {} → {} mm", num(a), num(b)));
        }
        if let Some(r) = self.only_radius {
            says.push(format!("radius {} mm", num(r)));
        }
        if let Some(m) = &self.axis_move
            && m.iter().any(|x| x.abs() >= 0.005)
        {
            says.push(format!("axis moved {} mm", vector(m)));
        }
        if let Some([a, b]) = self.area.filter(|[a, b]| (a - b).abs() >= 0.005) {
            says.push(format!("area {} → {} mm²", num(a), num(b)));
        }
        if let Some(a) = self.only_area {
            says.push(format!("{} mm²", num(a)));
        }
        if says.is_empty() {
            says.push("changed".to_string());
        }
        format!("{faces} ({}): {}", what.join(", "), says.join(", "))
    }
}

/// [`Revised::motion`] of an alignment.
fn motion_of(a: &qc::Alignment) -> Option<String> {
    if !a.found {
        return None;
    }
    let mut words = Vec::new();
    if let Some((degrees, about)) = turn(&a.rotation) {
        words.push(format!("turned {}° about {about}", num(degrees)));
    }
    let shift: Vec<String> = (0..3)
        .filter(|&i| a.translation[i].abs() >= 0.05)
        .map(|i| format!("{} {}", AXES[i], signed(a.translation[i])))
        .collect();
    if !shift.is_empty() {
        words.push(format!("moved {}", shift.join(", ")));
    }
    (!words.is_empty()).then(|| words.join(", "))
}

impl Revised {
    /// The report's "What changed" lines, alike changes to alike features as one, each with the
    /// indices in [`Revised::features`] of the features it is about.
    pub fn change_lines(&self) -> Vec<(String, Vec<usize>)> {
        let mut out = Vec::new();
        for ((class, what, sized, on, from, became), fs, is) in &alike_changes(&self.features) {
            let what = if what.is_empty() { "feature" } else { what };
            let label = if fs.len() > 1 {
                format!("{}× {}", fs.len(), several(what))
            } else {
                what.to_string()
            };
            // Where they are: in words where the part gives them, else as coordinates.
            let offsets: Vec<&str> = fs
                .iter()
                .map(|f| f.place.offset.as_str())
                .filter(|o| !o.is_empty())
                .collect();
            let place = if on.is_empty() && from.is_empty() {
                places(&fs.iter().map(|f| f.at).collect::<Vec<_>>())
                    .trim_start()
                    .to_string()
            } else {
                let mut place = on.to_string();
                if !offsets.is_empty() && offsets.len() <= 4 {
                    if !place.is_empty() {
                        place += ", ";
                    }
                    place += &format!("at {} from {from}", offsets.join("; "));
                }
                place
            };
            let place = |sep: &str| {
                if place.is_empty() {
                    String::new()
                } else {
                    format!("{sep}{place}")
                }
            };
            let mut moves: Vec<String> = fs
                .iter()
                .filter_map(|f| moved(&f.changes, f.axis))
                .collect();
            moves.dedup();
            let line = match *class {
                "orphaned" => format!("{label} removed{}", place(": ")),
                // One in place of another: `4× Ø6 × 10 through holes → Ø6 × 7 counterbored …`.
                "replaced" => {
                    let became = if fs.len() > 1 {
                        several(became)
                    } else {
                        became.to_string()
                    };
                    format!("{label} → {became}{}", place(": "))
                }
                "new" => format!("{label} added{}", place(": ")),
                "continued" => format!(
                    "{label} now run{} round the new fillets",
                    if fs.len() == 1 { "s" } else { "" }
                ),
                "ambiguous" => {
                    // What became of alike features that don't pair one to one.
                    let (was, now) = (fs.len(), there(fs).len());
                    let are = if was > 1 { "are" } else { "is" };
                    match now {
                        0 => format!(
                            "{label}{}: no longer one to one with the new part",
                            place(", ")
                        ),
                        1 if was > 1 => format!("{label}{}, {are} now one", place(", ")),
                        _ if now < was => format!("{label}{}, {are} now {now}", place(", ")),
                        _ if now > was && was == 1 => {
                            format!("{label}{}, is now split in {now}", place(", "))
                        }
                        _ if now > was => format!("{label}{}, are now {now}", place(", ")),
                        _ => format!(
                            "{label}{}: still there, but alike, so the old and new can't be \
                             paired one to one",
                            place(", ")
                        ),
                    }
                }
                _ if sized.is_empty() && !moves.is_empty() && moves.len() <= 4 => {
                    format!("{label}{}: moved {}", place(", "), moves.join("; "))
                }
                _ if sized.is_empty() => format!("{label}{}: moved", place(", ")),
                _ if !moves.is_empty() && moves.len() <= 4 => {
                    format!(
                        "{label}{}: {sized}; moved {}",
                        place(", "),
                        moves.join("; ")
                    )
                }
                _ => format!("{label}{}: {sized}", place(", ")),
            };
            out.push((line, is.clone()));
        }
        out
    }

    /// The whole part's move between the revisions, in words, when one was found and it is
    /// more than rounding: `turned 90° about Z, moved X +15, Y −8`.
    pub fn motion(&self) -> Option<String> {
        motion_of(&self.correspondence.as_ref()?.alignment)
    }

    /// The report as Markdown, for a pull request comment; *image* is the picture's link.
    pub fn markdown(&self, title: &str, image: Option<&str>) -> String {
        self.markdown_headed(&format!("### {title}: Specify"), image, None)
    }

    /// The verdict's mark: ✅ ok, ⚠️ decide, ❌ problems.
    pub fn mark(&self) -> &'static str {
        mark(&self.verdict)
    }

    /// [`Revised::markdown`] under *heading* (an assembly's part's), with *link*, a line
    /// linking to the page that shows the part in 3D, after the summary.
    pub fn markdown_headed(
        &self,
        heading: &str,
        image: Option<&str>,
        link: Option<&str>,
    ) -> String {
        use std::fmt::Write;
        let mut s = format!("{heading}\n\n{} {}\n\n", self.mark(), self.summary);
        if let Some(image) = image {
            let _ = writeln!(
                s,
                "![The new part: changed in orange, new in green, can't tell in purple, gone or moved from in red]({image})\n"
            );
        }
        if let Some(link) = link {
            let _ = writeln!(s, "{link}\n");
        }
        {
            let (o, n) = (&self.measures.old, &self.measures.new);
            let change = |old: f64, new: f64, unit: &str| {
                let d = new - old;
                if d.abs() < 0.005 {
                    "unchanged".to_string()
                } else if old.abs() > 0.0 {
                    let sign = if d > 0.0 { "+" } else { "" };
                    format!(
                        "{sign}{} {unit} ({sign}{}%)",
                        amount(d),
                        num(d / old * 100.0)
                    )
                } else {
                    format!("{} {unit}", amount(d))
                }
            };
            let row =
                |s: &mut String, what: &str, old: Option<f64>, new: Option<f64>, unit: &str| {
                    let shown = |v: Option<f64>| {
                        v.map_or_else(
                            || "unknown".to_string(),
                            |v| format!("{} {unit}", amount(v)),
                        )
                    };
                    let delta = match (old, new) {
                        (Some(a), Some(b)) => change(a, b, unit),
                        _ => String::new(),
                    };
                    let _ = writeln!(s, "| {what} | {} | {} | {delta} |", shown(old), shown(new));
                };
            let extent = |z: &Size| [0, 1, 2].map(|k| z.max[k] - z.min[k]);
            let boxed = |z: &Size| extent(z).map(num).join(" × ") + " mm";
            let grown = grown(o, n);
            let shifted = (0..3).any(|k| (n.min[k] - o.min[k]).abs() >= 0.005);
            let box_change = match (grown.is_empty(), shifted) {
                (true, false) => "unchanged".to_string(),
                (true, true) => "same size, moved".to_string(),
                _ => grown.join(", "),
            };
            s += "| | Before | After | Change |\n|---|---|---|---|\n";
            row(&mut s, "Volume", o.volume, n.volume, "mm³");
            row(&mut s, "Surface area", o.area, n.area, "mm²");
            let _ = writeln!(
                s,
                "| Bounding box | {} | {} | {box_change} |",
                boxed(o),
                boxed(n)
            );
            let faces = n.faces as f64 - o.faces as f64;
            let _ = writeln!(
                s,
                "| Faces | {} | {} | {} |\n",
                o.faces,
                n.faces,
                if faces == 0.0 {
                    "unchanged".to_string()
                } else {
                    format!("{}{faces}", if faces > 0.0 { "+" } else { "" })
                }
            );
        }
        if let Some(moved) = self.motion() {
            let _ = writeln!(
                s,
                "The whole part moved between the revisions ({moved}); each feature is compared \
                 where it is now.\n"
            );
        }
        if let Some(tie) = &self.frame_tie {
            let _ = writeln!(s, "{}\n", tie.note);
        }
        for note in &self.unread {
            let _ = writeln!(s, "⚠️ {note}\n");
        }
        if !self.features.is_empty() {
            s += "**What changed**\n\n";
            for (line, _) in self.change_lines() {
                let _ = writeln!(s, "- {line}");
            }
            s += "\n";
        }
        if !self.new_unstated.is_empty() {
            let what: Vec<&str> = self.new_unstated.iter().map(|u| u.what.as_str()).collect();
            let _ = writeln!(
                s,
                "New in this revision with nothing stated: {}.\n",
                what.join("; ")
            );
        }
        if !self.other_faces.is_empty() {
            let _ = writeln!(
                s,
                "**Other faces** (no feature above explains them; {} unchanged)\n",
                plural_of(self.unchanged_faces, "face")
            );
            for c in &self.other_faces {
                let _ = writeln!(s, "- {}", c.line());
            }
            s += "\n";
        }
        {
            let p = &self.pmi;
            let mut lines = Vec::new();
            // A requirement only numbered differently has not changed: it follows the changes.
            let (renumbered, edits): (Vec<_>, Vec<_>) =
                p.items.iter().partition(|c| c.class == "renumbered");
            for c in edits.into_iter().chain(renumbered) {
                let prefix = c.number.map_or(String::new(), |n| format!("#{n} "));
                let was = c.old.as_deref().unwrap_or_default();
                let now = c.new.as_deref().unwrap_or_default();
                let text = match c.class.as_str() {
                    "changed" => format!("{was} → {now}"),
                    // A number is retired only from a carried history.
                    "removed" if c.reason.as_deref() == Some("retired") => {
                        format!("retired: {was}")
                    }
                    "removed" => format!("removed: {was}"),
                    "renumbered" => {
                        format!(
                            "{now}: unchanged; {}",
                            c.reason.as_deref().unwrap_or("renumbered")
                        )
                    }
                    _ => format!("added: {now}"),
                };
                let reason = c
                    .reason
                    .as_deref()
                    .filter(|r| *r != "retired" && c.class != "renumbered")
                    .or(c.detail.as_deref())
                    .map_or(String::new(), |r| format!("; {r}"));
                lines.push(format!("{prefix}{text} ({}{reason})", c.on));
            }
            if !lines.is_empty() {
                s += "**PMI**\n\n";
                for l in lines {
                    let _ = writeln!(s, "- {l}");
                }
                s += "\n";
            }
        }
        if !self.check.is_empty() {
            s += "**Requirements to check**\n\n";
            for line in &self.check_lines {
                let _ = writeln!(s, "- {line}.");
            }
            s += "\n";
        }
        s
    }
}

/// What a viewer needs to draw the new part as [`picture`]'s After panel draws it: both parts' meshes (as
/// `specify-pmi mesh` writes them), each new face's class (`changed`, `new` or `ambiguous`;
/// unchanged faces left out), the old faces that are gone or moved, and `motion`, the rotation
/// rows and translation taking the old part's frame to the new one's (`null` when none was
/// found, the frames then taken as one). `changes` is the report's "What changed" lines, in its
/// order, each with its features (indices in the report's `features`) and their faces on the
/// new part and the old, for a viewer that links the lines and the faces.
pub fn view(old: &LoadedPart, new: &LoadedPart, revised: &Revised) -> Value {
    let motion = revised
        .correspondence
        .as_ref()
        .map(|c| &c.alignment)
        .filter(|a| a.found)
        .map(|a| serde_json::json!({"rotation": a.rotation, "translation": a.translation}));
    serde_json::json!({
        "new": crate::mesh::mesh(new),
        "old": crate::mesh::mesh(old),
        "faces": revised.faces.iter().map(|(f, c)| (f.to_string(), Value::from(*c))).collect::<Map<_, _>>(),
        "gone": revised.gone,
        "motion": motion,
        "changes": revised.change_lines().into_iter().map(|(line, features)| {
            let faces = |of: fn(&FeatureChange) -> &Vec<usize>| -> Vec<usize> {
                let mut faces: Vec<usize> =
                    features.iter().flat_map(|&i| of(&revised.features[i]).iter().copied()).collect();
                faces.sort_unstable();
                faces.dedup();
                faces
            };
            serde_json::json!({
                "line": line,
                "features": features,
                "new": faces(|f| &f.new_faces),
                "old": faces(|f| &f.old_faces),
            })
        }).collect::<Vec<_>>(),
    })
}

/// The widest picture drawn, in pixels; a caller asking for more gets this.
pub const MAX_PICTURE_WIDTH: u32 = 4096;

/// The revision's picture: Before and After panels from one isometric camera, as a PNG
/// *width* pixels wide. Before draws the old part aligned to the new one, with changed, moved or
/// gone faces and removed or changed callouts in red; After draws the new part (changed orange,
/// new green, ambiguous purple, the rest grey) with gone faces and removed callouts in
/// translucent red.
pub fn picture(old: &LoadedPart, new: &LoadedPart, revised: &Revised, width: u32) -> Vec<u8> {
    let (red, grey) = ([0.84, 0.16, 0.16], [0.80, 0.81, 0.83]);
    let colour = |class: Option<&&str>| -> [f64; 3] {
        match class.copied() {
            Some("changed") => [0.88, 0.48, 0.0],
            Some("new") => [0.04, 0.56, 0.24],
            Some("ambiguous") => [0.48, 0.25, 0.75],
            _ => grey,
        }
    };
    let mesh_new = crate::mesh::mesh(new);
    let mesh_old = crate::mesh::mesh(old);
    let gone: BTreeSet<usize> = revised.gone.iter().copied().collect();
    let motion = revised
        .correspondence
        .as_ref()
        .map(|c| &c.alignment)
        .filter(|a| a.found);
    let place_old = |p: [f64; 3]| match motion {
        Some(a) => [0, 1, 2].map(|i| {
            a.rotation[i][0] * p[0]
                + a.rotation[i][1] * p[1]
                + a.rotation[i][2] * p[2]
                + a.translation[i]
        }),
        None => p,
    };
    // Before shows every old face that After shows changed, so also those changed in place (a hole
    // only made smaller), which After has no ghost for.
    let mut was_changed = gone.clone();
    for f in &revised.features {
        if matches!(f.class.as_str(), "adapted" | "continued") {
            was_changed.extend(f.old_faces.iter().copied());
        }
    }
    let before_solid = triangles(
        &mesh_old,
        &|f| Some(if was_changed.contains(&f) { red } else { grey }),
        &place_old,
    );
    let before_edges = edges(&mesh_old, &place_old);
    let before_graphics: Vec<_> = revised
        .pmi_before
        .iter()
        .map(|g| g.placed(&place_old))
        .collect();
    let solid = triangles(&mesh_new, &|f| Some(colour(revised.faces.get(&f))), &|p| p);
    let ghost = triangles(&mesh_old, &|f| gone.contains(&f).then_some(red), &place_old);
    let edges = edges(&mesh_new, &|p| p);
    let graphics: Vec<_> = revised
        .pmi_graphics
        .iter()
        .map(|g| {
            if g.old {
                g.placed(&place_old)
            } else {
                g.clone()
            }
        })
        .collect();
    render_panels(
        [
            Panel {
                solid: &before_solid,
                ghost: &[],
                edges: &before_edges,
                graphics: &before_graphics,
            },
            Panel {
                solid: &solid,
                ghost: &ghost,
                edges: &edges,
                graphics: &graphics,
            },
        ],
        false,
        width,
    )
}

/// A triangle and its colour, for [`render`].
type Triangle = ([[f64; 3]; 3], [f64; 3]);

/// A mesh's triangles (as [`crate::mesh::mesh`] writes it), each vertex put where *place*
/// says, of the faces *keep* gives a colour.
fn triangles(
    mesh: &Value,
    keep: &dyn Fn(usize) -> Option<[f64; 3]>,
    place: &dyn Fn([f64; 3]) -> [f64; 3],
) -> Vec<Triangle> {
    let pos: Vec<f64> = mesh["positions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    let idx: Vec<usize> = mesh["indices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|i| i as usize)
        .collect();
    let vertex = |v: usize| place([pos[v * 3], pos[v * 3 + 1], pos[v * 3 + 2]]);
    let mut out = Vec::new();
    for (face, range) in mesh["faces"].as_array().into_iter().flatten().enumerate() {
        let (Some(start), Some(count)) = (range[0].as_u64(), range[1].as_u64()) else {
            continue;
        };
        let Some(c) = keep(face) else { continue };
        for t in start as usize..(start + count) as usize {
            out.push((
                [
                    vertex(idx[t * 3]),
                    vertex(idx[t * 3 + 1]),
                    vertex(idx[t * 3 + 2]),
                ],
                c,
            ));
        }
    }
    out
}

/// A mesh's edges as polylines, each point put where *place* says.
fn edges(mesh: &Value, place: &dyn Fn([f64; 3]) -> [f64; 3]) -> Vec<Vec<[f64; 3]>> {
    mesh["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            let p: Vec<f64> = e
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .collect();
            p.chunks(3)
                .filter(|c| c.len() == 3)
                .map(|c| place([c[0], c[1], c[2]]))
                .collect()
        })
        .collect()
}

struct Panel<'a> {
    solid: &'a [Triangle],
    ghost: &'a [Triangle],
    edges: &'a [Vec<[f64; 3]>],
    graphics: &'a [pmi_picture::Graphic],
}

fn norm(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / n)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

struct Camera {
    toward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    light: [f64; 3],
    scale: f64,
    ox: f64,
    oy: f64,
    w: usize,
    h: usize,
}

fn encode_png(ow: u32, oh: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, ow, oh);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    // Invariant: writing to a Vec cannot fail, and the buffer is exactly ow × oh × 3.
    let mut writer = encoder.write_header().expect("PNG header");
    writer.write_image_data(bytes).expect("PNG data");
    drop(writer);
    out
}

/// The strip above a panel: *word* ("Before" or "After") in dark grey Hershey strokes from
/// `haecceity::presentation::text::glyph`, about 1/30 of the panel width tall.
fn label_strip(word: &str, w: usize, strip_h: usize) -> Vec<[f64; 3]> {
    let mut rgb = vec![[1.0; 3]; w * strip_h];
    if strip_h == 0 {
        return rgb;
    }
    let text_h = w as f64 / 30.0;
    let scale = text_h / 21.0;
    let mut pen = 0.0;
    let mut strokes = Vec::new();
    let (mut lo_x, mut hi_x) = (f64::INFINITY, f64::NEG_INFINITY);
    for c in word.chars() {
        if let Some((advance, lines)) = haecceity::presentation::text::glyph(c) {
            for line in lines {
                let pts: Vec<[f64; 2]> = line
                    .into_iter()
                    .map(|[x, y]| {
                        let sx = (pen + x) * scale;
                        lo_x = lo_x.min(sx);
                        hi_x = hi_x.max(sx);
                        [sx, y * scale]
                    })
                    .collect();
                strokes.push(pts);
            }
            pen += advance;
        }
    }
    if !lo_x.is_finite() {
        return rgb;
    }
    let x0 = w as f64 / 2.0 - (lo_x + hi_x) / 2.0;
    let y_base = (strip_h as f64 + text_h) / 2.0;
    let brush = ((text_h / 14.0).round() as isize).max(2);
    let half = brush / 2;
    for line in &strokes {
        for seg in line.windows(2) {
            let a = [x0 + seg[0][0], y_base - seg[0][1]];
            let b = [x0 + seg[1][0], y_base - seg[1][1]];
            let steps = ((b[0] - a[0]).hypot(b[1] - a[1]).ceil() as usize * 2).max(1);
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let px = (a[0] + (b[0] - a[0]) * t).round() as isize - half;
                let py = (a[1] + (b[1] - a[1]) * t).round() as isize - half;
                for dy in 0..brush {
                    for dx in 0..brush {
                        let (x, y) = (px + dx, py + dy);
                        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < strip_h {
                            rgb[y as usize * w + x as usize] = [0.22, 0.22, 0.22];
                        }
                    }
                }
            }
        }
    }
    rgb
}

/// Before and After panels rendered from one isometric camera, separated by a `width / 76`
/// white gap, as an RGB PNG *width* pixels wide (`1..=MAX_PICTURE_WIDTH`).
fn render_panels(panels: [Panel<'_>; 2], in_front: bool, width: u32) -> Vec<u8> {
    let width = width.clamp(1, MAX_PICTURE_WIDTH) as usize;
    let gap = width / 76;
    let panel = (width - gap) / 2;
    if panel == 0 {
        return encode_png(1, 1, &[255, 255, 255]);
    }
    let toward = norm([1.0, -1.0, 1.0]);
    let right = norm(cross([0.0, 0.0, 1.0], toward));
    let up = cross(toward, right);
    let light = norm([0.4, -0.8, 1.0]);
    // What each panel covers: its faces and callouts, or its edges when it has neither (faces
    // that could not be meshed).
    let extents = panels.each_ref().map(|panel| {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut cover = |p: [f64; 3]| {
            let q = [dot(p, right), dot(p, up)];
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        };
        let drawn = panel.solid.iter().chain(panel.ghost);
        drawn.for_each(|(t, _)| t.iter().for_each(|&p| cover(p)));
        panel
            .graphics
            .iter()
            .for_each(|g| g.points().for_each(|&p| cover(p)));
        if panel.solid.is_empty() && panel.ghost.is_empty() && panel.graphics.is_empty() {
            panel.edges.iter().flatten().for_each(|&p| cover(p));
        }
        (lo, hi)
    });
    let [(a, b), (c, d)] = extents;
    let (mut lo, mut hi) = (
        [a[0].min(c[0]), a[1].min(c[1])],
        [b[0].max(d[0]), b[1].max(d[1])],
    );
    if !lo[0].is_finite() {
        (lo, hi) = ([0.0; 2], [0.0; 2]);
    }
    let strip_out = if panel < 15 { 0 } else { panel / 15 + 2 };
    let strip_h = strip_out * 2;
    let w = panel * 2;
    // Each drawing is no taller than twice its width (its label strip is above it): a long thin
    // part standing up is drawn smaller rather than in a towering buffer.
    let (dx, dy) = ((hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9));
    let scale = ((w as f64 * 0.9) / dx).min((w as f64 * 2.0 * 0.9) / dy);
    let h = ((dy * scale) / 0.9).ceil().max(1.0) as usize + 2;
    let camera = Camera {
        toward,
        right,
        up,
        light,
        scale,
        ox: (w as f64 - (hi[0] - lo[0]) * scale) / 2.0 - lo[0] * scale,
        oy: h as f64 * 0.05 + hi[1] * scale,
        w,
        h,
    };
    let draw_out = h / 2;
    let oh = strip_out + draw_out;
    let mut bytes = vec![255u8; width * oh * 3];
    let mut blit = |src: &[[f64; 3]], rows: usize, x_off: usize, y_off: usize| {
        for y in 0..rows {
            for x in 0..panel {
                let quad = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .map(|(dx, dy)| src[(2 * y + dy) * w + 2 * x + dx]);
                let dst = ((y_off + y) * width + x_off + x) * 3;
                for k in 0..3 {
                    let mean = quad.iter().map(|p| p[k]).sum::<f64>() / 4.0;
                    bytes[dst + k] = (mean * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    };
    for (p, (lo, hi), x_off, word) in [
        (&panels[0], extents[0], 0, "Before"),
        (&panels[1], extents[1], width - panel, "After"),
    ] {
        // From the panel's own size, so that what the other one covers cannot hide anything here.
        let allowance = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(0.0) * 0.004;
        let strip = label_strip(word, w, strip_h);
        blit(&strip, strip_out, x_off, 0);
        let drawn = render_with_pmi(
            p.solid, p.ghost, p.edges, p.graphics, in_front, allowance, &camera,
        );
        blit(&drawn, draw_out, x_off, strip_out);
    }
    encode_png(width as u32, oh as u32, &bytes)
}

/// A z-buffered isometric rendering (looking along −(1, −1, 1), z up), 2× supersampled, of one
/// panel under *camera*. The ghost is drawn over everything, or, *in_front*, only where it is in
/// front of the solid (not where a solid face lies on it), by more than *allowance*.
#[allow(clippy::too_many_arguments)]
fn render_with_pmi(
    solid: &[Triangle],
    ghost: &[Triangle],
    edges: &[Vec<[f64; 3]>],
    graphics: &[pmi_picture::Graphic],
    in_front: bool,
    allowance: f64,
    camera: &Camera,
) -> Vec<[f64; 3]> {
    let Camera {
        toward,
        right,
        up,
        light,
        scale,
        ox,
        oy,
        w,
        h,
    } = *camera;
    let screen = |p: [f64; 3]| -> [f64; 3] {
        [
            ox + dot(p, right) * scale,
            oy - dot(p, up) * scale,
            dot(p, toward),
        ]
    };
    let mut rgb = vec![[1.0f64; 3]; w * h];
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    let fill = |tri: &[[f64; 3]; 3],
                c: [f64; 3],
                alpha: f64,
                test: bool,
                behind: Option<f64>,
                shaded: bool,
                rgb: &mut Vec<[f64; 3]>,
                depth: &mut Vec<f64>| {
        let n = norm(cross(
            [
                tri[1][0] - tri[0][0],
                tri[1][1] - tri[0][1],
                tri[1][2] - tri[0][2],
            ],
            [
                tri[2][0] - tri[0][0],
                tri[2][1] - tri[0][1],
                tri[2][2] - tri[0][2],
            ],
        ));
        let n = if dot(n, toward) < 0.0 {
            n.map(|x| -x)
        } else {
            n
        };
        let shade = 0.45 + 0.55 * dot(n, light).max(0.0);
        let c = if shaded {
            c.map(|x| (x * shade).min(1.0))
        } else {
            c
        };
        let s = tri.map(screen);
        let (x0, x1) = (
            s.iter()
                .map(|p| p[0])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize,
            (s.iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil() as usize)
                .min(w - 1),
        );
        let (y0, y1) = (
            s.iter()
                .map(|p| p[1])
                .fold(f64::INFINITY, f64::min)
                .floor()
                .max(0.0) as usize,
            (s.iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil() as usize)
                .min(h - 1),
        );
        let area =
            (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[2][0] - s[0][0]) * (s[1][1] - s[0][1]);
        if area.abs() < 1e-12 {
            return;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let b0 = ((s[1][0] - px) * (s[2][1] - py) - (s[2][0] - px) * (s[1][1] - py)) / area;
                let b1 = ((s[2][0] - px) * (s[0][1] - py) - (s[0][0] - px) * (s[2][1] - py)) / area;
                let b2 = 1.0 - b0 - b1;
                if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                    continue;
                }
                let z = b0 * s[0][2] + b1 * s[1][2] + b2 * s[2][2];
                let i = y * w + x;
                if behind.is_some_and(|allowance| z <= depth[i] + allowance) {
                    continue;
                }
                if test {
                    if z <= depth[i] {
                        continue;
                    }
                    depth[i] = z;
                }
                rgb[i] = [0, 1, 2].map(|k| rgb[i][k] * (1.0 - alpha) + c[k] * alpha);
            }
        }
    };
    for (t, c) in solid {
        fill(t, *c, 1.0, true, None, true, &mut rgb, &mut depth);
    }
    // The edges, where they are not behind a face (a little depth allowance for the face they
    // bound).
    for e in edges {
        for seg in e.windows(2) {
            let (a, b) = (screen(seg[0]), screen(seg[1]));
            let steps = ((b[0] - a[0]).hypot(b[1] - a[1]).ceil() as usize).max(1);
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let p = [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (x, y) = (p[0] as usize + dx, p[1] as usize + dy);
                    if x < w && y < h && p[2] + allowance >= depth[y * w + x] {
                        rgb[y * w + x] = [0.2, 0.2, 0.2];
                    }
                }
            }
        }
    }
    for (t, c) in ghost {
        fill(
            t,
            *c,
            0.45,
            false,
            in_front.then_some(allowance),
            true,
            &mut rgb,
            &mut depth,
        );
    }
    // PMI is an overlay, including leaders hidden by the solid. No layout or glyph
    // synthesis: these are exactly the compared presentation's strokes and fills.
    for graphic in graphics {
        for triangle in &graphic.triangles {
            fill(
                triangle,
                graphic.colour,
                graphic.alpha,
                false,
                None,
                false,
                &mut rgb,
                &mut depth,
            );
        }
        // Blend each covered pixel once, including shared polyline endpoints.
        let mut covered = BTreeSet::new();
        for line in &graphic.polylines {
            for segment in line.windows(2) {
                let (a, b) = (screen(segment[0]), screen(segment[1]));
                let steps = ((b[0] - a[0]).hypot(b[1] - a[1]).ceil() as usize).max(1);
                for k in 0..=steps {
                    let t = k as f64 / steps as f64;
                    let x = (a[0] + (b[0] - a[0]) * t).floor() as isize;
                    let y = (a[1] + (b[1] - a[1]) * t).floor() as isize;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (x, y) = (x + dx, y + dy);
                        if x >= 0 && y >= 0 && x < w as isize && y < h as isize {
                            covered.insert(y as usize * w + x as usize);
                        }
                    }
                }
            }
        }
        for i in covered {
            rgb[i] = [0, 1, 2]
                .map(|k| rgb[i][k] * (1.0 - graphic.alpha) + graphic.colour[k] * graphic.alpha);
        }
    }
    rgb
}

/// [`Revised::verdict`]. A requirement added, or only numbered differently, leaves the old file's
/// as they were.
fn verdict_of(check: &[Check], items: &[PmiItemChange]) -> &'static str {
    let altered = |c: &PmiItemChange| ["changed", "removed"].contains(&c.class.as_str());
    if check.is_empty() && !items.iter().any(altered) {
        "ok"
    } else {
        "decide"
    }
}

/// A verdict's mark: ✅ ok, ⚠️ decide, ❌ problems.
fn mark(verdict: &str) -> &'static str {
    match verdict {
        "ok" => "✅",
        "decide" => "⚠️",
        _ => "❌",
    }
}

#[cfg(test)]
mod tests;
