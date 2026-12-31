# Comparing revisions: `specify-pmi diff`

```bash
specify-pmi diff old.step new.step [--title TITLE] [--part N] [--pmi-scenes] [--face-map] [--viewer URL] -o DIR
```

`diff` compares two revisions of a part, or of an assembly part by part (see
[Assemblies](#assemblies)). It reports what changed in words a person can check
against the model, draws the change, and lists the requirements added, removed and changed
between the two files, per feature, with their characteristic numbers where they have one. It is how a requirement
change is reviewed in a pull request: between the old and new annotated files.
The [STEP diff action](../step-diff/README.md) runs it on pull requests.

**It reads only the PMI in the two files** ([ADR P11](https://github.com/pzfreo/draftwright-project/blob/main/adr/P11-the-file-is-the-only-copy.md)):
each file's requirements are read as any file's are, whoever wrote them. Answers a file
stores are never read to pair requirements, so the same ones pair the same way with or without
them (they can affect the items' `pmiScene` ids and statuses, and which new features are listed
with nothing stated);
`diff` takes no answers and writes none. Carrying requirements to a new revision is `carry`'s
([carry.md](carry.md)).

## What it writes

| File | What it holds |
| --- | --- |
| `report.md` | The review in Markdown, headed `TITLE` (by default the new file's name), written to be posted as a pull request comment. |
| `model.png` | Before and After panels of the part (or assembly), drawn isometrically from one camera. |
| `report.json` | All of it as data: the verdict, summary, changed features, measures, PMI changes and requirements to check. |

It also prints `{"verdict", "summary"}` to stdout. The summary counts the
changes and names each requirement that needs checking, for example "1 requirement needs checking: Ø6 × 10 through hole moved
X −15, so its ⌀6 requirement may no longer fit."

The STEP diff action includes the prose report, never a JSON payload.

## How the parts are matched

quiddity's correspondence matches the two parts face by face. It finds the motion that takes
the old part onto the new one, so a part moved or rotated as a whole still matches. A revision changed
nearly everywhere (a plate made thicker) is aligned from what survived it: cylinder axes with
unchanged radii, a hole pattern's axis, planes with neighbours of the same kinds. When too
few of these agree on one motion, the parts are compared where they lie, unaligned. Each feature of
the old part (a hole, a pattern, a boss, a slot, a fillet) is then:

- **unchanged:** the same feature, perhaps with renumbered faces;
- **adapted:** the same feature, resized or moved;
- **orphaned:** gone;
- **ambiguous:** after the motion, it is as near several features that look alike (no motion
  was found to tell them apart, or they changed together), or several features have become one;
- **new:** in the new part only.

**A symmetric part is matched in the file's frame.** When the old part fits the new one as well
with another rigid motion as with the one taken (a plate symmetric about its centre, which fits
turned 180° as well as it lies), the motion nearest the identity is taken: no motion at all
when the part fits as it stands. The file's frame is evidence, since CAD exports seldom turn a
part, so the tie is not asked; requirements then follow the faces in that frame. The report
says so, visibly: "Matched in the file's frame; a 180° turn about Z fits equally." (or "Matched
by the motion nearest the file's frame (turned 90° about Z); …" when the part moved too), and
`report.json` adds `frame_tie`: `{motion, alternative, note}`, the motion taken (`null` for
none), the other in words (`null` when no turn names it: "another rigid motion") and the sentence. The verdict is unchanged by it: a tie alone is
`ok`. A turned part's free turn about its own axis is no tie and is not reported. Features that
remain alike after the motion is chosen are still `ambiguous`, as above.

## Edges and faces that couldn't be read

Where a file has an open edge whose curve can't be read, a straight line stands in for it, and what
is compared beside it can be wrong, also when nothing is reported as changed. `report.json` then has
`unread`, sentences that name the edges and say which revision has them; in an assembly each part
has its own, also one that is unchanged, added or removed. The Markdown, the command line's stderr
and the app show them. The verdict doesn't count them.

A part with a face that can't be read can't be compared, and `diff` stops, naming every such face.
In an assembly, a part that is only added or removed isn't compared, so its faces are named in
`unread` instead.

## Checking the matching against your own

A program that follows faces from one revision to the next itself can ask for the matching behind
the report and compare the two (#229). The report then has three more members:

```json
"face_map": {"0": 0, "1": [1, 3], "7": null},
"new_faces": [7, 12],
"alignment": {
  "unit": "mm",
  "rotation": [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  "translation": [-3, 0, 0],
  "one_of_several": true,
  "alternatives": [{"rotation": [[-1, 0, 0], [0, -1, 0], [0, 0, 1]], "translation": [3, 0, 0]}]
}
```

- **`face_map`** has every face of the old part, those of no feature included: the new face it
  was matched to, unchanged or changed; `null` when it is gone; or a list of the new faces it could
  be when that can't be told (a list even when it has one entry).
- **`new_faces`** are the new part's other faces: the ones `face_map` names nowhere, neither as a
  match nor as a candidate.
- **`alignment`** is the motion the parts were matched under, `new = rotation × old + translation`,
  the rotation by rows. It is always a turn and a move, never a reflection. It is `null` when
  no motion was found; the faces were then matched without one.
  - **Units:** millimetres, whatever units the files are in, because the two files can have
    different ones. To take a point from the old file's units to the new file's, with each file's
    millimetres per unit (25.4 for inches): `new = (rotation × (old × mm_old) + translation) / mm_new`.
    Between two inch files the translation in inches is `translation / 25.4`.
  - **Frame:** each part's own. Where an assembly places the part is not in it.
  - **`one_of_several`** says that quiddity found other motions that fit as well, as on a symmetric
    part. The one taken is the one nearest the file's frame, and **`face_map` follows it**: a plate
    with two like holes, turned 180° and saved, has each hole matched to the one now in its place, so
    the two are swapped. Another program that follows the turn is not wrong.
  - **`alternatives`** are the others found, each a whole motion old to new like the one taken
    (`frame_tie`'s `alternative` is the turn relative to the one taken). **Don't take the list for
    every motion that fits.** A plain hexagonal prism fits twelve ways and three others are listed; a
    plate made longer fits as well with either end kept, and only turned versions of the second are
    listed. Nor does `one_of_several` `false` prove that no other fits. To accept a motion that is not
    listed, check it against the faces.
  - **`more_alternatives`** is `true` when more are certain to fit than are listed: at most 24 are
    listed, and a free turn stands for any number of them. It is left out otherwise.
  - **`axis`** (`{point, direction}`, on the new part, in mm) is there when both parts are bodies of
    revolution: any turn about that line fits as well, and moves no face. `frame_tie` is never given
    for such a part, even when it also fits turned end for end, which does swap faces; that turn is
    in `alternatives`.

Ask with `--face-map` on the command line, `diff(..., face_map=True)` in Python,
`DiffOptions { face_map: true, ..Default::default() }` in Rust, a last argument `true` to WASM's
`diff`, or `"face_map": true` in the MCP `diff` tool. In an assembly each part in both files has
its own, in its own `report`. They are left out unless asked for, because there is an entry for
each face, and the rest of the report is the same either way.

## What the report says

- **The verdict:**
  - ✅ `ok`: no requirement needs checking and none was changed or removed. A requirement that was
    added, or only got another characteristic number, is `ok`.
  - ⚠️ `decide`: a requirement the new file states is on a feature that moved or changed size,
    or rests on a face that changed (see "Requirements to check"), or a requirement of the old
    file is changed or removed (see "PMI"). Where a feature moved or changed size, that includes
    a requirement only the new file states; where features were joined or split, only one the old
    file states too.
- **The summary** counts the changes by family ("2 holes changed, 8 rounds and surfaces with
  them"). Fillets, blends, chamfers and freeform surfaces that change along with another
  feature are counted after it. Features that don't pair one to one are counted too: "2 holes
  became 1", "1 hole became 2", or "4 holes can't be matched one to one". It says "No feature
  changed" only when nothing is listed under "What changed". What else changed is said with it:
  - Faces no feature explains are counted: "1 hole moved, 1 other face moved", or "No feature
    changed, but 1 face moved." Faces that only grew or shrank because a neighbour moved aren't.
  - Faces that only divide the same planes otherwise are called that: "No feature changed; the
    faces are divided differently, volume and surface area are the same."
  - If nothing is listed but the part's bounding box, volume or surface area changed, it says so:
    "No feature changed, but the bounding box did (Z +0.65 mm)."
  - "Same geometry." means that no face changed: sizes agree to a millionth and positions to a
    hundred-thousandth of the part's size, about 0.001 mm on a 100 mm part. "Moved as a whole" is
    added when the part lies elsewhere in its own frame; where a file places the part isn't
    compared.
  - **Free-form faces are compared by area and mean direction, so a small change of their shape can
    be missed.** So can a new outline of an open sheet, a face of no solid. A part that has either is
    therefore called "Same geometry" only when both files describe it exactly alike, to the last
    digit.
- **The measures** are the volume, surface area, bounding box and face count, before and after.
- **What changed** groups the features that changed in the same way. Each one is named as a
  drawing names it, with its size ("2× Ø5 × 30 through holes", "R1 fillet", "10 thick plate").
  Then it's placed so a person can find it:
  - on a side of the part ("on the −Y side"), or through it along an axis;
  - in a host feature ("in the Ø70 boss around the Ø45 hole"), with offsets from that
    feature's axis;
  - or, otherwise, from a nearby larger hole's axis, or from a corner of the part ("from the −X,
    −Y corner").

  Then it says what changed: a size ("depth 11 → 13; diameter 10 → 9"), a move along the
  part's axes ("moved Z +2"), "reshaped" for a freeform surface, or "removed". A move along a
  feature's own axis isn't reported when its depth or height changed, since that move is the
  change in length. A move component of a tenth of the largest one or less is left out.
  A feature has moved only when its faces have: a hole cut into a wall, or a pattern's holes
  resized, shifts the centroid of the body or pattern, but its faces stay where they were, so
  it is not reported (the cut hole and the resized holes are). Where no alignment was found,
  an unchanged feature whose faces are displaced in the parts' own frames is reported moved, its offset
  including any rigid motion of the part, as for faces below.
- **New in this revision with nothing stated** is a line of information: the features new in
  the new part (no counterpart in the old one) with neither PMI nor a stored decision on
  their faces, as
  "What changed" names them ("New in this revision with nothing stated: 1.5 × 45° chamfer.").
  A feature has something stated when any requirement in the new file is on one of its faces or
  is measured from one (a datum reference aside); a part-level requirement, such as a general
  tolerance, states nothing on a feature. It never changes the verdict or "Requirements to
  check". `report.json` gives each as `new_unstated`: `{feature, what}`, the feature's id on the
  new part (as in `features`) and its words; the field is left out when there are none.
- **Other faces** lists the changes to faces that no feature above explains: a block face or
  a sharp-cornered pocket wall pushed 5 mm, say, which no hole, fillet or other recognised
  feature holds. Each is a face the matching found changed (`adapted`), gone (`orphaned`),
  new, or can't place (`ambiguous`), with what is needed to see the change: a plane's normal
  and its signed move along it ("moved 5 mm outward"), a cylinder's radius and axis move, and
  the area before and after.
  - Where the matching found how the part moved between the revisions, positions are compared
    where the part is now, so a part that moved as a whole does not read as every face moved.
  - Where it found none (a part with too few features to anchor it), each face is compared in
    the parts' own frames and a displaced one is `moved`; its offset then includes any rigid
    motion of the part.
  - A face a feature above covers is not listed again. Nor is the context of one: a face whose
    area changed (and nothing else) beside a face a feature holds, or a new or removed face all
    of whose neighbours a feature holds (a counterbore's floor). `context_faces` counts them.
    `unchanged_faces` can include faces a feature holds, so the counts need not add up to the
    part's faces.
  - Faces that moved or changed shape come first. In the picture they are orange (their old
    place red), as feature faces are.
  - In `report.json` these are `other_faces` (`class`, `old`, `new`, `kind`, `normal`, `offset`,
    `tilt`, `radius`, `axis_move`, `area`, `at`), `unchanged_faces` and `context_faces`.
- **Ambiguous features** say what happened:
  - "are now one": several features merged into one;
  - "is now split in N": one feature split into several;
  - "still there, but alike…": the features remain, but which is which can't be told.
- **Requirements to check** are the new file's requirements on a feature that moved or changed
  size: a fit or a clearance chosen for the old size may be wrong for the new one. One line
  names a feature's change once, with each of its requirements as the PMI list names it. A
  location is listed when its feature moved, not when it only changed size. `report.json`'s
  `check` gives each as `{number, id, requirement, feature, changes}`, or for a face as below.
  - **A face that changed** lists the requirements on it, measured from it, or citing a datum on
    it (#408), one line per face. Only requirements in both files count, each once: not again when
    its feature is listed above, and under the first changed face it rests on: `face 4 (datum A) moved 2 mm outward, so #1 A (on
    it), #2 ∥ 0.05 A (cites A) may no longer fit`. A face changed when it moved or turned, is
    gone, can't be told, or became another kind of surface; a radius alone is its feature's
    size, listed above. A face only trimmed or extended (the same surface, another boundary)
    counts only where a datum is on it, with its area before and after: the datum then locates
    the part by a different face. These entries have no `feature`; their `face` is `{old, new,
    datums, change, how}`: the old face, what it became (its candidates where that can't be
    told, none where it is gone), the datums on it, the change in words, and how the requirement
    rests on it.
- **PMI** compares the requirements the two files state as `haecceity.pmi/1`: each old
  requirement is paired with a new one through the face matching and its kind, and listed `added`, `removed`, `changed` or `renumbered`, with its characteristic number where it
  has one. Each file is
  read alone and paired without reading stored answers; the items then take each file's
  `pmiScene` ids and statuses, as the editor shows them. Pairing by kind alone, the last
  resort for requirements whose faces cannot be followed, never pairs requirements whose faces
  or references are found elsewhere on the new part. A datum is its faces: one relettered on
  them is `changed`.
  - **A change of limits** on the same feature and kind (H7 → H8, ⏥ 0.05 → 0.02) is `changed`,
    with both values and the same number.
  - **A different measurement** (a hole located from another face) is the old requirement
    `removed` with its number and a new one `added` with a new number.

### PMI requirements

Characteristic numbers drive pairing when the new file continues the old file's number history:
the old file's numbered supports are read on the new part through the face matching, and the
new file's own history must continue that structural snapshot and high-water mark. Values,
thread classes and notation are outside that identity (For #96). Carried numbers match first,
then ids, corresponding faces and unique remaining kind; differently numbered items stay
distinct at the weaker stages. A removal is then `retired`: its number is never reused.

Two files numbered independently (each written afresh) reserve nothing: items match by id,
then corresponding faces with kind resolving multiple items on one support, then unique
remaining kind. A same-id match must not contradict known face correspondence. When some of
the old item's faces are gone, its surviving faces must map into the new item's, and none of
the new item's faces may be another old face's image: a removed hole's location does not pair
with the hole that took its face numbers. A pair whose number differs but whose requirement is
the same is `renumbered`; one that also changed is a single `changed` item whose `reason` names
the number change (`characteristic number #4 → #3`). A split can map one old face to several new faces. Ambiguous item matches stay
added/removed rather than choosing arbitrarily.

After exact faces and before unique remaining kind, dimensions can match through support
growth. Every mapped old face must remain in the new support; the dimension type and stated
source measurement role must agree. Location targets and references are checked separately,
preserving pitch endpoints and measuring planes. The match must be unique in both directions
among unmatched items. This keeps a pattern's existing pitches, bore diameter and locations
when counterbores add supporting faces, without letting a new counterbore diameter consume the
bore requirement. When the notation stays the same, these pairs
report `changed` with reason `support changed` (followed by `; characteristic number #a → #b`
when the pair was also renumbered).

Comparison uses haecceity's full semantic notation and frame cells, including
material and datum modifiers, diameter zones, fits, qualifiers and note text.
Semantic fields are compared too, including the datum system, basic flag and fit
class even when equal stated limits hide the class in the notation. Topology and
file-local support/unit identities are compared through their correspondence or
resolved meaning rather than their JSON ids. A semantic-only change carries a
`reason` even when its displayed text stays equal. Notes use their own semantic
wording (`pmiScene.specify[id].notation`), not the shared GENERAL NOTES graphic;
changing one note does not change the other requirements in that block. Thread manufacturing
notes use the same designation, class and depth/THRU wording as their drawing callout
(e.g. `M6×1-6H THRU`) on both sides. Other semantic-only attribute notes, including knurl
manufacturing attributes, show their named values instead of the fallback `note`.
Semantic-only knurls show their pattern and pitch; surface textures show their stated
parameters. Existing drawing wording remains authoritative when a callout is present.

What a file states of the whole part is compared as any requirement is: its material (with a
stated name or density), process, heat treatment, coating, finish, edges, general tolerances and
notes, the standards it applies and its default number of decimal places. Material, standards and
decimal places have no row of their own in `pmiScene.pmi`, so their items use the ids
`part.material` (linked to the notes block that states it), `standard:<document>` and `part.decimal_places`, and the kinds `material`,
`standard` and `decimal_places`. A document has one item listing the editions applied; another
document is another requirement, so replacing one is a removal and an addition. In `model.png` a
changed material colours the GENERAL NOTES block; standards and decimal places have no callout. The drawing's standard and units chosen in Specify
(`part.standard`, `part.units`) write no PMI, so a change to them is not listed.

A thread's own `thread manufacturing` attribute is compared as part of the thread,
giving one item for an added, removed or changed thread. Folding requires the attribute's
owner id to be that thread's id, identical face anchors and identical drawing wording
within each revision. Its semantic fields remain part of the comparison: a depth or
other manufacturing edit still changes the thread item even when the thread record
itself is unchanged. The item's `old` / `new` use each revision's drawing wording.
Notes with another owner, different faces or different wording, and notes without a
matching thread, remain separate items. Optional scenes retain all semantic records.

`report.json` adds `pmi.items`, an ordered list of changes:

```json
{"class":"changed","number":7,"id":"size:holes:9","kind":"dimension",
 "faces":{"old":[{"face":9}],"new":[{"face":9}]},
 "status":"stated","on":"⌀6.6 holes","old":"⌀6.6 H7","new":"⌀6.6 H8"}
```

Each item has `class` (`added`, `removed`, `changed`, or `renumbered`), optional
`number`, `id`, `kind`, `status`, `on` (feature words), and optional `old`, `new`
and `reason`. A numbered removal from a carried number history has
`reason: "retired"`; those numbers are never reused. Fresh numbers (no carried history, or two
independent histories) reserve nothing: a removal there is `removed` with its old number and no
`retired` reason, since the new file may give that number to another item. Renumbering is reported if detected, though ordinary editing preserves
numbers. A renumbering alone is not a change to the requirement: the summary counts it apart ("2
characteristic numbers changed (requirements unchanged)"), and Markdown lists it after the changes as `#25 ⏥ 0.05: unchanged; characteristic number
#22 → #25`. A new file written afresh numbers afresh, and its renumberings show here. Value and material-modifier edits keep the number and produce one `changed`
item per edited requirement, including direct STEP edits (For #95). Changes sort by
characteristic number, then unnumbered id. Markdown prints one line per change, for example:

```text
#7 ⌀6.6 H7 → ⌀6.6 H8 (4× ⌀6.6 holes)
#12 added: ⌖ ⌀0.1 Ⓜ A B C (hole pattern)
#5 retired: 50 (hole moved)
#15 removed: ⌀8 H11 (Ø8 × 10 through hole)
```

Paired items (`changed` and `renumbered`) include `old_id` **only when it differs
from `id`**. Use `old_id ?? id` for the old callout; removed items already use the
old `id`, and added items have no old identity. Every item includes
`faces: {"old": [{"face": meshIndex}], "new": [{"face": meshIndex}]}`. An absent
side or a part-level requirement has an empty array. These are sorted, unique
mesh face indices in each side's local frame, the same anchors as scene links;
they include semantic support even when no presentation graphic exists. Keeping
anchors on the item avoids requiring large scenes or making focus depend on ink.
Datum-system references do not add the datum's faces to the controlled feature.

Opt in to `report.pmi.scenes: {"old": PmiScene, "new": PmiScene}` using:

- Rust: `revision::diff_with_options(old, new, DiffOptions { scenes: true, ..Default::default() })`
  (also `revision::assembly::diff_with_options`). `revision::diff` keeps its default.
- CLI: `specify-pmi diff old.step new.step -o result --pmi-scenes`.
- WASM: `diff(oldName, oldBytes, newName, newBytes, title, true)`.
- Python: `api.diff(old, new, scenes=True)`.

Both documents have the `pmiScene` shape (`pmi`, `presentation`, `specify`). They
are each file's `pmiScene` comparison scene (its PMI with the editor's ids and statuses), in
current semantic notation, not potentially stale saved As Drawn ink. No additional scene
derivation is performed. Assembly
reports include the pair in each matched part's `report.pmi.scenes`.

Scenes are omitted by default because they can dominate report size. Opting in
only adds `pmi.scenes`; removing that property gives byte-identical serialized
report JSON to the default call. The other additive item fields above are always
available. The renderer retains only the changed presentation geometry from the
same scene pair even when JSON scenes are omitted.

In `model.png`, Before draws the old file's removed, changed and renumbered
callouts in solid red, and After draws changed/renumbered callouts orange, added
callouts green and removed old callouts as translucent red ghosts (45% opacity);
old callouts are transformed by the same alignment as old geometry. Unchanged
callouts are omitted. Haecceity's polylines and triangles are used as supplied,
including leaders and stroked text; there is no text layout or replacement of
missing glyph geometry. Shared graphic aliases (such as GENERAL NOTES) draw once
per file in each panel; in After, an added alias makes the shared block green. Geometry keeps
its change colours; a PMI-only part is grey in both panels. One camera covers
every drawn stroke and triangle across both panels. Callouts overlay the part so
their leaders remain visible.

The deprecated `pmi.stored`, `pmi.existing` and `pmi.existing_count` are gone (0.3.0): use
`items`.

WASM `diff` returns these items in `report.pmi.items` (and in each assembly part's
report), with ids and numbers suitable for highlighting `pmiScene` characteristics
in `/diff`. The Python package exposes `specify_pmi.api.diff(old, new,
*, title="Revision", part=None, scenes=False)`, returning `{report, markdown}` for the selected
part. It accepts paths or loaded part handles; paths accept a part index.

## The picture

`model.png` has two panels, **Before** and **After**, seen isometrically with Z up by one
camera (1824 px wide on the command line: two 900 px panels with a 24 px gap). Before draws
the old part in grey, placed by the matching motion (so a part that only moved as a whole looks
the same in both), with the faces that changed, moved or are gone in red. After draws the new part: changed faces orange, new faces green, faces that
can't be told apart purple, the rest grey, and gone or moved old faces over it in translucent
red. Changed and removed PMI callouts also appear in both panels; see
[PMI requirements](#pmi-requirements).

## Assemblies

A file of several parts, or of a part placed more than once, is compared as an assembly:

- **Parts are paired by name**, the product name in the STEP file (its product id when it has
  no name, else `part N`). Parts of the same name pair in file order, the second shown as
  `name (2)`. A renamed part is one removed and another added.
- **Each part in both files is compared on its own**, as a single part is, with the rest of the
  file consulted for its mates. Its status is `changed` when its comparison finds anything,
  else `quantity` when it is placed a different number of times, `moved` when an old placement
  has no new one at it, else `unchanged`. A part whose geometry turned or moved in its own
  frame is placed by its placement and that move together, so a plate turned end for end is
  `moved`; a move that lays the part on itself (a screw turned about its axis) is not counted.
  Parts in one file only are `added` or `removed`.
- **The verdict** is the worst of the changed parts'. The summary counts each status and names
  the parts when there are 5 or fewer: `2 parts changed (GRM-02 shaft, GRM-04 drive plate), 10
  unchanged.`
- **`report.md`** has the summary, the picture, a table of the parts that differ, and a section
  `#### name` for each changed part: that part's own report. With `--viewer URL` (the
  [/diff page](https://draftwright.io/diff)'s link for the two revisions), each section links to
  `URL&part=name`.
- **`model.png`** shows the whole assembly **Before** and **After** from one camera.
  - Before draws every old part where it was: removed parts, parts whose geometry changed and
    placements that went are red, the rest (a part with only PMI changes too) grey. Added parts aren't there yet.
  - After draws every new part where it is: changed, re-counted and moved parts orange, added
    parts green, the rest (a part with only PMI changes too) grey. The removed parts and the
    placements that went (a moved part's old place, a re-counted part's missing copy) are in
    translucent red where no part now lies over them.
- **Requirements** are each part's own, read from its PMI as a single part's are.
- **`report.json`** is `{verdict, summary, parts}`, each part `{name, status, old, new}` (which
  part of each file and how many times it is placed) and its `report` when it is in both.

`--part N` compares only part N of each file, as before: a single part's report. Both files must
have that part.
