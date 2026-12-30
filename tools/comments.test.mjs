import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import ts from 'typescript';

const directory = resolve('.verification/comments');
mkdirSync(directory, { recursive: true });

// Compiles one viewer module so that Node can import it.
async function load(name) {
  const source = readFileSync(
    `typescript/oryc-desktop-ui/src/lib/pdf/${name}.ts`,
    'utf8',
  );
  const output = ts.transpileModule(source, {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  }).outputText;
  writeFileSync(
    `${directory}/${name}.mjs`,
    output.replace(/from '\.\/(\w+)'/g, "from './$1.mjs'"),
  );
}
for (const name of ['margins', 'comments', 'anchor']) await load(name);

const {
  percentRectToScreenInsets,
  screenPercentToUnrotated,
  unionPercentRects,
  mergeScreenLineRects,
  clientRectToUnrotatedPercentRect,
} = await import(pathToFileURL(`${directory}/comments.mjs`));
const { indexPdfText, locateQuote } = await import(
  pathToFileURL(`${directory}/anchor.mjs`)
);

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

// Pages of plain lines, 20 units apart, each character 5 units wide.
const pdf = (...pages) =>
  indexPdfText(
    pages.map((lines) => ({
      width: 500,
      height: 500,
      runs: lines.map((text, line) => ({
        text,
        x: 50,
        y: 100 + line * 20,
        dx: 1,
        dy: 0,
        length: text.length * 5,
        size: 10,
        ascent: 0.8,
      })),
    })),
  );
const CLAIM = 'Latency grows linearly with load.';
const paragraph = ['Figure 2 shows the result.', CLAIM, 'The tail is slower.'];
// A comment as the viewer saves it for a selection of `CLAIM` on page 1.
const selected = () => {
  const placed = locateQuote(pdf(paragraph), {
    kind: 'pdf',
    page: 1,
    quote: CLAIM,
  });
  return {
    kind: 'pdf',
    page: 1,
    rect: placed.rect,
    rects: placed.rects,
    quote: CLAIM,
    prefix: 'Figure 2 shows the result.',
    suffix: 'The tail is slower.',
  };
};

test('a quote keeps its boxes while the text has not moved', () => {
  const anchor = selected();
  const placed = locateQuote(pdf(paragraph), anchor);
  assert.equal(placed.state, 'found');
  assert.deepEqual(placed.rects, anchor.rects);
  assert.equal(placed.rects.length, 1);
});

test('a quote is followed to another page', () => {
  const placed = locateQuote(pdf(['An added page.'], paragraph), selected());
  assert.equal(placed.state, 'found');
  assert.equal(placed.page, 2);
});

test('line breaks, hyphenation and ligatures do not hide a quote', () => {
  const rebuilt = pdf([
    'Figure 2 shows the result. Laten-',
    'cy grows linearly with load. The tail',
  ]);
  const placed = locateQuote(rebuilt, selected());
  assert.equal(placed.state, 'found');
  assert.equal(placed.rects.length, 2);
  const ligature = locateQuote(pdf(['the \ufb01rst run']), {
    kind: 'pdf',
    page: 1,
    quote: 'first run',
  });
  assert.equal(ligature.state, 'found');
});

test('rewritten text is reported missing', () => {
  const rebuilt = pdf(['Figure 2 shows the result.', 'Latency stays flat.']);
  assert.deepEqual(locateQuote(rebuilt, selected()), { state: 'missing' });
});

test('surrounding words pick between repeats, or nothing does', () => {
  const summary = ['Our main result.', CLAIM, 'We explain why next.'];
  const told = locateQuote(pdf(summary, paragraph), selected());
  assert.equal(told.state, 'found');
  assert.equal(told.page, 2);
  assert.deepEqual(locateQuote(pdf(summary, summary), selected()), {
    state: 'ambiguous',
    count: 2,
  });
});

test('a short quote is not followed into different surroundings', () => {
  const anchor = {
    kind: 'pdf',
    page: 1,
    rect: { x: 10, y: 20, width: 5, height: 2 },
    quote: 'load',
    prefix: 'linearly with',
    suffix: '.',
  };
  const elsewhere = pdf(['Nothing.'], ['A heavy load was applied']);
  assert.deepEqual(locateQuote(elsewhere, anchor), { state: 'missing' });
});

test('a comment with no saved boxes uses its page to choose', () => {
  const twice = pdf([CLAIM], [CLAIM]);
  const agent = { kind: 'pdf', page: 2, quote: CLAIM };
  assert.equal(locateQuote(twice, agent).page, 2);
  assert.equal(locateQuote(twice, { ...agent, page: 3 }).state, 'ambiguous');
});

test('line numbers and page numbers are left out of the search', () => {
  const run = (text, x, y) => ({
    text,
    x,
    y,
    dx: 1,
    dy: 0,
    length: text.length * 5,
    size: 10,
    ascent: 0.8,
  });
  const numbered = indexPdfText([
    {
      width: 500,
      height: 500,
      runs: [
        run('11', 20, 100),
        run('Latency grows linear-', 50, 100),
        run('12', 20, 120),
        run('ly with', 50, 120),
        run('13', 20, 140),
        run('load.', 50, 140),
        run('7', 250, 480),
      ],
    },
    { width: 500, height: 500, runs: [run('And then stops.', 50, 100)] },
  ]);
  const find = (quote) =>
    locateQuote(numbered, { kind: 'pdf', page: 1, quote });
  assert.equal(find(CLAIM).state, 'found');
  assert.equal(find('load. And then').state, 'found');
  // A quote saved with the numbers inside it still matches its own build.
  assert.equal(find('linear-12 ly with').state, 'found');
});
