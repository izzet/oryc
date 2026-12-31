import type { PDFDocumentProxy } from 'pdfjs-dist';
import type { EventBus, PDFLinkService } from 'pdfjs-dist/web/pdf_viewer.mjs';
import { CitationResolver } from './citations';
import type { Citation, CitationPreview } from './citations';

/** DOM assumptions about PDF.js annotations are confined to this adapter. */
export class CitationInteractions {
  private resolver: CitationResolver;
  private abort = new AbortController();
  private known = new WeakMap<HTMLAnchorElement, Citation>();
  private checked = new WeakSet<HTMLAnchorElement>();
  private attemptedRange = new WeakSet<HTMLAnchorElement>();
  private pendingAnchors: HTMLAnchorElement[] = [];
  private queuedAnchors = new WeakSet<HTMLAnchorElement>();
  private draining = false;
  private pointerMoveFrame = 0;
  private lastPointerMove?: PointerEvent;
  private groups = new Map<
    string,
    { anchors: HTMLAnchorElement[]; primary: HTMLAnchorElement; range?: Range }
  >();
  private anchor?: HTMLAnchorElement;
  private preview?: CitationPreview;
  private request = 0;
  private openTimer?: ReturnType<typeof setTimeout>;
  private closeTimer?: ReturnType<typeof setTimeout>;
  private pointerInPreview = false;
  private disposed = false;
  private restoringFocus = false;
  private scrollLeft = 0;
  private scrollTop = 0;
  private pointerX = NaN;
  private pointerY = NaN;
  private pointerMoved = false;
  /** The page has scrolled since the mouse last moved. */
  private scrolledUnderPointer = false;
  private resize: ResizeObserver;

  constructor(
    private host: HTMLElement,
    private container: HTMLElement,
    pdf: PDFDocumentProxy,
    private bus: EventBus,
    private link: PDFLinkService,
    private publish: (preview?: CitationPreview) => void,
  ) {
    this.resolver = new CitationResolver(pdf);
    const signal = this.abort.signal;
    for (const type of ['pointerover', 'pointermove'] as const)
      container.addEventListener(type, (e) => this.track(e), {
        signal,
        capture: true,
      });
    container.addEventListener('pointerover', (e) => this.enter(e), { signal });
    // The dash between linked range endpoints is often ordinary PDF text. Hit
    // test the endpoint union without adding an overlay that could steal clicks.
    container.addEventListener(
      'pointermove',
      (e) => {
        if (!this.groups.size) return;
        if (this.find(e.target)) return;
        this.lastPointerMove = e;
        if (this.pointerMoveFrame) return;
        this.pointerMoveFrame = requestAnimationFrame(() => {
          this.pointerMoveFrame = 0;
          const event = this.lastPointerMove;
          this.lastPointerMove = undefined;
          if (!event || this.disposed) return;
          if (this.groupAnchor(event)) this.enter(event);
          else if (this.preview?.citation.group) this.leave();
        });
      },
      { signal },
    );
    container.addEventListener('pointerleave', () => this.leave(), { signal });
    container.addEventListener('focusin', (e) => this.enter(e), { signal });
    container.addEventListener('pointerout', (e) => this.exit(e), { signal });
    container.addEventListener('focusout', (e) => this.exit(e), { signal });
    container.addEventListener(
      'click',
      (e) => {
        // Dismiss before PDF.js handles the link; keep its native navigation.
        if (this.find(e.target)) this.dismiss();
      },
      {
        signal,
        capture: true,
      },
    );
    this.scrollLeft = container.scrollLeft;
    this.scrollTop = container.scrollTop;
    container.addEventListener(
      'scroll',
      () => {
        if (!this.scrolled()) return;
        this.scrollLeft = container.scrollLeft;
        this.scrollTop = container.scrollTop;
        this.scrolledUnderPointer = true;
        this.dismiss();
      },
      {
        signal,
        passive: true,
      },
    );
    document.addEventListener(
      'pointerdown',
      (e) => {
        const target = e.target as Element;
        if (
          !target.closest('.citation-preview') &&
          !this.anchor?.contains(target)
        )
          this.dismiss();
      },
      { signal },
    );
    document.addEventListener(
      'keydown',
      (e) => {
        if (e.key === 'Escape' && this.preview) {
          e.preventDefault();
          e.stopImmediatePropagation();
          this.dismiss(true);
        } else if (
          e.key === 'Tab' &&
          !e.shiftKey &&
          this.preview &&
          document.activeElement === this.anchor
        ) {
          const button = this.host.querySelector<HTMLButtonElement>(
            '.citation-preview button',
          );
          if (button) {
            e.preventDefault();
            button.focus();
          }
        } else if (
          e.key === 'Tab' &&
          e.shiftKey &&
          this.preview &&
          e.target === this.host.querySelector('.citation-preview button') &&
          this.anchor?.isConnected
        ) {
          e.preventDefault();
          this.anchor.focus({ preventScroll: true });
        }
      },
      { signal, capture: true },
    );
    this.bus.on('annotationlayerrendered', this.annotationRendered);
    this.bus.on('textlayerrendered', this.textRendered);
    this.bus.on('scalechanging', this.layoutChanged);
    this.bus.on('rotationchanging', this.layoutChanged);
    let width = host.clientWidth,
      height = host.clientHeight;
    this.resize = new ResizeObserver(() => {
      if (width === host.clientWidth && height === host.clientHeight) return;
      width = host.clientWidth;
      height = host.clientHeight;
      if (this.preview && this.anchor?.isConnected)
        this.show(this.anchor, this.preview.citation);
      else this.dismiss();
    });
    this.resize.observe(host);
    this.rendered();
  }

  private annotationRendered = (event?: { pageNumber?: number }) => {
    this.rendered(event?.pageNumber, false);
  };
  private textRendered = (event?: { pageNumber?: number }) => {
    this.rendered(event?.pageNumber, true);
  };

  private rendered = (pageNumber?: number, textUpdated = true) => {
    const scope =
      pageNumber !== undefined
        ? this.container.querySelector<HTMLElement>(
            `.page[data-page-number="${pageNumber}"]`,
          )
        : this.container;
    for (const [key, group] of this.groups) {
      if (!group.primary.isConnected) {
        this.groups.delete(key);
        continue;
      }
      if (scope && scope !== this.container && !scope.contains(group.primary)) {
        continue;
      }
      if (textUpdated) {
        this.attemptedRange.delete(group.primary);
      }
      if (
        (!group.range?.startContainer.isConnected ||
          !group.range.endContainer.isConnected) &&
        !this.attemptedRange.has(group.primary)
      ) {
        const citation = this.known.get(group.primary);
        if (citation) this.registerGroup(group.primary, citation);
      }
    }
    if (!scope) return;
    const anchors = scope.querySelectorAll<HTMLAnchorElement>(
      '.annotationLayer [data-annotation-id] a',
    );
    for (const anchor of anchors) {
      if (
        !this.known.has(anchor) &&
        !this.checked.has(anchor) &&
        !this.queuedAnchors.has(anchor)
      ) {
        this.queuedAnchors.add(anchor);
        this.pendingAnchors.push(anchor);
      }
    }
    void this.drainQueue();
  };

  private async drainQueue() {
    if (this.draining) return;
    this.draining = true;
    try {
      while (!this.disposed && this.pendingAnchors.length) {
        const anchor = this.pendingAnchors.shift()!;
        this.queuedAnchors.delete(anchor);
        if (
          !anchor.isConnected ||
          this.known.has(anchor) ||
          this.checked.has(anchor)
        ) {
          continue;
        }
        await this.classify(anchor, false);
      }
    } finally {
      this.draining = false;
    }
  }
  private layoutChanged = () => this.dismiss();

  private find(target: EventTarget | null) {
    return target instanceof Element
      ? (target.closest<HTMLAnchorElement>(
          '.annotationLayer [data-annotation-id] a',
        ) ?? undefined)
      : undefined;
  }
  private async classify(
    anchor: HTMLAnchorElement,
    highPriority = true,
  ): Promise<Citation | undefined> {
    const existing = this.known.get(anchor);
    if (existing) return existing;
    if (this.checked.has(anchor)) return undefined;
    const id = anchor.closest<HTMLElement>('[data-annotation-id]')?.dataset
      .annotationId;
    const page = Number(
      anchor.closest<HTMLElement>('.page[data-page-number]')?.dataset
        .pageNumber,
    );
    if (!id || !page) return;
    const result = await this.resolver.inspect(page, id, highPriority);
    if (this.disposed || !anchor.isConnected) return;
    if (!result) {
      this.checked.add(anchor);
      return;
    }
    this.known.set(anchor, result);
    this.highlight(anchor);
    this.registerGroup(anchor, result);
    anchor.dataset.citationPreview = 'true';
    // An empty title blocks PDF.js's native tooltip and inherited titles.
    anchor.title = '';
    anchor.setAttribute('aria-haspopup', 'dialog');
    if (!anchor.hasAttribute('aria-label'))
      anchor.setAttribute('aria-label', `Reference ${result.reference.label}`);
    return result;
  }
  private registerGroup(anchor: HTMLAnchorElement, result: Citation) {
    if (result.group) {
      this.attemptedRange.add(anchor);
      const range = this.groupRange(anchor, result);
      this.groups.set(result.group.key, {
        anchors: this.groupAnchors(anchor, result),
        primary: anchor,
        range,
      });
      if (range) {
        const rects = [...range.getClientRects()];
        const pageAnchors = [
          ...anchor
            .closest('.page')!
            .querySelectorAll<HTMLAnchorElement>('.annotationLayer a'),
        ];
        // Separate DOM geometry reads from attribute writes to avoid layout thrashing.
        const matching: HTMLAnchorElement[] = [];
        for (const a of pageAnchors) {
          const bounds = a.getBoundingClientRect();
          const x = (bounds.left + bounds.right) / 2,
            y = (bounds.top + bounds.bottom) / 2;
          if (
            rects.some(
              (r) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom,
            )
          ) {
            matching.push(a);
          }
        }
        for (const a of matching) {
          a.title = '';
          this.highlight(a);
        }
      }
      anchor.dataset.citationGroup = result.group.label;
    }
  }
  private highlight(anchor: HTMLAnchorElement) {
    anchor.dataset.citationHighlight = 'true';
    const annotation = anchor.closest<HTMLElement>('.linkAnnotation');
    if (annotation) annotation.dataset.citationHighlight = 'true';
  }
  private groupAnchors(anchor: HTMLAnchorElement, citation: Citation) {
    const ids = citation.group?.annotationIds;
    if (!ids) return [anchor];
    return [
      ...anchor
        .closest('.page')!
        .querySelectorAll<HTMLAnchorElement>(
          '.annotationLayer [data-annotation-id] a',
        ),
    ].filter((a) =>
      ids.includes(
        a.closest<HTMLElement>('[data-annotation-id]')!.dataset.annotationId!,
      ),
    );
  }
  private groupRange(
    anchor: HTMLAnchorElement,
    citation: Citation,
  ): Range | undefined {
    const layer = anchor.closest('.page')?.querySelector('.textLayer');
    if (!layer || !citation.group) return;
    const walker = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT);
    const nodes: { node: Node; start: number; end: number }[] = [];
    let text = '',
      node: Node | null;
    while ((node = walker.nextNode())) {
      const start = text.length;
      text += node.textContent ?? '';
      nodes.push({ node, start, end: text.length });
    }
    const anchorRect = anchor.getBoundingClientRect();
    for (const match of text.matchAll(/\[([\d\s,–—−-]+)\]/g)) {
      if (
        match[1].replace(/\s+/g, '') !==
        citation.group.label.replace(/\s+/g, '')
      )
        continue;
      const first = nodes.find((n) => n.end > match.index);
      const end = match.index + match[0].length;
      const last = nodes.find((n) => n.end >= end);
      if (!first || !last) continue;
      const range = document.createRange();
      range.setStart(first.node, match.index - first.start);
      range.setEnd(last.node, end - last.start);
      if (
        [...range.getClientRects()].some(
          (r) =>
            r.left <= anchorRect.right &&
            r.right >= anchorRect.left &&
            r.top <= anchorRect.bottom &&
            r.bottom >= anchorRect.top,
        )
      )
        return range;
    }
  }
  private groupRects(group: { anchors: HTMLAnchorElement[]; range?: Range }) {
    if (
      group.range?.startContainer.isConnected &&
      group.range.endContainer.isConnected
    ) {
      const rects = [...group.range.getClientRects()].filter(
        (r) => r.width > 0 && r.height > 0,
      );
      if (rects.length) return rects;
    }
    return group.anchors
      .filter((a) => a.isConnected)
      .map((a) => a.getBoundingClientRect());
  }
  private groupAnchor(event: Event) {
    if (!(event instanceof MouseEvent) || !this.groups.size) return;
    const page =
      event.target instanceof Element ? event.target.closest('.page') : null;
    if (!page) return;
    for (const group of this.groups.values()) {
      if (!group.primary.isConnected) continue;
      if (!page.contains(group.primary)) continue;
      const rects = this.groupRects(group);
      if (!rects.length) continue;
      if (
        rects.some(
          (r) =>
            event.clientX >= r.left - 2 &&
            event.clientX <= r.right + 2 &&
            event.clientY >= r.top &&
            event.clientY <= r.bottom,
        )
      )
        return group.primary;
    }
  }
  private scrolled() {
    return (
      this.container.scrollLeft !== this.scrollLeft ||
      this.container.scrollTop !== this.scrollTop
    );
  }
  /**
   * Scrolling a page under a still mouse makes the browser report a hover for
   * whatever arrives there. Only a mouse that moved asks for a preview.
   */
  private track(event: PointerEvent) {
    this.pointerMoved =
      event.clientX !== this.pointerX || event.clientY !== this.pointerY;
    if (!this.pointerMoved) return;
    this.pointerX = event.clientX;
    this.pointerY = event.clientY;
    if (!this.scrolledUnderPointer) return;
    this.scrolledUnderPointer = false;
    // The mouse is already on the link, so no `pointerover` will follow.
    if (event.type === 'pointermove') this.enter(event);
  }
  private enter(event: Event) {
    const direct = this.find(event.target);
    const anchor =
      direct && this.known.has(direct)
        ? direct
        : (this.groupAnchor(event) ?? direct);
    if (!anchor || this.restoringFocus) return;
    if (event instanceof PointerEvent) {
      if (event.pointerType !== 'mouse' || this.scrolledUnderPointer) return;
      // The scroll event itself can arrive after the hover it caused.
      if (!this.pointerMoved && this.scrolled()) return;
    }
    if (
      event instanceof MouseEvent &&
      event.relatedTarget instanceof Node &&
      anchor.contains(event.relatedTarget)
    )
      return;
    this.hold();
    this.scrollLeft = this.container.scrollLeft;
    this.scrollTop = this.container.scrollTop;
    if (anchor === this.anchor) return;
    const known = this.known.get(anchor);
    if (known?.group && known.group.key === this.preview?.citation.group?.key) {
      this.show(anchor, known);
      return;
    }
    clearTimeout(this.openTimer);
    this.anchor?.setAttribute('aria-expanded', 'false');
    this.preview = undefined;
    this.publish(undefined);
    this.anchor = anchor;
    const request = ++this.request;
    void this.classify(anchor).then((citation) => {
      if (!citation || request !== this.request || this.disposed) return;
      this.openTimer = setTimeout(() => {
        if (request === this.request && anchor.isConnected && !this.disposed)
          this.show(anchor, citation);
      }, 300);
    });
  }
  private exit(event: MouseEvent | FocusEvent) {
    const anchor = this.find(event.target);
    if (!anchor) return;
    if (
      event.relatedTarget instanceof Element &&
      (anchor.contains(event.relatedTarget) ||
        event.relatedTarget.closest('.citation-preview'))
    )
      return;
    this.leave();
  }
  private show(anchor: HTMLAnchorElement, citation: Citation) {
    this.hold();
    clearTimeout(this.openTimer);
    const bounds = this.host.getBoundingClientRect();
    const group = citation.group && this.groups.get(citation.group.key);
    const rects = group
      ? this.groupRects(group)
      : [anchor.getBoundingClientRect()];
    const rect = {
      left: Math.min(...rects.map((r) => r.left)),
      right: Math.max(...rects.map((r) => r.right)),
      top: Math.min(...rects.map((r) => r.top)),
      bottom: Math.max(...rects.map((r) => r.bottom)),
    };
    this.anchor?.setAttribute('aria-expanded', 'false');
    this.anchor = anchor;
    anchor.setAttribute('aria-expanded', 'true');
    anchor.setAttribute('aria-controls', 'oryc-citation-preview');
    this.preview = {
      id: ++this.request,
      anchor: {
        left: rect.left - bounds.left,
        right: rect.right - bounds.left,
        top: rect.top - bounds.top,
        bottom: rect.bottom - bounds.top,
      },
      citation,
    };
    this.publish(this.preview);
  }
  hold() {
    clearTimeout(this.closeTimer);
    this.closeTimer = undefined;
  }
  hover() {
    this.pointerInPreview = true;
    this.hold();
  }
  unhover() {
    this.pointerInPreview = false;
    this.leave();
  }
  leave() {
    if (this.closeTimer) return;
    this.closeTimer = setTimeout(() => {
      this.closeTimer = undefined;
      // Disabling a focused pager button can blur it without the pointer ever
      // leaving the card. Pointer and keyboard occupancy are independent.
      if (this.pointerInPreview) return;
      const focused = document.activeElement;
      if (
        focused &&
        (focused === this.anchor ||
          this.host.querySelector('.citation-preview')?.contains(focused))
      )
        return;
      this.dismiss();
    }, 180);
  }
  dismiss(restoreFocus = false) {
    this.pointerInPreview = false;
    ++this.request;
    clearTimeout(this.openTimer);
    this.hold();
    const anchor = this.anchor;
    anchor?.setAttribute('aria-expanded', 'false');
    this.anchor = undefined;
    this.preview = undefined;
    this.publish(undefined);
    if (restoreFocus && anchor?.isConnected) {
      this.restoringFocus = true;
      anchor.focus({ preventScroll: true });
      this.restoringFocus = false;
    }
  }
  go(label?: string) {
    const citation = this.preview?.citation;
    const destination =
      label && citation?.group
        ? citation.group.entries.find((e) => e.label === label)?.destination
        : citation?.destination;
    this.dismiss();
    if (!this.disposed && destination)
      void this.link.goToDestination(destination);
  }
  dispose() {
    this.disposed = true;
    cancelAnimationFrame(this.pointerMoveFrame);
    this.pointerMoveFrame = 0;
    this.lastPointerMove = undefined;
    this.pendingAnchors.length = 0;
    this.dismiss();
    this.abort.abort();
    this.resize.disconnect();
    this.resolver.dispose();
    this.groups.clear();
    this.bus.off('annotationlayerrendered', this.annotationRendered);
    this.bus.off('textlayerrendered', this.textRendered);
    this.bus.off('scalechanging', this.layoutChanged);
    this.bus.off('rotationchanging', this.layoutChanged);
  }
}
