import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import ts from 'typescript';

const directory = resolve('.verification/comments');
mkdirSync(directory, { recursive: true });
const source = readFileSync(
  'typescript/oryc-desktop-ui/src/lib/pdf/comments.ts',
  'utf8',
);
const output = ts.transpileModule(source, {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
  },
}).outputText;
writeFileSync(`${directory}/pdf-comments.mjs`, output);

const {
  percentRectToScreenInsets,
  screenPercentToUnrotated,
  unionPercentRects,
  mergeScreenLineRects,
  clientRectToUnrotatedPercentRect,
} = await import(pathToFileURL(`${directory}/pdf-comments.mjs`));

test('screen percent <-> unrotated PDF percent round-trips for all rotations', () => {
  const sample = { left: 14, top: 22, width: 31, height: 18 };
  for (const rotation of [0, 90, 180, 270, 450, -90]) {
    const unrotated = screenPercentToUnrotated(
      sample.left,
      sample.top,
      sample.width,
      sample.height,
      rotation,
    );
    const [left, top, width, height] = percentRectToScreenInsets(
      unrotated,
      rotation,
    );
    assert.ok(Math.abs(left - sample.left) < 1e-6);
    assert.ok(Math.abs(top - sample.top) < 1e-6);
    assert.ok(Math.abs(width - sample.width) < 1e-6);
    assert.ok(Math.abs(height - sample.height) < 1e-6);
  }
});

test('mergeScreenLineRects consolidates inline spans and preserves distinct lines', () => {
  const merged = mergeScreenLineRects([
    { left: 100, top: 20, right: 140, bottom: 34 },
    { left: 142, top: 21, right: 190, bottom: 35 },
    { left: 100, top: 44, right: 170, bottom: 58 },
    { left: 10, top: 10, right: 10, bottom: 15 }, // zero width ignored
  ]);
  assert.deepEqual(merged, [
    { left: 100, top: 20, right: 190, bottom: 35 },
    { left: 100, top: 44, right: 170, bottom: 58 },
  ]);
});

test('clientRectToUnrotatedPercentRect clamps to page bounds and unions cleanly', () => {
  const pageBounds = { left: 100, top: 200, width: 400, height: 500 };
  const first = clientRectToUnrotatedPercentRect(
    { left: 80, top: 250, right: 300, bottom: 300 },
    pageBounds,
    0,
  );
  const second = clientRectToUnrotatedPercentRect(
    { left: 140, top: 350, right: 520, bottom: 450 },
    pageBounds,
    0,
  );
  assert.deepEqual(first, { x: 0, y: 10, width: 50, height: 10 });
  assert.deepEqual(second, { x: 10, y: 30, width: 90, height: 20 });
  assert.deepEqual(unionPercentRects([first, second]), {
    x: 0,
    y: 10,
    width: 100,
    height: 40,
  });
});
