// Retakes the website and README screenshots from a debug build of Oryc:
// `pnpm screenshots`. It draws the demo files, opens them in Oryc with a
// throwaway profile, adds the comments and captures the windows.
// Windows only, as it drives the app through WebView2.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, pageTargets, wait } from './screenshot-browser.mjs';
import { drawFixtures } from './screenshot-fixtures.mjs';

if (process.platform !== 'win32')
  throw new Error('Screenshots are taken on Windows.');

const PORT = 9390;
const repo = fileURLToPath(new URL('..', import.meta.url));
const work = resolve(repo, '.verification/screenshots');
const files = join(work, 'files');
const shots = join(repo, 'typescript/website/public/shots');
const build = resolve(repo, process.env.CARGO_TARGET_DIR ?? 'target', 'debug');
const env = {
  ...process.env,
  ORYC_TEST_DATA_DIR: join(work, 'data'),
  ORYC_DESKTOP_PATH: join(build, 'oryc-desktop.exe'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
};
const cli = (...args) =>
  execFileSync(join(build, 'oryc.exe'), args, { encoding: 'utf8', env });

const size = async (page) => {
  await page.send('Emulation.setDeviceMetricsOverride', {
    width: 1240,
    height: 790,
    deviceScaleFactor: 2,
    mobile: false,
  });
  await wait(900);
};
const press = (page, label) =>
  page.run(
    `[...document.querySelectorAll('.toolbar > button')].find((b) => b.textContent.trim().startsWith(${JSON.stringify(label)})).click()`,
  );
const choose = (page, label) =>
  page.run(
    `[...document.querySelectorAll('.menu-list button')].find((b) => b.textContent.trim() === ${JSON.stringify(label)}).click()`,
  );
const theme = (page, light) =>
  page.run(
    `(() => { const app = document.querySelector('.app'); app.classList.toggle('light', ${light}); app.classList.remove('follow-system'); })()`,
  );
// The pictures show a file on a remote host, with steady comment times.
const stage = (page, file) =>
  page.run(`(() => {
    const path = document.querySelector('.document-path');
    path.textContent = 'devbox · /home/alice/paper/${file}';
    path.title = '';
    document.querySelector('.source-chip').textContent = 'SSH';
    for (const card of document.querySelectorAll('.comment-card')) {
      const times = card.querySelectorAll('.comment-card-meta .muted');
      times.forEach((time, i) => (time.textContent = i ? 'just now' : '2m ago'));
    }
    document.activeElement?.blur();
  })()`);
const eye = (page, lit) =>
  page.run(`(() => {
    const svg = document.querySelector('.app-menu-trigger svg');
    svg.querySelectorAll('circle[fill="var(--accent)"]').forEach((c) => c.remove());
    if (!${lit}) return;
    const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    for (const [name, value] of Object.entries({ cx: 112, cy: 112, r: 23, fill: 'var(--accent)' })) dot.setAttribute(name, value);
    svg.append(dot);
  })()`);
const box = async (page, selector) =>
  JSON.parse(
    await page.run(
      `JSON.stringify(document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect())`,
    ),
  );
async function save(page, file, clip, format = 'webp') {
  const options = {
    format,
    clip: { x: 0, y: 0, width: 1240, height: 790, scale: 1, ...clip },
  };
  if (format === 'webp') options.quality = 86;
  const shot = await page.send('Page.captureScreenshot', options);
  writeFileSync(file, Buffer.from(shot.data, 'base64'));
}
const pair = async (page, name) => {
  await save(page, join(shots, `${name}-2480.webp`));
  await save(page, join(shots, `${name}-1240.webp`), { scale: 0.5 });
};

const windows = {
  hero: 'hero/latency.png',
  figure: 'figure/latency.png',
  paper: 'paper.pdf',
  notes: 'notes.md',
};
const comment = (id, anchor, value, message) =>
  cli(
    'comment',
    'add',
    '--id',
    id,
    anchor,
    value,
    '--message',
    message,
    '--author',
    'user',
  );

// Start from nothing, so no earlier comment or setting ends up in a picture.
rmSync(work, { recursive: true, force: true });
// Opening Oryc starts the bridge if it has hosts, such as machines in Herdr.
mkdirSync(join(work, 'data/home'), { recursive: true });
writeFileSync(
  join(work, 'data/home/hosts.json'),
  JSON.stringify({ hosts: [], include_herdr_machines: false }),
);
await drawFixtures(files, join(work, 'chrome'));

const pages = {};
try {
  for (const [id, file] of Object.entries(windows)) {
    cli('open', '--id', id, join(files, file));
    cli('inspect', '--id', id, '--wait');
  }
  comment(
    'hero',
    '--rect',
    '1290,50,470,190',
    'The legend covers the data. Can you move it?',
  );
  comment('notes', '--quote', '4 MiB', 'Why?');
  comment('notes', '--quote', 'splitlines()', 'Skip empty lines.');

  for (const target of await pageTargets(PORT, Object.keys(windows).length)) {
    const page = await connect(target);
    const path = await page.run(
      `document.querySelector('.document-path')?.title ?? ''`,
    );
    const shown = path.replaceAll('\\', '/');
    const id = Object.keys(windows).find((key) =>
      shown.endsWith(`/files/${windows[key]}`),
    );
    if (id) pages[id] = page;
  }

  // The comment, then the agent's answer.
  {
    const page = pages.hero;
    await size(page);
    await press(page, 'Comments');
    await wait(700);
    await page.run(
      `document.querySelector('.side-panel.comments-panel').style.setProperty('--panel-width', '328px')`,
    );
    await wait(500);
    await choose(page, 'Fit width');
    await wait(900);
    await eye(page, false);
    await stage(page, 'latency.png');
    await pair(page, 'comment');

    await theme(page, true);
    await wait(500);
    const region = await box(page, '.image-comment-region');
    const width = (region.width * 352) / 239;
    await save(page, join(shots, 'step-point.webp'), {
      x: region.x - (region.width * 94) / 239,
      y: region.y - (region.width * 29) / 239,
      width,
      height: (width * 478) / 704,
      scale: 704 / (width * 2),
    });
    await theme(page, false);

    copyFileSync(
      join(files, 'hero/latency-after.png'),
      join(files, 'hero/latency.png'),
    );
    cli(
      'comment',
      'reply',
      '--id',
      'hero',
      '--comment',
      'c1',
      '--author',
      'agent',
      '--message',
      'Moved it to the lower right, where there is nothing to cover. Rebuilt with plot.py.',
    );
    await wait(8000);
    console.log(
      'after change:',
      await page.run(
        `document.querySelector('#document-status-label').textContent`,
      ),
    );
    await stage(page, 'latency.png');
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
    await wait(500);
    const card = await box(page, '.comment-card');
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
    await size(page);
    await press(page, 'Inspector');
    await page.run(
      `document.querySelector('.status-bar .footer-toggle[aria-pressed="false"]')?.click()`,
    );
    await wait(700);
    await choose(page, 'Fit width');
    await wait(900);
    const image = await box(page, '.image-overlay');
    const at = (x, y) => ({
      x: image.x + ((x + 0.5) / 1224) * image.width,
      y: image.y + ((y + 0.5) / 714) * image.height,
    });
    const mouse = (type, point, button = 'none', buttons = 0) =>
      page.send('Input.dispatchMouseEvent', {
        type,
        ...point,
        button,
        buttons,
        clickCount: 1,
      });
    for (const [x, y] of [
      [514, 357],
      [734, 244],
      [428, 453],
    ]) {
      await mouse('mouseMoved', at(x, y));
      await wait(200);
      await mouse('mousePressed', at(x, y), 'left', 1);
      await mouse('mouseReleased', at(x, y), 'left');
      await wait(200);
    }
    await mouse('mousePressed', at(685, 147), 'right', 2);
    await mouse('mouseMoved', at(1015, 373), 'right', 2);
    await mouse('mouseReleased', at(1015, 373), 'right');
    await mouse('mouseMoved', at(1015, 373));
    await wait(500);
    await mouse('mousePressed', at(686, 148), 'right', 2);
    await mouse('mouseReleased', at(686, 148), 'right');
    await wait(500);
    await mouse('mouseMoved', at(1015, 373));
    await wait(500);
    await page.run(
      `(() => { const item = [...document.querySelectorAll('.image-context-menu button')].find((b) => b.textContent.startsWith('Add comment')); if (item) item.style.background = 'var(--hover)'; })()`,
    );
    await stage(page, 'figures/latency.png');
    await pair(page, 'figure');
  }

  // A paper with its outline, with the dark page switch on.
  {
    const page = pages.paper;
    await size(page);
    await press(page, '☷');
    await page.run(
      `document.querySelector('.status-bar .footer-toggle[aria-pressed="false"]')?.click()`,
    );
    await wait(900);
    await choose(page, 'Fit width');
    await wait(1500);
    await page.run(
      `(() => { const field = document.querySelector('input[aria-label="Page number"]'); field.value = '2'; field.dispatchEvent(new Event('input', { bubbles: true })); field.dispatchEvent(new Event('change', { bubbles: true })); })()`,
    );
    await wait(1200);
    await page.run(
      `document.querySelector('.pdf-scroller:not(.staged)').scrollTop += 125`,
    );
    await wait(1500);
    await stage(page, 'paper.pdf');
    await pair(page, 'outline');
  }

  // Rendered Markdown with two comments.
  {
    const page = pages.notes;
    await size(page);
    await stage(page, 'notes.md');
    await pair(page, 'notes');
  }
} finally {
  for (const page of Object.values(pages)) page.close();
  for (const id of Object.keys(windows)) {
    try {
      cli('close', '--id', id);
    } catch {
      // It never opened.
    }
  }
}
