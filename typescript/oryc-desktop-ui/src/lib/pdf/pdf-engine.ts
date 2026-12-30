// The PDF.js the app runs on. A web view that lacks an API the modern build
// calls loads the legacy build, which brings its own, whatever the platform.
import '../polyfills';

// The first two are the newest: Safari 26.2, Chromium 147.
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
export type PDFViewer = InstanceType<typeof PDFViewer>;
export type EventBus = InstanceType<typeof EventBus>;
export type PDFLinkService = InstanceType<typeof PDFLinkService>;
