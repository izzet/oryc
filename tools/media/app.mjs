// Runs a debug build of Oryc for the media scripts, with demo files and a
// throwaway profile, and drives its windows through WebView2.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, pageTargets, wait } from './browser.mjs';
import { drawFixtures, figureSize } from './fixtures.mjs';

// CI names it too. WebView2 ignores it when run as administrator.
const PORT = 9390;
export const repo = fileURLToPath(new URL('../..', import.meta.url));
export const work = resolve(repo, '.verification/media');
const files = join(work, 'files');

const build = resolve(repo, process.env.CARGO_TARGET_DIR ?? 'target', 'debug');
const env = {
  ...process.env,
  ORYC_TEST_DATA_DIR: join(work, 'data'),
  ORYC_DESKTOP_PATH: join(build, 'oryc-desktop.exe'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
};
export const cli = (...args) =>
  execFileSync(join(build, 'oryc.exe'), args, {
    encoding: 'utf8',
    env,
    timeout: 60000,
  });

export const addComment = (id, anchor, value, message) =>
  cli(
    ...['comment', 'add', '--id', id, anchor, value],
    ...['--message', message, '--author', 'user'],
  );
export const reply = (id, comment, message) =>
  cli(
    ...['comment', 'reply', '--id', id, '--comment', comment],
    ...['--message', message, '--author', 'agent'],
  );

/** Rebuilds the plot as an agent would, and waits until Oryc shows it. */
export async function rebuildPlot() {
  const revision = () =>
    JSON.parse(cli('inspect', '--id', 'hero', '--json')).rendered_revision;
  const before = revision();
  copyFileSync(
    join(files, 'hero/latency-after.png'),
    join(files, 'hero/latency.png'),
  );
  for (let attempt = 0; attempt < 60; attempt++) {
    if (revision() > before) return;
    await wait(250);
  }
  throw new Error('Oryc did not show the rebuilt plot');
}

const windows = {
  hero: 'hero/latency.png',
  figure: 'figure/latency.png',
  paper: 'paper.pdf',
  notes: 'notes.md',
};

/** Opens every demo file at one window size and hands the windows to `take`. */
export async function withOryc(size, take) {
  if (process.platform !== 'win32')
    throw new Error('Screenshots are taken on Windows.');
  // Start from nothing, so no earlier comment or setting ends up in a picture.
  rmSync(work, {
    recursive: true,
    force: true,
    maxRetries: 20,
    retryDelay: 250,
  });
  // Opening Oryc starts the bridge if it has hosts, such as machines in Herdr.
  mkdirSync(join(work, 'data/home'), { recursive: true });
  writeFileSync(
    join(work, 'data/home/hosts.json'),
    JSON.stringify({ hosts: [], include_herdr_machines: false }),
  );
  await drawFixtures(files, join(work, 'chrome'));

  const pages = {};
  try {
    for (const [id, file] of Object.entries(windows))
      cli('open', '--id', id, join(files, file));
    for (const id of Object.keys(windows)) cli('inspect', '--id', id, '--wait');
    for (const target of await pageTargets(PORT, Object.keys(windows).length)) {
      const page = await connect(target);
      const path = await page.run(
        `document.querySelector('.document-path')?.title ?? ''`,
      );
      const shown = path.replaceAll('\\', '/');
      const id = Object.keys(windows).find((key) =>
        shown.endsWith(`/files/${windows[key]}`),
      );
      if (!id) continue;
      await page.send('Emulation.setDeviceMetricsOverride', {
        width: size.width,
        height: size.height,
        deviceScaleFactor: size.scale,
        mobile: false,
      });
      pages[id] = drive(page);
      await pages[id].rest();
    }
    await take(pages);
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
}

/** Adds what the scripts do to a window. */
function drive(page) {
  const { run, send } = page;
  const until = async (condition, what) => {
    for (let attempt = 0; attempt < 150; attempt++) {
      if (await run(condition)) return;
      await wait(100);
    }
    throw new Error(`Timed out waiting for ${what}`);
  };
  /** Waits until the window has looked the same for a moment. */
  const settle = async () => {
    let last;
    let same = 0;
    for (let attempt = 0; attempt < 100; attempt++) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      same = data === last ? same + 1 : 0;
      if (same === 3) return;
      last = data;
      await wait(120);
    }
    throw new Error('The window kept changing');
  };
  const click = async (selector, label) => {
    await run(`(() => {
      const buttons = [...document.querySelectorAll(${JSON.stringify(selector)})];
      const button = buttons.find((b) =>
        b.textContent.trim().startsWith(${JSON.stringify(label)}) ||
        b.getAttribute('aria-label') === ${JSON.stringify(label)});
      if (!button) throw new Error('No ' + ${JSON.stringify(label)} + ' in ' + buttons.map((b) => b.textContent.trim()).join(' | '));
      button.click();
    })()`);
    await settle();
  };
  // The real pointer may rest on the window, so only these events get in.
  const input = async (method, event) => {
    await send('Input.setIgnoreInputEvents', { ignore: false });
    await send(method, event);
    await send('Input.setIgnoreInputEvents', { ignore: true });
  };
  const mouse = (type, [x, y], button = 'none', buttons = 0) =>
    input('Input.dispatchMouseEvent', {
      ...{ type, x, y, button, buttons, clickCount: 1 },
    });
  const key = async (name, code) => {
    for (const type of ['keyDown', 'keyUp'])
      await input('Input.dispatchKeyEvent', {
        ...{ type, key: name, code: name, windowsVirtualKeyCode: code },
      });
  };
  const box = async (selector) =>
    JSON.parse(
      await run(
        `JSON.stringify(document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect())`,
      ),
    );
  return {
    ...page,
    until,
    settle,
    click,
    mouse,
    key,
    box,
    /** Moves the pointer to an empty part of the toolbar. */
    rest: () => mouse('mouseMoved', [700, 4]),
    press: (label) => click('.toolbar > button', label),
    choose: (label) => click('.menu-list button', label),
    /** Turns a switch in the footer on or off. */
    async toggle(label, on) {
      const state = await run(
        `[...document.querySelectorAll('.footer-toggle')].find((b) => b.textContent.trim() === '${label}').getAttribute('aria-pressed')`,
      );
      if (state !== String(on)) await click('.footer-toggle', label);
    },
    async expect(selector, text) {
      const shown = await run(
        `document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`,
      );
      if (!shown.includes(text))
        throw new Error(`Expected "${text}" in ${selector}, got "${shown}"`);
    },
    async goToPage(number) {
      await run(`(() => {
        const field = document.querySelector('input[aria-label="Page number"]');
        field.value = '${number}';
        for (const type of ['input', 'change'])
          field.dispatchEvent(new Event(type, { bubbles: true }));
      })()`);
      await settle();
    },
    async scrollBy(pixels) {
      await run(
        `document.querySelector('.pdf-scroller:not(.staged)').scrollTop += ${pixels}`,
      );
      await settle();
    },
    /** Shows a file on a remote host, with steady comment times. */
    async stage(file) {
      await run(`(() => {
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
      await settle();
    },
    async save(file, options = {}) {
      const shot = await send('Page.captureScreenshot', {
        format: 'png',
        ...options,
      });
      writeFileSync(file, Buffer.from(shot.data, 'base64'));
    },
  };
}

/** Picks colors on the figure and drags a region over it. */
export async function inspectFigure(page, samples, [from, to], rest) {
  await page.press('Inspector');
  await page.toggle('Crosshair', false);
  await page.choose('Fit width');
  const image = await page.box('.image-overlay');
  const at = ([x, y]) => [
    image.x + ((x + 0.5) / figureSize.width) * image.width,
    image.y + ((y + 0.5) / figureSize.height) * image.height,
  ];
  for (const { point, color } of samples) {
    await page.mouse('mouseMoved', at(point));
    await page.mouse('mousePressed', at(point), 'left', 1);
    await page.mouse('mouseReleased', at(point), 'left');
    await page.until(
      `[...document.querySelectorAll('.side-panel button')].some((b) => b.textContent.includes('${point.join(', ')}') && b.textContent.includes('${color}'))`,
      `${color} at ${point} in the sample history`,
    );
  }
  await page.mouse('mousePressed', at(from), 'right', 2);
  await page.mouse('mouseMoved', at(to), 'right', 2);
  await page.mouse('mouseReleased', at(to), 'right');
  await page.mouse('mouseMoved', at(rest));
  await page.settle();
  return at;
}
