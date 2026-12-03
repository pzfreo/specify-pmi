// #391: a dimension a file states is a general dimension by its form, whoever wrote the file: the scene
// marks it `general` (so the "General dimensions" box governs it) exactly where the Characteristics table
// folds it under the general tolerance. One rule (the engine's `existing::under_general_tolerance` and the
// table's in characteristics.ts), held together here so the two cannot drift.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { pathToFileURL } from 'node:url';
import { requireEngine } from './engine-path.mjs';
import { drawnFromScene } from '../src/specify/drawn.ts';
import { characteristics } from '../src/specify/characteristics.ts';

const { modulePath, wasmPath } = requireEngine();
const wasm = await import(pathToFileURL(modulePath).href);
await wasm.default({ module_or_path: readFileSync(wasmPath) });

// The scene links a dimension to the faces it runs between; the table row to the faces it measures, among them.
const within = (row, link) => row.every((f) => link.includes(f));
// One scene link per table row, each row's faces among its link's (a bipartite matching: rows can share faces).
const matched = (table, scene) => {
  if (table.length !== scene.length) return false;
  const owner = new Array(scene.length).fill(-1);
  const take = (r, seen) => scene.some((link, l) => {
    if (seen.has(l) || !within(table[r], link)) return false;
    seen.add(l);
    if (owner[l] < 0 || take(owner[l], seen)) { owner[l] = r; return true; }
    return false;
  });
  return table.every((_, r) => take(r, new Set()));
};

// Each file's own PMI as it opens: the scene's general dimensions and the table's, by their faces.
function both(path) {
  const bytes = gunzipSync(readFileSync(path));
  const engine = new wasm.IntentEngine(path, bytes);
  try {
    const { analysis } = JSON.parse(engine.snapshot());
    const read = drawnFromScene(JSON.parse(wasm.pmiScene(bytes)));
    assert.ok(read.ok, read.reason);
    const scene = Object.entries(read.value.links)
      .filter(([, l]) => l.status === 'stated' && l.general && l.faces?.length)
      .map(([, l]) => l.faces);
    const table = characteristics(null, analysis, new Map())
      .filter((r) => r.source.startsWith('general:existing:')).map((r) => r.faces);
    return { scene, table };
  } finally {
    engine.free();
  }
}

test('a file\'s dimensions with a nominal alone are general dimensions in the scene where the table says so (#391)', () => {
  for (const path of [
    'test/fixtures/19-spindle-semantic-links-only.step.gz',
    'test/fixtures/spindle_pmi_after.step.gz',
    'test/fixtures/enclosure_base_pmi_after.step.gz',
    'test/fixtures/cast_bearing_unit_after.step.gz',
    'test/fixtures/gramil_shaft_after.step.gz',
  ]) {
    const { scene, table } = both(path);
    assert.ok(matched(table, scene), `${path}: table ${JSON.stringify(table)}, scene ${JSON.stringify(scene)}`);
  }
});

test('the spindle saved by an earlier Specify: the eight dimensions it states under ISO 2768-m are general dimensions (#391)', () => {
  // The panel's "10 dimensions under ISO 2768-m" are these eight the file states and two Specify plans.
  const { scene, table } = both('test/fixtures/19-spindle-semantic-links-only.step.gz');
  assert.equal(table.length, 8);
  assert.equal(scene.length, 8);
});
