import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createRequire } from 'node:module';
import { spawnSync } from 'node:child_process';
import ts from 'typescript';

const directory = resolve('.verification/citations');
mkdirSync(directory, { recursive: true });
for (const module of ['reference-layout', 'citations']) {
  const source = readFileSync(
    `typescript/oryc-desktop-ui/src/lib/pdf/${module}.ts`,
    'utf8',
  );
  const output = ts
    .transpileModule(source, {
      compilerOptions: {
        target: ts.ScriptTarget.ES2022,
        module: ts.ModuleKind.ESNext,
      },
    })
    .outputText.replaceAll("'./reference-layout'", "'./reference-layout.mjs'");
  writeFileSync(`${directory}/${module}.mjs`, output);
}
const {
  reconstructLines,
  extractReference,
  labelsAt,
  numericGroups,
  matchNumericGroup,
  wrappedNumericGroups,
} = await import(pathToFileURL(`${directory}/reference-layout.mjs`));
const { CitationResolver } = await import(
  pathToFileURL(`${directory}/citations.mjs`)
);
const require = createRequire(
  resolve('typescript/oryc-desktop-ui/package.json'),
);
const pdfjs = await import(
  pathToFileURL(require.resolve('pdfjs-dist/legacy/build/pdf.mjs'))
);
const pdfRoot = resolve(require.resolve('pdfjs-dist/package.json'), '..');
const line = (text, x, y, width = 190) => ({ text, x, y, width, height: 12 });
function layout(fragments) {
  return {
    width: 612,
    height: 792,
    fragments,
    lines: reconstructLines(fragments),
  };
}

test('numeric groups expand ranges, mixed lists, and duplicates within a bounded size', () => {
  for (const dash of ['-', '–', '—', '−'])
    assert.deepEqual(numericGroups(`[1${dash}8]`)[0].labels, [
      '1',
      '2',
      '3',
      '4',
      '5',
      '6',
      '7',
      '8',
    ]);
  assert.deepEqual(numericGroups('[10, 44–46]')[0].labels, [
    '10',
    '44',
    '45',
    '46',
  ]);
  assert.deepEqual(numericGroups('[3, 5–7, 3]')[0].labels, [
    '3',
    '5',
    '6',
    '7',
  ]);
  for (const invalid of ['[8–1]', '[0–3]', '[1–999]', '[1,,3]', '[1234–1235]'])
    assert.deepEqual(numericGroups(invalid), []);
  assert.equal(numericGroups('[1–50]')[0].labels.length, 50);
});

test('matching adjacent bracket groups keeps a separate reference out of a mixed group', () => {
  const groups = numericGroups('Clusters [10, 44–46]. Bagua [47].');
  const links = ['10', '44', '46', '47'].map((label) => ({ label, id: label }));
  assert.deepEqual(matchNumericGroup(groups, links, '44').group.labels, [
    '10',
    '44',
    '45',
    '46',
  ]);
  assert.equal(matchNumericGroup(groups, links, '47'), undefined);
  assert.equal(matchNumericGroup(groups, links.slice(1), '44'), undefined);
});

test('wrapped groups join adjacent lines in the same column only', () => {
  assert.deepEqual(
    wrappedNumericGroups(
      layout([
        line('Text [28–', 72, 100),
        line('30] continues', 72, 114),
        line('Other column', 330, 100),
      ]),
    ).map((item) => item.group.labels),
    [['28', '29', '30']],
  );
  assert.equal(
    wrappedNumericGroups(
      layout([line('Text [28–', 72, 100), line('30] elsewhere', 330, 114)]),
    ).length,
    0,
  );
  assert.equal(
    wrappedNumericGroups(
      layout([
        line('Text [28–', 72, 100),
        line('unrelated', 72, 114),
        line('30] later', 72, 128),
      ]),
    ).length,
    0,
  );
});

test('a short right-column bibliography does not merge with body text or page-number fragments', () => {
  const page = layout([
    line('References', 330, 100, 100),
    line('Body text alongside the bibliography.', 72, 130, 235),
    line('More body text alongside it.', 72, 146, 235),
    line('[1]', 330, 130, 14),
    line('First author. Title.', 348, 130, 190),
    line('Proceedings, 2026.', 348, 146, 190),
    line('[2]', 330, 170, 14),
    line('Second author. Title.', 348, 170, 190),
    line('29.', 348, 186, 12),
    line('doi:10.example/abc.', 365, 186, 150),
  ]);
  assert.equal(
    extractReference(page, '1', 2).text,
    '[1] First author. Title.\nProceedings, 2026.',
  );
  assert.match(extractReference(page, '2', 2).text, /29\. doi/);
  assert.equal(
    page.lines.some((l) => l.label === '29'),
    false,
  );
});

const python = process.platform === 'win32' ? 'python' : 'python3';

test('PDF range endpoints expand to eight entries across pages and columns', async () => {
  const fixture = `${directory}/groups.pdf`;
  assert.equal(
    spawnSync(python, ['tools/make_fixture.py', fixture, '--groups']).status,
    0,
  );
  const task = pdfjs.getDocument({
    data: new Uint8Array(readFileSync(fixture)),
    standardFontDataUrl: `${pdfRoot}/standard_fonts/`,
  });
  const pdf = await task.promise;
  const resolver = new CitationResolver(pdf);
  try {
    const annotations = await (await pdf.getPage(1)).getAnnotations();
    const first = await resolver.inspect(1, annotations[4].id);
    const last = await resolver.inspect(1, annotations[5].id);
    assert.ok(first?.group);
    assert.equal(first.group.key, last.group.key);
    assert.deepEqual(
      first.group.entries.map((e) => e.label),
      ['1', '2', '3', '4', '5', '6', '7', '8'],
    );
    for (const entry of first.group.entries) {
      assert.ok(
        entry.destination,
        `reference ${entry.label} has a destination`,
      );
      assert.match(
        entry.reference.text,
        new RegExp(`Unique entry ${entry.label}`),
      );
      assert.doesNotMatch(entry.reference.text, /Body text/);
    }
    assert.equal(first.group.entries[1].reference.page, 5);
    assert.equal(first.group.entries[2].reference.page, 6);
    assert.equal(first.group.entries[1].destination[0], 4);
    const mixed = await resolver.inspect(1, annotations[6].id);
    assert.deepEqual(
      mixed.group.entries.map((e) => e.label),
      ['1', '4', '5', '6'],
    );
    const missing = await resolver.inspect(1, annotations[9].id);
    assert.deepEqual(
      missing.group.entries.map((e) => e.label),
      ['7', '8', '9'],
    );
    assert.equal(missing.group.entries[2].reference, undefined);
    assert.equal(missing.group.entries[2].destination, undefined);
    const wrappedFirst = await resolver.inspect(1, annotations[10].id);
    const wrappedLast = await resolver.inspect(1, annotations[11].id);
    assert.equal(wrappedFirst?.group?.key, wrappedLast?.group?.key);
    assert.deepEqual(
      wrappedFirst?.group?.entries.map((e) => e.label),
      ['2', '3', '4', '5', '6'],
    );
    assert.ok(
      wrappedFirst.group.entries.every(
        (entry) => entry.reference && entry.destination,
      ),
    );
    assert.equal(
      (await resolver.inspect(1, annotations[0].id)).group,
      undefined,
    );
  } finally {
    resolver.dispose();
    await task.destroy();
  }
});

test('two-column lines stay separate and the next entry bounds extraction', () => {
  const page = layout([
    line('References', 72, 100),
    line('[1] A. First title.', 72, 130),
    line('First continuation.', 90, 146),
    line('[2] B. Second title.', 72, 180),
    line('[4] D. Right column.', 330, 130),
    line('Right continuation.', 348, 146),
    line('[5] E. Next right.', 330, 180),
  ]);
  assert.equal(
    extractReference(page, '1', 2, { x: 72, y: 120 }).text,
    '[1] A. First title.\nFirst continuation.',
  );
  assert.equal(
    extractReference(page, '4', 2, { x: 330, y: 120 }).kind,
    'entry',
  );
  assert.equal(extractReference(page, '1', 2, { y: 300 }), undefined);
});

test('uncertain end boundaries are excerpts; ambiguous labels and unrelated lists abstain', () => {
  const page = layout([
    line('References', 72, 100),
    line('[1] A. Last reference.', 72, 130),
  ]);
  assert.equal(extractReference(page, '1', 2).kind, 'excerpt');
  assert.equal(
    extractReference(
      layout([line('[1] Step one.', 72, 130), line('[2] Step two.', 72, 170)]),
      '1',
      2,
    ),
    undefined,
  );
  assert.equal(
    extractReference(
      layout([...page.fragments, line('[1] Duplicate.', 330, 130)]),
      '1',
      2,
    ),
    undefined,
  );
});

test('full-line source fragments use destination disambiguation and years are not entry starts', () => {
  const source = layout([
    line('See [13] and [7] for details.', 72, 100, 300),
    line('Unrelated [2]', 72, 114),
  ]);
  assert.deepEqual(labelsAt(source, [100, 89, 120, 102]), ['13', '7']);
  const page = layout([
    line('References', 72, 100),
    line('[1] Author. Title.', 72, 130),
    line('2017.', 90, 146),
    line('[2] Other author. Title.', 72, 170),
  ]);
  assert.equal(
    extractReference(page, '1', 2).text,
    '[1] Author. Title.\n2017.',
  );
  assert.equal(extractReference(page, '1', 2).kind, 'entry');
  assert.equal(
    extractReference(
      layout([
        line('[1] First', 72, 100),
        line('[2] Second', 72, 130),
        line('[3] Third', 72, 160),
      ]),
      '1',
      2,
    ),
    undefined,
  );
});

test('disposal suppresses pending results and further PDF calls', async () => {
  let complete;
  const pending = new Promise((resolve) => {
    complete = resolve;
  });
  let calls = 0;
  const resolver = new CitationResolver({
    getPage: async () => {
      calls++;
      return { getAnnotations: () => pending };
    },
  });
  const result = resolver.inspect(1, 'late');
  await Promise.resolve();
  resolver.dispose();
  complete([
    {
      id: 'late',
      annotationType: 2,
      rect: [0, 0, 10, 10],
      dest: [0, { name: 'Fit' }],
    },
  ]);
  assert.equal(await result, undefined);
  assert.equal(calls, 1);
});

test('a destination just below the previous entry selects the following entry', () => {
  const page = layout([
    { ...line('References', 50, 200), height: 8 },
    { ...line('[7] Previous short reference.', 54, 246.322), height: 8 },
    { ...line('[8] Intended reference.', 54, 256.779), height: 8 },
    { ...line('[9] Next reference.', 54, 290), height: 8 },
  ]);
  assert.equal(
    extractReference(page, '7', 9, { x: 50, y: 246.569 }),
    undefined,
  );
  assert.equal(
    extractReference(page, '8', 9, { x: 50, y: 246.569 }).label,
    '8',
  );
});

test('bibliography columns retain widely spaced words within a line', () => {
  const page = layout([
    line('References', 72, 100),
    line('[1] Author. Title.', 72, 130, 150),
    line('In', 260, 130, 10),
    line('Proceedings, 2017.', 90, 146),
    line('[2] Second.', 72, 170),
    line('[3] Third.', 72, 200),
    line('[4] Right.', 330, 130),
    line('[5] Right next.', 330, 170),
    line('[6] Right last.', 330, 200),
  ]);
  assert.equal(
    extractReference(page, '1', 2).text,
    '[1] Author. Title. In\nProceedings, 2017.',
  );
});

test('PDF.js fixture resolves linked numeric citations and excludes section navigation', async () => {
  const fixture = `${directory}/linked.pdf`;
  assert.equal(spawnSync(python, ['tools/make_fixture.py', fixture]).status, 0);
  const task = pdfjs.getDocument({
    data: new Uint8Array(readFileSync(fixture)),
    standardFontDataUrl: `${pdfRoot}/standard_fonts/`,
  });
  const pdf = await task.promise;
  const resolver = new CitationResolver(pdf);
  try {
    const annotations = await (await pdf.getPage(1)).getAnnotations();
    for (const [i, label] of ['1', '2', '4'].entries()) {
      const result = await resolver.inspect(1, annotations[i].id);
      assert.ok(result, `citation ${label}`);
      assert.equal(result.reference.label, label);
      assert.equal(result.reference.page, 6);
      assert.equal(result.reference.kind, 'entry');
      assert.match(result.reference.text, new RegExp(`Unique entry ${label}`));
      assert.doesNotMatch(
        result.reference.text,
        new RegExp(`Unique entry ${Number(label) + 1}`),
      );
    }
    assert.equal(await resolver.inspect(1, annotations[3].id), undefined);
    const destination = annotations[0].dest;
    for (const [dest, expected] of [
      ['named-citation', true],
      [[5, { name: 'FitH' }, 582], true],
      [[5, { name: 'XYZ' }, null, null, null], true],
      [[5, { name: 'Fit' }], true],
      [[-1, { name: 'Fit' }], false],
      [[5, { name: 'FitV' }, 72], false],
      ['missing', false],
    ]) {
      const proxy = {
        numPages: pdf.numPages,
        getPageIndex: (ref) => pdf.getPageIndex(ref),
        getDestination: async (name) =>
          name === 'named-citation' ? destination : null,
        getPage: async (n) => {
          const page = await pdf.getPage(n);
          return {
            rotate: page.rotate,
            view: page.view,
            getTextContent: () => page.getTextContent(),
            // Translation exercises nonzero crop/viewport origins consistently.
            getViewport: (options) =>
              page.getViewport(options).clone({ offsetX: 17, offsetY: -9 }),
            getAnnotations: async () => [{ ...annotations[0], dest }],
          };
        },
      };
      const variant = new CitationResolver(proxy);
      const resolved = await variant.inspect(1, annotations[0].id);
      assert.equal(!!resolved, expected, JSON.stringify(dest));
      if (resolved) assert.equal(resolved.reference.label, '1');
      variant.dispose();
    }
    resolver.dispose();
    assert.equal(await resolver.inspect(1, annotations[0].id), undefined);
  } finally {
    resolver.dispose();
    await task.destroy();
  }
});

// Optional real-paper spike: files are explicitly supplied, never downloaded by tests.
for (const name of process.argv.slice(2).filter((arg) => arg !== '--')) {
  if (!existsSync(name)) throw new Error(`Missing corpus PDF: ${name}`);
  test(`corpus report: ${name}`, async () => {
    const task = pdfjs.getDocument({
      data: new Uint8Array(readFileSync(name)),
      standardFontDataUrl: `${pdfRoot}/standard_fonts/`,
    });
    const pdf = await task.promise;
    const resolver = new CitationResolver(pdf);
    const records = [];
    try {
      for (let page = 1; page <= pdf.numPages; page++) {
        for (const a of await (await pdf.getPage(page)).getAnnotations()) {
          if (!a.dest) continue;
          const result = await resolver.inspect(page, a.id);
          records.push({
            sourcePage: page,
            destination: a.dest,
            result: result?.reference,
            group: result?.group,
          });
        }
      }
      writeFileSync(
        `${directory}/${name.split(/[\\/]/).at(-1)}.json`,
        JSON.stringify(records, null, 2),
      );
      console.log(
        JSON.stringify({
          file: name,
          internalLinks: records.length,
          entries: records.filter((r) => r.result?.kind === 'entry').length,
          excerpts: records.filter((r) => r.result?.kind === 'excerpt').length,
        }),
      );
    } finally {
      resolver.dispose();
      await task.destroy();
    }
  });
}
