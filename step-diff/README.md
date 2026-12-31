# STEP diff action

A pull request that changes a STEP file gets a comment saying what changed in the part, in
words a person can check against the model, with a Before and After picture coloured by what
changed. If the two files state requirements as PMI (tolerances, threads, datums,
notes), the comment also lists those added, removed and changed, and those to check because the
part changed under them.

![The comment on a thicker flange with smaller bolt holes](comment.png)

This is what the action writes with specify-pmi 0.6.0 for the files of
[pzfreo/step-diff-demo#2](https://github.com/pzfreo/step-diff-demo/pull/2), drawn as GitHub shows
it. The comment on that pull request itself comes from the Draftwright app, running an older
version, so its words differ. The [demo repository](https://github.com/pzfreo/step-diff-demo) has
the parts and pull requests to look at; it doesn't run this action.

## Adding it to a repository

1. Add `.github/workflows/step-diff.yml`:

   ```yaml
   name: STEP diff
   on:
     pull_request:
       paths: ['**.step', '**.stp', '**.STEP', '**.STP']
   permissions:
     contents: write       # the pictures, on the step-diff-images branch
     pull-requests: write  # the comment
   jobs:
     diff:
       runs-on: ubuntu-latest
       steps:
         - uses: pzfreo/specify-pmi/step-diff@main
   ```

2. Commit it to the default branch.

The next pull request that changes a STEP file gets the comment. Every later push to that pull
request rewrites the same comment, so there's only ever one. Nothing else is needed: no token, no
secret, no build. The action checks the repository out, downloads the specify-pmi release and
checks its checksum.

## Reading the comment

- **The summary line** counts what changed by family ("2 holes changed, 8 rounds and surfaces
  with them, 1 other face moved") or says "Same geometry.", then names any requirements that need
  checking. ✅ means no requirement needs checking and none was changed or removed; one that was
  only added keeps it. ⚠️ means a person
  should look: a requirement is on a feature or face that changed, or a requirement was changed or
  removed. An assembly takes the worst mark of its changed
  parts; a part added or removed is listed and doesn't change the mark.
- **The picture** shows the part **Before** and **After**, from the same viewpoint. In Before, the
  faces that changed, moved or are gone are red. In After, changed faces are orange, new faces are
  green and faces that can't be told apart from a matching one are purple, with the old part's
  faces that are gone or moved over it in translucent red.
- **Turn the part round in 3D:** in a public repository, the picture and the line under it link to
  [draftwright.io/diff](https://draftwright.io/diff). That page fetches the two revisions from
  GitHub, compares them in your browser, and shows the part coloured the same way, to turn round
  and zoom. The page compares the base with the
  pull request's own commit, and the comment compares it with the merged result, so the two can
  differ when the base branch has moved on. A private repository's comment has the picture only, because the page can't read its
  files.
- **The parts table**, for an assembly, lists the parts that differ: changed, added, removed,
  placed a different number of times, or moved, with a count of the rest. Each changed part
  then gets its own section, read as a part's comment is, with a link that opens that part on
  the /diff page.
- **The measures** are the volume, surface area, bounding box and face count, before and
  after.
- **What changed** names each feature as a drawing would ("2× Ø10 × 11 through holes") and
  places it so it can be found ("on the −Z side, at X 10.9, Y 28.4 from the −X, −Y corner"),
  then says what changed: "depth 11 → 13; diameter 10 → 9", "moved Z +2", "removed".
  A line of information follows when a new feature has neither PMI nor a saved decision on its
  faces: "New in
  this revision with nothing stated: 1.5 × 45° chamfer." It changes nothing else.
- **PMI** lists the requirements (dimensions, tolerances, datums, notes, material) the two STEP
  files state that were added, removed or changed, with their
  characteristic numbers where they have one.
- **Requirements to check** are the new file's requirements on a feature that moved or changed
  size, or that rest on a face that changed. A clearance hole that got smaller may no longer clear
  its bolt.

How `diff` matches the two parts and their requirements is in [docs/diff.md](../docs/diff.md).

## Requirements

The requirements are what each STEP file states as PMI: its tolerances, threads, datums and notes,
whoever wrote them. A file written by Specify, including one exported from the Specify
editor at [draftwright.io](https://draftwright.io), is read the same as any other. The annotated
STEP is the committed record; no answers file is read (ADR P11).

A part with no requirements still gets the comment: what changed, the picture and the measures.

## What it compares

- **Changed files:** each STEP file the pull request changes, as it would be once merged, is
  compared with the base branch's version.
- **New and removed files** are listed as new or removed parts.
- **Renames:** a renamed file is compared with its old path when the rename leaves it
  unchanged. Otherwise it's reported as one part removed and another added, because STEP
  files look too alike as text to pair by content.
- **Unreadable files:** a file Specify can't read gets its error in the comment, and the
  other files are still compared.
- **Assemblies:** a file of several parts, or of a part placed more than once, is compared part
  by part. Parts are paired by their names in the STEP file, so a renamed part shows as one
  removed and another added. The comment has the parts table (changed, added, removed, quantity
  changed and moved, plus a count of the unchanged), a section for each changed part, and a
  Before and After picture of the whole assembly. In Before, the parts whose shape changed, the
  parts removed, and the places parts have left are red. In After, parts changed in shape,
  re-counted or moved are orange, added parts green and what is gone translucent red. A part with
  only PMI changes is grey in both. In a public repository each changed part links to /diff with `&part=` to open it there.

## Options

```yaml
      - uses: pzfreo/specify-pmi/step-diff@main
        with:
          version: v0.6.0         # the specify-pmi release to run
          token: ${{ secrets.MY_TOKEN }}
```

- **`version`:** with the default, `@main` runs the newest of the last five specify-pmi releases
  that has a Linux build, release candidates included, and a release tag such as `@v0.6.0` runs that release.
  Pin a tag, or set `version`, to stop the comment changing when a new release comes out.
  `version` takes v0.3.0 or later: earlier releases have the files under another name.
- **`token`:** pushes the pictures and writes the comment. The default is the job's
  `github.token`, which needs the `permissions` above.

## Where things go

- **Pictures:** these are pushed to an orphan branch, `step-diff-images`, under
  `pr-<number>/<commit>/`, so the comment can show them. The branch shares no history with
  your code and can be deleted at any time; old comments then lose their pictures.
- **The comment:** it is found by a hidden `<!-- step-diff -->` marker at its start and
  rewritten on each push.

## From another web page

A CAD tool's own page can open the same 3D comparison with two files it already has: it opens
https://draftwright.io/diff and posts it the files, which are compared in the browser and
never uploaded. [HANDOFF.md](HANDOFF.md) gives the message and the few lines that send it.

## Limits

- **Runner:** it runs on `ubuntu-latest` (Linux x86_64).
- **Pull requests from forks** get a read-only token, so there the action can't push pictures or
  comment. It passes with a notice saying so.
- **Comment size:** a comment over 65,000 characters is cut to its first 60,000 bytes, to stay
  inside GitHub's limit; the whole report is in the job's log.

## Running the same comparison yourself

The action runs `specify-pmi diff`. The same report comes from the command line:

```bash
specify-pmi diff old.step new.step -o changes
```

`changes/` gets `report.md` (the comment), `model.png` (the picture) and `report.json`. An
assembly gives the same three files.
Installing the command line is described in [the README](../README.md#install-the-command-line).
