// The PDF.js the app runs on. vite.config.ts swaps in pdf-engine.mac.ts for macOS.
export { getDocument, GlobalWorkerOptions, Util } from 'pdfjs-dist';
export {
  PDFViewer,
  EventBus,
  PDFLinkService,
  PDFFindController,
} from 'pdfjs-dist/web/pdf_viewer.mjs';
export { default as workerUrl } from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
