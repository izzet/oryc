// Retakes the website and README screenshots from a debug build of Oryc:
// `pnpm media:screenshots`. It overwrites the pictures in the repository.
import { join } from 'node:path';
import {
  addComment,
  inspectFigure,
  rebuildPlot,
  reply,
  repo,
  withOryc,
} from './app.mjs';
import { lineColors, onLine } from './fixtures.mjs';

const shots = join(repo, 'typescript/website/public/shots');

const theme = (page, light) =>
  page.run(
    `(() => { const app = document.querySelector('.app'); app.classList.toggle('light', ${light}); app.classList.remove('follow-system'); })()`,
  );
const eye = (page, lit) =>
  page.run(`(() => {
    const svg = document.querySelector('.app-menu-trigger svg');
    svg.querySelectorAll('circle[fill="var(--accent)"]').forEach((c) => c.remove());
    if (!${lit}) return;
    const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    for (const [name, value] of Object.entries({ cx: 112, cy: 112, r: 23, fill: 'var(--accent)' })) dot.setAttribute(name, value);
    svg.append(dot);
  })()`);
const save = (page, file, clip, format = 'webp') =>
  page.save(file, {
    format,
    ...(format === 'webp' && { quality: 86 }),
    clip: { x: 0, y: 0, width: 1240, height: 790, scale: 1, ...clip },
  });
const pair = async (page, name) => {
  await save(page, join(shots, `${name}-2480.webp`));
  await save(page, join(shots, `${name}-1240.webp`), { scale: 0.5 });
};

await withOryc({ width: 1240, height: 790, scale: 2 }, async (pages) => {
  // The comment, then the agent's answer.
  {
    const page = pages.hero;
    addComment(
      ...['hero', '--rect', '1290,50,470,190'],
      'The legend covers the data. Can you move it?',
    );
    await page.press('Comments');
    await page.run(
      `document.querySelector('.side-panel.comments-panel').style.setProperty('--panel-width', '328px')`,
    );
    await page.choose('Fit width');
    await eye(page, false);
    await page.stage('latency.png');
    await pair(page, 'comment');

    await theme(page, true);
    await page.settle();
    const region = await page.box('.image-comment-region');
    const width = (region.width * 352) / 239;
    await save(page, join(shots, 'step-point.webp'), {
      x: region.x - (region.width * 94) / 239,
      y: region.y - (region.width * 29) / 239,
      width,
      height: (width * 478) / 704,
      scale: 704 / (width * 2),
    });
    await theme(page, false);

    await rebuildPlot();
    reply(
      ...['hero', 'c1'],
      'Moved it to the lower right, where there is nothing to cover. Rebuilt with plot.py.',
    );
    await page.until(
      `document.querySelector('.comment-card').textContent.includes('Moved it')`,
      'the reply',
    );
    await page.stage('latency.png');
    await eye(page, true);
    await pair(page, 'answer-lit');
    await eye(page, false);
    await pair(page, 'answer');
    await save(
      page,
      join(repo, 'docs/images/oryc-comments.png'),
      { scale: 0.75 },
      'png',
    );

    await theme(page, true);
    await page.settle();
    const card = await page.box('.comment-card');
    const wide = Math.max(card.width + 20, ((card.height + 36) * 650) / 441);
    await save(page, join(shots, 'step-reply.webp'), {
      x: card.x - (wide - card.width) / 2,
      y: card.y - 10,
      width: wide,
      height: (wide * 441) / 650,
      scale: 650 / (wide * 2),
    });
    await theme(page, false);
  }

  // Inspecting a figure: pinned colors, a measured region and its menu.
  {
    const page = pages.figure;
    const at = await inspectFigure(
      page,
      [
        { point: onLine('baseline', 0.62), color: lineColors.baseline },
        { point: onLine('baseline', 0.38), color: lineColors.baseline },
        { point: onLine('readahead', 0.3), color: lineColors.readahead },
      ],
      [
        [685, 147],
        [1015, 373],
      ],
      [1015, 373],
    );
    await page.mouse('mousePressed', at([686, 148]), 'right', 2);
    await page.mouse('mouseReleased', at([686, 148]), 'right');
    await page.until(
      `!!document.querySelector('.image-context-menu')`,
      'the menu',
    );
    await page.mouse('mouseMoved', at([1015, 373]));
    await page.run(
      `(() => { const item = [...document.querySelectorAll('.image-context-menu button')].find((b) => b.textContent.startsWith('Add comment')); item.style.background = 'var(--hover)'; })()`,
    );
    await page.stage('figures/latency.png');
    await pair(page, 'figure');
  }

  // A paper with its outline, with the dark page switch on.
  {
    const page = pages.paper;
    await page.press('☷');
    await page.toggle('Night mode', true);
    await page.choose('Fit width');
    await page.goToPage(2);
    await page.scrollBy(125);
    await page.stage('paper.pdf');
    await pair(page, 'outline');
  }

  // Rendered Markdown with two comments.
  {
    const page = pages.notes;
    addComment('notes', '--quote', '4 MiB', 'Why?');
    addComment('notes', '--quote', 'splitlines()', 'Skip empty lines.');
    await page.until(
      `document.querySelector('.toolbar').textContent.includes('Comments (2)')`,
      'both comments',
    );
    await page.stage('notes.md');
    await pair(page, 'notes');
  }
});
