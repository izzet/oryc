// A small DevTools client for the media scripts: headless Chrome draws the demo
// files and artwork, and WebView2 lets the running app be driven and captured.
import { spawn } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const CHROME_PORT = 9378;

export const wait = (ms) => new Promise((done) => setTimeout(done, ms));

/** The pages a browser with a debugging port has open, once there are `count`. */
export async function pageTargets(port, count) {
  let pages = [];
  for (let attempt = 0; attempt < 150; attempt++) {
    pages = await fetch(`http://127.0.0.1:${port}/json`)
      .then((response) => response.json())
      .then((targets) => targets.filter((target) => target.type === 'page'))
      .catch(() => []);
    if (pages.length >= count) return pages;
    await wait(200);
  }
  throw new Error(`Port ${port} has ${pages.length} pages, not ${count}`);
}

export async function connect(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done, failed) => {
    socket.onopen = done;
    socket.onerror = failed;
  });
  let id = 0;
  const pending = new Map();
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    pending.get(message.id)?.(message);
    pending.delete(message.id);
  };
  const send = async (method, params = {}) => {
    const reply = await new Promise((done) => {
      pending.set(++id, done);
      socket.send(JSON.stringify({ id, method, params }));
    });
    if (reply.error) throw new Error(`${method}: ${reply.error.message}`);
    return reply.result;
  };
  // Fails loudly, so a renamed button does not end in a wrong picture.
  const run = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (exceptionDetails)
      throw new Error(
        `${exceptionDetails.exception?.description}\nin ${expression}`,
      );
    return result.value;
  };
  return { send, run, close: () => socket.close() };
}

/** Runs `draw` with a page of headless Chrome, and closes Chrome afterwards. */
export async function withChrome(profile, draw) {
  const chrome = spawn(
    process.env.CHROME_PATH ??
      'C:/Program Files/Google/Chrome/Application/chrome.exe',
    [
      '--headless=new',
      `--remote-debugging-port=${CHROME_PORT}`,
      '--hide-scrollbars',
      '--allow-file-access-from-files',
      `--user-data-dir=${profile}`,
      'about:blank',
    ],
  );
  chrome.on('error', (error) => {
    throw new Error(`Could not start Chrome. Set CHROME_PATH. ${error}`);
  });
  try {
    const [target] = await pageTargets(CHROME_PORT, 1);
    const page = await connect(target);
    const load = async (file, html) => {
      writeFileSync(file, html);
      const { href } = pathToFileURL(file);
      await page.send('Page.navigate', { url: href });
      for (let attempt = 0; ; attempt++) {
        const ready = await page
          .run(
            `location.href === '${href}' && document.readyState === 'complete' &&
            Promise.all([document.fonts.ready, ...[...document.images].map((i) => i.decode())]).then(() => true)`,
          )
          .catch(() => false);
        if (ready) return;
        if (attempt === 100) throw new Error(`${file} did not load`);
        await wait(50);
      }
    };
    /** Draws `html` and saves it as a PNG of exactly this size. */
    const picture = async (work, html, file, width, height, clear = false) => {
      await page.send('Emulation.setDeviceMetricsOverride', {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
      });
      await page.send('Emulation.setDefaultBackgroundColorOverride', {
        color: clear ? { r: 0, g: 0, b: 0, a: 0 } : undefined,
      });
      await load(work, html);
      const shot = await page.send('Page.captureScreenshot');
      writeFileSync(file, Buffer.from(shot.data, 'base64'));
    };
    await draw({ ...page, load, picture });
    await page.send('Browser.close').catch(() => {});
    page.close();
  } finally {
    chrome.kill();
  }
}
