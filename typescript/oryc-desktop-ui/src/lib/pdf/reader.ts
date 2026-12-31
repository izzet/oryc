import type { PDFDocumentProxy, PDFDocumentLoadingTask } from 'pdfjs-dist';
import {
  getDocument,
  GlobalWorkerOptions,
  PDFViewer,
  EventBus,
  PDFLinkService,
  PDFFindController,
  workerUrl,
} from './pdf-engine';
import 'pdfjs-dist/web/pdf_viewer.css';
import type { Anchor, Comment, View } from '../types';
import {
  commentBoxes,
  percentRectToScreenInsets,
  primaryCommentBox,
  type PdfComment,
} from './comments';
import { locateQuote, type Placement, type PdfTextIndex } from './anchor';
import { readPdfText } from './page-text';
import { CitationInteractions } from './citation-interactions';
import type { CitationPreview } from './citations';
import { white } from '../../styles/tokens';
import { softwareCompositing } from '../platform';
import type { PageColors } from '../types';

GlobalWorkerOptions.workerSrc = workerUrl;
// Compositing on the CPU, filtering pages with CSS takes seconds a frame. Each
// page is then recolored once, as it is drawn, to match the CSS filter:
// `invert(1) hue-rotate(180deg) contrast(c)`.
const CONTRAST = { night: 0.73, contrast: 1 };
const lift = (contrast: number) => Math.round((255 * (1 - contrast)) / 2);
const gray = (level: number) => `rgb(${level} ${level} ${level})`;

function recolor(canvas: HTMLCanvasElement, contrast: number) {
  const original = document.createElement('canvas');
  original.width = canvas.width;
  original.height = canvas.height;
  original.getContext('2d')!.drawImage(canvas, 0, 0);
  const context = canvas.getContext('2d')!;
  context.save();
  context.resetTransform();
  const fill = (operation: GlobalCompositeOperation, level: number) => {
    context.globalCompositeOperation = operation;
    context.fillStyle = gray(level);
    context.fillRect(0, 0, canvas.width, canvas.height);
  };
  // Invert, then take the hues back from the page as it was drawn.
  fill('difference', 255);
  context.globalCompositeOperation = 'color';
  context.drawImage(original, 0, 0);
  if (contrast < 1) {
    fill('multiply', Math.round(255 * contrast));
    fill('lighter', lift(contrast));
  }
  context.restore();
  original.width = original.height = 0;
  canvas.dataset.recolored = 'true';
}

export interface Outline {
  title: string;
  dest: unknown;
  items: Outline[];
}
export interface PrintJob {
  pages: number;
  cleanup: () => void;
}
const PRINT_DPI = 150;
const PRINT_SCALE = PRINT_DPI / 72;
const MAX_PRINT_CANVAS_PIXELS = 16 * 1024 * 1024;
interface Scene {
  container: HTMLDivElement;
  viewer: PDFViewer;
  bus: EventBus;
  link: PDFLinkService;
  task: PDFDocumentLoadingTask;
  pdf: PDFDocumentProxy;
  abort: AbortController;
  citations?: CitationInteractions;
  /** Read once, when a comment first needs its quote found. */
  text?: Promise<PdfTextIndex | null>;
}
const frame = () => new Promise<void>((r) => requestAnimationFrame(() => r()));
type PdfAnchor = Extract<Anchor, { kind: 'pdf' }>;
function pageRectangle(anchor: PdfAnchor, rotation: number) {
  return percentRectToScreenInsets(
    anchor.rect ?? { x: 0, y: 0, width: 100, height: 100 },
    rotation,
  );
}
export class Reader {
  private scene?: Scene;
  private history: { page: number; x: number; y: number }[] = [];
  private ticket = 0;
  private pageColors: PageColors = 'original';
  private viewListener = () => {};
  private source: {
    comments: PdfComment[];
    selectedId: string | null;
    onselect: (id: string) => void;
  } = { comments: [], selectedId: null, onselect: () => {} };
  /** Where each quoted comment's words are in the file now on screen. */
  private placements = new Map<string, Placement>();
  private placing = Promise.resolve();
  private placedKey = '';
  private unreadable = false;
  private commentState: {
    comments: PdfComment[];
    byPage: Map<number, PdfComment[]>;
    structureKey: string;
    selectedId: string | null;
    onselect: (id: string) => void;
  } = {
    comments: [],
    byPage: new Map(),
    structureKey: '',
    selectedId: null,
    onselect: () => {},
  };
  constructor(
    private host: HTMLElement,
    private changed: () => void,
    private previewChanged: (preview?: CitationPreview) => void = () => {},
  ) {
    // Tells the stylesheet to leave the colors to this class.
    if (softwareCompositing) host.dataset.recolored = 'true';
  }
  setPageColors(value: PageColors) {
    if (!softwareCompositing || value === this.pageColors) return;
    this.pageColors = value;
    // The color of a page still being drawn.
    if (value === 'original') this.host.style.removeProperty('--page-bg-color');
    else
      this.host.style.setProperty(
        '--page-bg-color',
        gray(lift(CONTRAST[value])),
      );
    this.redraw();
  }
  private redraw() {
    const viewer = this.scene?.viewer;
    if (!viewer) return;
    for (let index = 0; index < viewer.pagesCount; index++)
      viewer
        .getPageView(index)
        .reset({ keepAnnotationLayer: true, keepTextLayer: true });
    viewer.update();
  }
  capture(): View {
    const s = this.scene;
    if (!s)
      return {
        page: 1,
        fraction: 0,
        zoom: 'page-width',
        rotation: 0,
      };
    const page = s.viewer.getPageView(s.viewer.currentPageNumber - 1)?.div as
      HTMLElement | undefined;
    const top = page
      ? page.getBoundingClientRect().top -
        s.container.getBoundingClientRect().top +
        s.container.scrollTop
      : 0;
    return {
      page: s.viewer.currentPageNumber,
      fraction: page
        ? Math.max(
            0,
            Math.min(1, (s.container.scrollTop - top) / page.clientHeight),
          )
        : 0,
      zoom: s.viewer.currentScaleValue,
      rotation: s.viewer.pagesRotation,
    };
  }
  get count() {
    return this.scene?.pdf.numPages ?? 0;
  }
  get page() {
    return this.scene?.viewer.currentPageNumber ?? 1;
  }
  get scale() {
    return this.scene?.viewer.currentScale ?? 1;
  }
  get rotation() {
    return this.scene?.viewer.pagesRotation ?? 0;
  }
  get canGoBack() {
    return this.history.length > 0;
  }
  private rememberPosition() {
    const s = this.scene;
    if (!s) return;
    const page = s.viewer.currentPageNumber;
    const element = s.viewer.getPageView(page - 1)?.div as
      HTMLElement | undefined;
    if (!element || !element.clientWidth || !element.clientHeight) return;
    const bounds = element.getBoundingClientRect();
    const viewport = s.container.getBoundingClientRect();
    this.history.push({
      page,
      x: (viewport.left - bounds.left) / element.clientWidth,
      y: (viewport.top - bounds.top) / element.clientHeight,
    });
    if (this.history.length > 100) this.history.shift();
    this.changed();
  }
  back() {
    const s = this.scene;
    const position = this.history.pop();
    if (!s || !position) return;
    const page = Math.min(position.page, s.pdf.numPages);
    s.viewer.currentPageNumber = page;
    const element = s.viewer.getPageView(page - 1)?.div as
      HTMLElement | undefined;
    if (element) {
      const bounds = element.getBoundingClientRect();
      const viewport = s.container.getBoundingClientRect();
      s.container.scrollLeft +=
        bounds.left + position.x * element.clientWidth - viewport.left;
      s.container.scrollTop +=
        bounds.top + position.y * element.clientHeight - viewport.top;
    }
    this.changed();
  }
  async load(
    data: Uint8Array,
    view: View,
    valid: () => boolean,
  ): Promise<boolean> {
    const ticket = ++this.ticket;
    const container = document.createElement('div');
    container.className = 'pdf-scroller staged';
    container.tabIndex = 0;
    const element = document.createElement('div');
    element.className = 'pdfViewer';
    container.append(element);
    this.host.append(container);
    const bus = new EventBus();
    const link = new PDFLinkService({ eventBus: bus });
    const goToDestination = link.goToDestination.bind(link);
    link.goToDestination = async (destination) => {
      if (this.scene?.link === link) this.rememberPosition();
      await goToDestination(destination);
    };
    link.externalLinkEnabled = false;
    const find = new PDFFindController({ eventBus: bus, linkService: link });
    this.host.dataset.stage = 'construct viewer';
    const abort = new AbortController();
    const options = {
      container,
      viewer: element,
      eventBus: bus,
      linkService: link,
      findController: find,
      removePageBorders: true,
      annotationMode: 1,
      annotationEditorMode: -1,
      enableAutoLinking: false,
      abortSignal: abort.signal,
      maxCanvasPixels: 16 * 1024 * 1024,
    };
    const drawnAs = this.pageColors;
    if (softwareCompositing)
      bus.on(
        'pagerendered',
        (event: {
          source: { canvas: HTMLCanvasElement | null };
          cssTransform: boolean;
        }) => {
          const canvas = event.source.canvas;
          if (this.pageColors === 'original' || event.cssTransform) return;
          if (canvas && !canvas.dataset.recolored)
            recolor(canvas, CONTRAST[this.pageColors]);
        },
      );
    const viewer = new PDFViewer(options);
    link.setViewer(viewer);
    const task = getDocument({
      data,
      useSystemFonts: true,
      cMapUrl: '/pdfjs/cmaps/',
      cMapPacked: true,
      standardFontDataUrl: '/pdfjs/standard_fonts/',
      wasmUrl: '/pdfjs/wasm/',
      iccUrl: '/pdfjs/iccs/',
      enableXfa: false,
    });
    let committed = false;
    try {
      this.host.dataset.stage = 'parse PDF';
      const pdf = await task.promise;
      const initialized = new Promise<void>((resolve) =>
        bus.on('pagesinit', () => resolve()),
      );
      link.setDocument(pdf);
      viewer.setDocument(pdf);
      this.host.dataset.stage = 'initialize pages';
      await Promise.race([initialized, viewer.pagesPromise]);
      viewer.pagesRotation = view.rotation;
      viewer.currentScaleValue = view.zoom;
      this.host.dataset.stage = 'restore layout';
      await frame();
      const pageNumber = Math.max(1, Math.min(view.page, pdf.numPages));
      viewer.currentPageNumber = pageNumber;
      viewer.scrollPageIntoView({ pageNumber });
      await frame();
      const page = viewer.getPageView(pageNumber - 1).div as HTMLElement;
      const top =
        page.getBoundingClientRect().top -
        container.getBoundingClientRect().top +
        container.scrollTop;
      container.scrollTop = top + view.fraction * page.clientHeight;
      const rendered = new Promise<void>((resolve, reject) => {
        const finish = (event: { pageNumber: number; error?: Error }) => {
          if (event.pageNumber === pageNumber) {
            bus.off('pagerendered', finish);
            if (event.error) reject(event.error);
            else resolve();
          }
        };
        bus.on('pagerendered', finish);
        if (viewer.getPageView(pageNumber - 1).renderingState === 3) resolve();
      });
      this.host.dataset.stage = 'render viewport';
      viewer.update();
      let timer: ReturnType<typeof setTimeout>;
      await Promise.race([
        rendered,
        new Promise<never>((_, reject) => {
          timer = setTimeout(
            () => reject(new Error('PDF rendering timed out')),
            60000,
          );
        }),
      ]).finally(() => clearTimeout(timer));
      if (ticket !== this.ticket || !valid()) return false;
      const old = this.scene;
      old?.citations?.dispose();
      this.scene = { container, viewer, bus, link, task, pdf, abort };
      container.classList.remove('staged');
      // The choice can change while the new pages are still being drawn.
      if (drawnAs !== this.pageColors) this.redraw();
      this.scene.citations = new CitationInteractions(
        this.host,
        container,
        pdf,
        bus,
        link,
        this.previewChanged,
      );
      // All external annotation links are disabled; internal PDF navigation remains available.
      container.addEventListener('click', (event) => {
        const a = (event.target as HTMLElement).closest('a');
        if (
          a &&
          /^https?:|^file:|^javascript:/i.test(a.getAttribute('href') ?? '')
        )
          event.preventDefault();
      });
      this.viewListener = () => this.changed();
      container.addEventListener('scroll', this.viewListener, {
        passive: true,
      });
      let wheelFrame = 0;
      let pendingWheelDelta = 0;
      let wheelClientX = 0;
      let wheelClientY = 0;
      container.addEventListener(
        'wheel',
        (event) => {
          if (!(event.ctrlKey || event.metaKey) || !event.deltaY) return;
          event.preventDefault();
          pendingWheelDelta +=
            event.deltaY *
            (event.deltaMode === 1
              ? 16
              : event.deltaMode === 2
                ? container.clientHeight
                : 1);
          wheelClientX = event.clientX;
          wheelClientY = event.clientY;
          if (wheelFrame) return;
          wheelFrame = requestAnimationFrame(() => {
            wheelFrame = 0;
            if (abort.signal.aborted) return;
            const delta = pendingWheelDelta;
            pendingWheelDelta = 0;
            if (!delta) return;
            // Preserve the point on the page under the pointer as PDF.js relayouts it.
            const target = document.elementFromPoint(
              wheelClientX,
              wheelClientY,
            );
            const page = target?.closest<HTMLElement>('.page');
            const before = page?.getBoundingClientRect();
            const scale = viewer.currentScale;
            const next = Math.max(
              0.25,
              Math.min(5, scale * Math.exp(-delta * 0.002)),
            );
            if (next === scale) return;
            viewer.currentScaleValue = String(next);
            if (page && before && before.width && before.height) {
              const after = page.getBoundingClientRect();
              const x = (wheelClientX - before.left) / before.width;
              const y = (wheelClientY - before.top) / before.height;
              container.scrollLeft +=
                after.left + x * after.width - wheelClientX;
              container.scrollTop +=
                after.top + y * after.height - wheelClientY;
            }
            this.changed();
          });
        },
        { passive: false, signal: abort.signal },
      );
      bus.on('pagechanging', this.viewListener);
      bus.on('scalechanging', this.viewListener);
      bus.on('pagerendered', (event: { pageNumber?: number }) =>
        this.renderCommentLayers(event?.pageNumber),
      );
      bus.on('rotationchanging', () => this.renderCommentLayers());
      // Fit modes follow the reading area's size, including outline and window changes.
      let resizeFrame = 0;
      const resize = new ResizeObserver(() => {
        cancelAnimationFrame(resizeFrame);
        resizeFrame = requestAnimationFrame(() => {
          if (abort.signal.aborted) return;
          const zoom = viewer.currentScaleValue;
          if (['page-width', 'page-fit', 'page-height', 'auto'].includes(zoom))
            viewer.currentScaleValue = zoom;
          viewer.update();
        });
      });
      resize.observe(container);
      abort.signal.addEventListener(
        'abort',
        () => {
          resize.disconnect();
          cancelAnimationFrame(resizeFrame);
          cancelAnimationFrame(wheelFrame);
        },
        { once: true },
      );
      committed = true;
      if (old) {
        old.viewer.setDocument(null as unknown as PDFDocumentProxy);
        old.abort.abort();
        old.container.remove();
        await old.task.destroy();
      }
      this.host.dataset.stage = 'ready';
      this.changed();
      // Positions found in the previous file do not hold for this one.
      this.placements = new Map();
      this.placedKey = '';
      this.unreadable = false;
      this.commentState = {
        ...this.commentState,
        comments: [],
        byPage: new Map(),
        structureKey: '',
      };
      return true;
    } finally {
      if (!committed) {
        viewer.setDocument(null as unknown as PDFDocumentProxy);
        abort.abort();
        container.remove();
        await task.destroy();
      }
    }
  }
  navigate(page: number) {
    if (this.scene) {
      this.scene.viewer.currentPageNumber = Math.max(
        1,
        Math.min(page, this.count),
      );
      this.changed();
    }
  }
  showPage(anchor: PdfAnchor) {
    const scene = this.scene;
    const page = scene?.viewer.getPageView(anchor.page - 1)?.div;
    if (!scene || !page) return;
    scene.viewer.scrollPageIntoView({ pageNumber: anchor.page });
    this.changed();
    if (!anchor.rect) return;
    const [left, top, width, height] = pageRectangle(anchor, this.rotation);
    const bounds = page.getBoundingClientRect();
    const viewport = scene.container.getBoundingClientRect();
    scene.container.scrollTop +=
      bounds.top -
      viewport.top +
      (bounds.height * (top + height / 2)) / 100 -
      viewport.height / 2;
    scene.container.scrollLeft +=
      bounds.left -
      viewport.left +
      (bounds.width * (left + width / 2)) / 100 -
      viewport.width / 2;
  }
  markPage(anchor: PdfAnchor, rotation: number, reveal: boolean) {
    const page = this.scene?.viewer.getPageView(anchor.page - 1)?.div;
    if (!page) return;
    const [left, top, boxWidth, boxHeight] = pageRectangle(anchor, rotation);
    page.classList.add('oryc-marked-page');
    page.style.setProperty(
      '--annotation-box',
      `${top}% ${100 - left - boxWidth}% ${100 - top - boxHeight}% ${left}%`,
    );
    if (reveal) this.showPage(anchor);
    return () => {
      page.classList.remove('oryc-marked-page');
      page.style.removeProperty('--annotation-box');
    };
  }
  setComments(
    comments: Comment[],
    selectedId: string | null,
    onselect: (id: string) => void,
    onplaced: (placements: Record<string, Placement>) => void,
  ) {
    const all = comments.filter(
      (c): c is PdfComment => c.anchor.kind === 'pdf',
    );
    this.source = { comments: all, selectedId, onselect };
    const key = JSON.stringify(all.map((c) => [c.id, c.anchor]));
    if (key !== this.placedKey && this.scene) {
      this.placedKey = key;
      this.placing = this.place(all, key, onplaced);
    }
    this.drawComments();
  }
  /** Scrolls to where a comment is now, or to the page it was on. */
  async revealComment(id: string) {
    await this.placing;
    const comment = this.source.comments.find((c) => c.id === id);
    if (!comment) return;
    const [shown] = this.shown(comment);
    this.showPage({
      kind: 'pdf',
      page: shown?.anchor.page ?? Math.min(comment.anchor.page, this.count),
      rect: shown ? primaryCommentBox(shown.anchor) : null,
    });
  }
  private async place(
    comments: PdfComment[],
    key: string,
    onplaced: (placements: Record<string, Placement>) => void,
  ) {
    const scene = this.scene;
    if (!scene) return;
    const quoted = comments.filter((c) => c.anchor.quote);
    const placements = new Map<string, Placement>();
    if (quoted.length) {
      scene.text ??= readPdfText(scene.pdf).catch(() => null);
      const text = await scene.text;
      // A newer file or newer comments have taken over.
      if (this.scene !== scene || this.placedKey !== key) return;
      this.unreadable = !text;
      if (text)
        for (const comment of quoted)
          placements.set(comment.id, locateQuote(text, comment.anchor));
    }
    this.placements = placements;
    onplaced(Object.fromEntries(placements));
    this.drawComments();
  }
  /** The comment at its current position, or nothing to highlight. */
  private shown(comment: PdfComment): PdfComment[] {
    // A box without words cannot be followed, and stays where it was drawn.
    if (!comment.anchor.quote || this.unreadable) return [comment];
    const placement = this.placements.get(comment.id);
    if (placement?.state !== 'found') return [];
    const { page, rect, rects } = placement;
    return [{ ...comment, anchor: { ...comment.anchor, page, rect, rects } }];
  }
  private drawComments() {
    const { comments, selectedId, onselect } = this.source;
    const visible = comments
      .filter((c) => c.status === 'open' || c.id === selectedId)
      .flatMap((c) => this.shown(c));
    const structureKey = JSON.stringify(
      visible.map((c) => [c.id, c.status, c.anchor]),
    );
    if (
      structureKey === this.commentState.structureKey &&
      onselect === this.commentState.onselect
    ) {
      if (selectedId === this.commentState.selectedId) return;
      this.commentState.selectedId = selectedId;
      this.syncCommentSelection(selectedId);
      return;
    }
    const byPage = new Map<number, PdfComment[]>();
    for (const comment of visible) {
      const list = byPage.get(comment.anchor.page);
      if (list) list.push(comment);
      else byPage.set(comment.anchor.page, [comment]);
    }
    this.commentState = {
      comments: visible,
      byPage,
      structureKey,
      selectedId,
      onselect,
    };
    this.renderCommentLayers();
  }
  private syncCommentSelection(selectedId: string | null) {
    const scene = this.scene;
    if (!scene) return;
    for (const el of scene.container.querySelectorAll<HTMLElement>(
      '.pdf-comment-highlight, .pdf-comment-badge',
    )) {
      el.classList.toggle(
        'selected',
        selectedId !== null && el.dataset.commentId === selectedId,
      );
    }
  }
  private renderCommentLayers(targetPage?: number) {
    const scene = this.scene;
    if (!scene) return;
    const { byPage, selectedId, onselect } = this.commentState;
    const rot = this.rotation;
    const pages =
      targetPage !== undefined
        ? scene.container.querySelectorAll<HTMLElement>(
            `.page[data-page-number="${targetPage}"]`,
          )
        : scene.container.querySelectorAll<HTMLElement>(
            '.page[data-page-number]',
          );
    for (const pageEl of pages) {
      const pageNumber = Number(pageEl.dataset.pageNumber);
      const pageComments = byPage.get(pageNumber);
      const existingLayer = pageEl.querySelector('.oryc-comment-layer');
      if (!pageComments?.length) {
        existingLayer?.remove();
        continue;
      }
      existingLayer?.remove();
      const layer = document.createElement('div');
      layer.className = 'oryc-comment-layer';
      for (const comment of pageComments) {
        const isSelected = comment.id === selectedId;
        const isResolved = comment.status === 'resolved';
        for (const box of commentBoxes(comment.anchor)) {
          const [left, top, width, height] = percentRectToScreenInsets(
            box,
            rot,
          );
          const mark = document.createElement('div');
          mark.className = 'pdf-comment-highlight';
          if (isSelected) mark.classList.add('selected');
          if (isResolved) mark.classList.add('resolved');
          mark.dataset.commentId = comment.id;
          mark.style.left = `${left}%`;
          mark.style.top = `${top}%`;
          mark.style.width = `${width}%`;
          mark.style.height = `${height}%`;
          layer.append(mark);
        }
        // The badge marks where the quote starts, not the corner around it.
        const badgeBox = commentBoxes(comment.anchor)[0] ?? {
          x: 2,
          y: 2,
          width: 4,
          height: 4,
        };
        const [left, top] = percentRectToScreenInsets(badgeBox, rot);
        const badge = document.createElement('button');
        badge.type = 'button';
        badge.className = 'pdf-comment-badge';
        badge.dataset.commentId = comment.id;
        if (isSelected) badge.classList.add('selected');
        if (isResolved) badge.classList.add('resolved');
        badge.textContent = comment.id;
        badge.title = `Comment ${comment.id}`;
        badge.style.left = `${Math.min(96, Math.max(1, left))}%`;
        badge.style.top = `${Math.min(96, Math.max(1, top))}%`;
        badge.addEventListener('pointerdown', (e) => e.stopPropagation());
        badge.addEventListener('click', (e) => {
          e.stopPropagation();
          onselect(comment.id);
        });
        layer.append(badge);
      }
      pageEl.append(layer);
    }
  }
  zoom(value: string) {
    if (this.scene) {
      this.scene.viewer.currentScaleValue = value;
      this.changed();
    }
  }
  rotate() {
    if (this.scene) {
      this.scene.viewer.pagesRotation =
        (this.scene.viewer.pagesRotation + 90) % 360;
      this.changed();
    }
  }
  search(query: string, previous = false) {
    this.scene?.bus.dispatch('find', {
      source: this,
      type: 'again',
      query,
      caseSensitive: false,
      entireWord: false,
      highlightAll: true,
      findPrevious: previous,
      matchDiacritics: false,
    });
  }
  async outline(): Promise<Outline[]> {
    return (await this.scene?.pdf.getOutline()) ?? [];
  }
  destination(dest: unknown) {
    if (typeof dest === 'string' || Array.isArray(dest))
      void this.scene?.link.goToDestination(dest);
  }
  citation(
    action: 'hold' | 'leave' | 'hover' | 'unhover' | 'go' | 'dismiss' | 'close',
    label?: string,
  ) {
    const citations = this.scene?.citations;
    if (action === 'close') citations?.dismiss(true);
    else if (action === 'dismiss') citations?.dismiss();
    else if (action === 'go') citations?.go(label);
    else citations?.[action]();
  }
  async preparePrint(
    container: HTMLElement,
    onProgress: (current: number, total: number) => void,
    signal: AbortSignal,
  ): Promise<PrintJob> {
    const scene = this.scene;
    if (!scene) throw new Error('No PDF document loaded');
    const pdf = scene.pdf;
    const total = pdf.numPages;
    const userRotation = scene.viewer.pagesRotation;
    const canvas = document.createElement('canvas');
    const urls: string[] = [];
    const cleanup = () => {
      for (const url of urls) URL.revokeObjectURL(url);
      urls.length = 0;
      container.replaceChildren();
    };
    const abortError = () => new DOMException('Print cancelled', 'AbortError');
    try {
      container.replaceChildren();
      for (let pageNumber = 1; pageNumber <= total; pageNumber++) {
        if (signal.aborted || this.scene !== scene) throw abortError();
        onProgress(pageNumber, total);
        const page = await pdf.getPage(pageNumber);
        if (signal.aborted || this.scene !== scene) throw abortError();
        const pageRotation = (page.rotate + userRotation) % 360;
        const unit = page.getViewport({ scale: 1, rotation: pageRotation });
        const maxScale = Math.sqrt(
          MAX_PRINT_CANVAS_PIXELS / Math.max(1, unit.width * unit.height),
        );
        const viewport = page.getViewport({
          scale: Math.min(PRINT_SCALE, maxScale),
          rotation: pageRotation,
        });
        canvas.width = Math.max(1, Math.floor(viewport.width));
        canvas.height = Math.max(1, Math.floor(viewport.height));
        const ctx = canvas.getContext('2d', { alpha: false });
        if (!ctx) throw new Error('Could not get 2d canvas context');
        const renderTask = page.render({
          canvas,
          canvasContext: ctx,
          viewport,
          intent: 'print',
          background: white,
        });
        const cancel = () => renderTask.cancel();
        signal.addEventListener('abort', cancel, { once: true });
        try {
          await renderTask.promise;
        } finally {
          signal.removeEventListener('abort', cancel);
        }
        if (signal.aborted || this.scene !== scene) throw abortError();
        const blob = await new Promise<Blob>((resolve, reject) =>
          canvas.toBlob(
            (value) =>
              value
                ? resolve(value)
                : reject(new Error(`Could not encode PDF page ${pageNumber}`)),
            'image/png',
          ),
        );
        if (signal.aborted || this.scene !== scene) throw abortError();
        const url = URL.createObjectURL(blob);
        urls.push(url);
        const sheet = document.createElement('div');
        sheet.className = 'pdf-print-sheet';
        const img = document.createElement('img');
        img.className = 'pdf-print-page';
        img.alt = `Page ${pageNumber}`;
        const loaded = new Promise<void>((resolve) => {
          img.addEventListener('load', () => resolve(), { once: true });
          img.addEventListener('error', () => resolve(), { once: true });
        });
        img.src = url;
        if (!img.complete) {
          await Promise.race([
            loaded,
            new Promise<void>((resolve) => setTimeout(resolve, 1000)),
          ]);
        }
        await Promise.race([
          img.decode().catch(() => {}),
          new Promise<void>((resolve) => setTimeout(resolve, 100)),
        ]);
        sheet.append(img);
        container.append(sheet);
      }
      await frame();
      if (signal.aborted || this.scene !== scene) throw abortError();
      return { pages: total, cleanup };
    } catch (error) {
      cleanup();
      throw error;
    } finally {
      canvas.width = 0;
      canvas.height = 0;
    }
  }
  async clear() {
    ++this.ticket;
    this.history = [];
    const old = this.scene;
    this.scene = undefined;
    if (old) {
      old.citations?.dispose();
      old.viewer.setDocument(null as unknown as PDFDocumentProxy);
      old.abort.abort();
      old.container.remove();
      await old.task.destroy();
    }
  }
}
