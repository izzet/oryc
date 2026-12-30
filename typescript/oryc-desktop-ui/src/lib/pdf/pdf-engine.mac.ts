// Recent Macs run the same PDF.js as Windows. Older web views lack APIs it
// calls, so only they load the legacy build, which brings its own.
import '../polyfills';

const modern = [
  'getOrInsertComputed' in Map.prototype,
  'sumPrecise' in Math,
  'try' in Promise,
  'toHex' in Uint8Array.prototype,
].every(Boolean);

// The viewer reads the library the first import leaves on `globalThis`.
const core = modern
  ? await import('pdfjs-dist')
  : await import('pdfjs-dist/legacy/build/pdf.mjs');
const viewer = modern
  ? await import('pdfjs-dist/web/pdf_viewer.mjs')
  : await import('pdfjs-dist/legacy/web/pdf_viewer.mjs');
const worker = modern
  ? await import('pdfjs-dist/build/pdf.worker.min.mjs?url')
  : await import('./worker?worker&url');

export const { getDocument, GlobalWorkerOptions, Util } = core;
export const { PDFViewer, EventBus, PDFLinkService, PDFFindController } =
  viewer;
export const workerUrl = worker.default;
