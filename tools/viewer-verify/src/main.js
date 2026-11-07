import { invoke } from '@tauri-apps/api/core';
import { getDocument, GlobalWorkerOptions } from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import './style.css';

GlobalWorkerOptions.workerSrc = workerUrl;
const scroller = document.querySelector('#scroll');
let pages = document.querySelector('#pages');
const status = document.querySelector('#status');
const zoomInput = document.querySelector('#zoom');
let scale = 1;
let currentPdf;
let busy = false;
const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

function position() {
  const children = [...pages.children];
  const offset = scroller.scrollTop;
  let index = children.findIndex(
    (page) => page.offsetTop + page.offsetHeight > offset,
  );
  if (index < 0) index = children.length - 1;
  const page = children[index];
  return {
    page: index,
    fraction: page ? (offset - page.offsetTop) / page.offsetHeight : 0,
    scale,
  };
}

async function reload(revision = 0) {
  if (busy) return;
  busy = true;
  let stagedPdf;
  try {
    const saved = position();
    status.textContent = 'Loading replacement…';
    const data = new Uint8Array(await invoke('snapshot', { revision }));
    stagedPdf = await getDocument({
      data,
      isEvalSupported: false,
      useSystemFonts: true,
    }).promise;
    // Small six-page feasibility fixture only: production needs virtualized rendering.
    const staged = document.createElement('div');
    staged.id = 'pages';
    for (let n = 1; n <= stagedPdf.numPages; n++) {
      const page = await stagedPdf.getPage(n);
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement('canvas');
      canvas.width = Math.ceil(viewport.width);
      canvas.height = Math.ceil(viewport.height);
      canvas.dataset.page = n;
      await page.render({ canvasContext: canvas.getContext('2d'), viewport })
        .promise;
      staged.append(canvas);
    }
    const oldPdf = currentPdf;
    pages.replaceWith(staged);
    pages = staged;
    currentPdf = stagedPdf;
    stagedPdf = undefined;
    await frame();
    const page =
      pages.children[
        Math.max(0, Math.min(saved.page, pages.children.length - 1))
      ];
    scroller.scrollTop = page.offsetTop + page.offsetHeight * saved.fraction;
    if (oldPdf) await oldPdf.loadingTask.destroy();
    status.textContent = `${currentPdf.numPages} pages · bundled PDF.js worker loaded`;
  } catch (error) {
    if (stagedPdf) await stagedPdf.loadingTask.destroy();
    status.textContent = `Reload failed: ${error.message || error}`;
    throw error;
  } finally {
    busy = false;
  }
}

document.querySelector('#reload').onclick = () => reload().catch(() => {});
zoomInput.onchange = () => {
  scale = Math.max(0.5, Math.min(2, Number(zoomInput.value) / 100));
  reload().catch(() => {});
};

async function start() {
  await reload();
  if (!(await invoke('self_test_enabled'))) return;
  scale = 1.35;
  zoomInput.value = 135;
  await reload();
  const page = pages.children[4];
  scroller.scrollTop = page.offsetTop + page.offsetHeight * 0.42;
  await frame();
  const before = position();
  const firstText = (await (await currentPdf.getPage(1)).getTextContent()).items
    .map((i) => i.str)
    .join(' ');
  await reload(1);
  const after = position();
  const secondText = (
    await (await currentPdf.getPage(1)).getTextContent()
  ).items
    .map((i) => i.str)
    .join(' ');
  const oldCanvas = pages.children[4];
  let invalidRejected = false;
  try {
    await reload(2);
  } catch {
    invalidRejected = true;
  }
  const report = {
    passed:
      before.page === 4 &&
      after.page === 4 &&
      Math.abs(before.fraction - after.fraction) < 0.005 &&
      after.scale === 1.35 &&
      firstText !== secondText &&
      invalidRejected &&
      oldCanvas === pages.children[4],
    before,
    after,
    changedContent: firstText !== secondText,
    invalidRejected,
    retainedOldCanvas: oldCanvas === pages.children[4],
    workerUrl,
  };
  await invoke('record_report', { report: JSON.stringify(report, null, 2) });
  status.textContent = report.passed
    ? 'PASS · changed PDF, page 5, 135%, scroll restored; invalid reload retained preview'
    : 'FAIL · inspect verification report';
}
start().catch(async (error) => {
  status.textContent = `FAIL · ${error.message || error}`;
  await invoke('record_report', {
    report: JSON.stringify({ passed: false, error: String(error) }),
  }).catch(() => {});
});
