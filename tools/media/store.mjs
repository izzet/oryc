// Makes the Microsoft Store pictures from a debug build of Oryc: `pnpm
// media:store`. They go to `target/media/store`, ready to upload in Partner
// Center. Each screenshot has a label that says what it shows. The Store asks for
// no marketing messages or added logos, and may cover the bottom third with text of
// its own, so labels stay factual and at the top. `--plain` leaves them out.
import {
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  addComment,
  inspectFigure,
  rebuildPlot,
  reply,
  repo,
  withOryc,
  work,
} from './app.mjs';
import { withChrome } from './browser.mjs';
import { lineColors, onLine } from './fixtures.mjs';

const out = resolve(repo, 'target/media/store');
const plain = process.argv.includes('--plain');
const shots = [];
const save = async (page, name, { label, detail, caption }) => {
  if (caption.length > 200) throw new Error(`Caption too long: ${caption}`);
  const file = `${shots.length + 1}-${name}.png`;
  shots.push({ file, label, detail, caption });
  await page.save(join(plain ? out : work, file));
};

// Oryc may be showing the last ones, so keep the folder and empty it.
mkdirSync(out, { recursive: true });
for (const file of readdirSync(out)) rmSync(join(out, file));

// Every picture is 1920 x 1080 pixels. Below a label, the app takes 1600 x 900.
const scale = plain ? 1.5 : 1.25;
await withOryc({ width: 1280, height: 720, scale }, async (pages) => {
  {
    const page = pages.hero;
    await page.press('Comments');
    await page.choose('Fit width');
    addComment(
      ...['hero', '--rect', '1290,50,470,190'],
      'The legend covers the data. Can you move it?',
    );
    await rebuildPlot();
    reply(
      ...['hero', 'c1'],
      'Moved it to the lower right, where there is nothing to cover. Rebuilt with plot.py.',
    );
    await page.until(
      `document.querySelector('.comment-card')?.textContent.includes('Moved it')`,
      'the reply',
    );
    await page.stage('latency.png');
    await save(page, 'comment', {
      label: 'Point at what is wrong',
      detail: 'Your agent fixes it and replies there.',
      caption:
        'Point at what is wrong. Your agent fixes it and replies next to your comment.',
    });
  }
  {
    const page = pages.paper;
    const link = '.pdf-scroller:not(.staged) a[aria-label="Reference 3"]';
    await page.choose('Fit width');
    await page.goToPage(2);
    await page.scrollBy(560);
    await page.until(`!!document.querySelector('${link}')`, 'the citation');
    await page.scrollBy((await page.box(link)).y - 250);
    const { x, y, width, height } = await page.box(link);
    await page.mouse('mouseMoved', [x - 60, y - 40]);
    await page.mouse('mouseMoved', [x + width / 2, y + height / 2]);
    await page.until(
      `document.querySelector('.citation-preview')?.textContent.includes('K. Moreau')`,
      'the citation preview',
    );
    await page.stage('paper.pdf');
    await save(page, 'citation', {
      label: 'Hover a citation',
      detail: 'Read the reference without losing your place.',
      caption:
        'Hover a citation to read the reference without losing your place.',
    });

    await page.key('Escape', 27);
    await page.rest();
    await page.press('☷');
    await page.toggle('Night mode', true);
    await page.choose('Fit width');
    await page.goToPage(2);
    await page.scrollBy(30);
    await page.expect('.side-panel', '2.1 What changes during the day');
    await page.stage('paper.pdf');
    await save(page, 'night', {
      label: 'Read papers at night',
      detail: 'With the outline beside the page.',
      caption: 'Read papers in night mode, with the outline beside the page.',
    });
  }
  {
    const page = pages.figure;
    await inspectFigure(
      page,
      [
        { point: [97, 300], color: '#111111' },
        { point: onLine('baseline', 0.38), color: lineColors.baseline },
        { point: onLine('readahead', 0.3), color: lineColors.readahead },
      ],
      [
        [685, 147],
        [1015, 373],
      ],
      onLine('baseline', 0.9),
    );
    await page.expect('.status-bar', lineColors.baseline);
    await page.stage('figures/latency.png');
    await save(page, 'inspector', {
      label: 'Inspect a figure',
      detail: 'Pick exact colors and measure regions.',
      caption: 'Pick exact colors and measure regions in a figure.',
    });
  }
  {
    const page = pages.notes;
    addComment('notes', '--quote', '4 MiB', 'Why 4 MiB?');
    addComment('notes', '--quote', 'splitlines()', 'Skip empty lines.');
    reply('notes', 'c2', 'Done. Blank lines are skipped now.');
    await page.press('Comments');
    await page.until(
      `document.querySelectorAll('.comment-card').length === 2 && document.querySelector('.comments-panel').textContent.includes('Blank lines are skipped')`,
      'both comments',
    );
    await page.stage('notes.md');
    await save(page, 'markdown', {
      label: 'Comment on Markdown',
      detail: 'Down to a single word or line of code.',
      caption:
        'Comment on rendered Markdown, down to a single word or line of code.',
    });
  }
});
writeFileSync(
  join(out, 'captions.txt'),
  `${shots.map(({ caption }, i) => `${i + 1}. ${caption}`).join('\n')}\n`,
);

const svg = (file) =>
  readFileSync(join(repo, 'brand', file), 'utf8')
    .replace(/<\?xml.*?\?>/s, '')
    .replace(/<metadata>.*?<\/metadata>/s, '')
    .replace('<svg ', '<svg style="display:block;width:100%;height:100%" ');
const font = (name, file) =>
  pathToFileURL(
    join(repo, 'typescript/website/node_modules', name, 'files', file),
  ).href;
const labeled = ({ file, label, detail }) => `<!doctype html>
  <meta charset="utf-8">
  <style>
    @font-face { font-family: Label; src: url(${font('@fontsource/chakra-petch', 'chakra-petch-latin-600-normal.woff2')}); }
    @font-face { font-family: Detail; src: url(${font('@fontsource-variable/inter', 'inter-latin-wght-normal.woff2')}); }
    body { margin: 0; background: #233b36; }
    header { position: absolute; left: 160px; height: 140px; display: flex; align-items: center; gap: 32px; }
    h1 { margin: 0; font: 600 54px/1 Label; color: #f6efde; }
    p { margin: 8px 0 0; font: 30px/1 Detail; color: #c9d2c6; }
    img { position: absolute; left: 160px; top: 140px; width: 1600px; height: 900px; border-radius: 14px; box-shadow: 0 24px 70px #0008, 0 0 0 1px #ffffff1f; }
  </style>
  <header><h1>${label}</h1><p>${detail}</p></header>
  <img src="${pathToFileURL(join(work, file)).href}">`;
await withChrome(join(work, 'chrome'), async ({ picture }) => {
  if (!plain)
    for (const shot of shots)
      await picture(
        join(work, 'label.html'),
        labeled(shot),
        join(out, shot.file),
        1920,
        1080,
      );
  const page = join(work, 'art.html');
  await picture(
    page,
    `<!doctype html><body style="margin:0">${svg('icon/oryc-icon.svg')}`,
    join(out, 'icon-300.png'),
    300,
    300,
    true,
  );
  // The mark, with its eye in a comment box.
  await picture(
    page,
    `<!doctype html><body style="margin:0;height:1080px;background:radial-gradient(circle at 50% 40%,#31524b,#233b36 60%)">
      <div style="position:absolute;left:610px;top:130px;width:700px;height:764px">${svg('logo/oryc-mark-bone.svg')}</div>
      <div style="position:absolute;box-sizing:border-box;left:730px;top:321px;width:270px;height:270px;border:12px solid #82d9c4;background:#82d9c433"></div>`,
    join(out, 'hero-art-1920x1080.png'),
    1920,
    1080,
  );
});
console.log(`Store pictures and captions are in ${out}`);
