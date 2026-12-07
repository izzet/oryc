import type { Comment, CommentAnchor } from '../types';

export type MarkdownComment = Comment & {
  anchor: Extract<CommentAnchor, { kind: 'markdown' }>;
};

export interface MarkdownSelectionDraft {
  anchor: Extract<CommentAnchor, { kind: 'markdown' }>;
  pillX: number;
  pillY: number;
}

interface TextSegment {
  node: Text;
  start: number;
  end: number;
}

const HEADING_SELECTOR = 'h1, h2, h3, h4, h5, h6';
const BLOCK_SELECTOR =
  'p, li, blockquote, pre, h1, h2, h3, h4, h5, h6, td, th, dt, dd';

export function headingTitle(heading: HTMLElement): string {
  const walker = document.createTreeWalker(heading, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      const parent = node.parentElement;
      if (parent?.closest('[data-oryc-ui]')) {
        return NodeFilter.FILTER_REJECT;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  let value = '';
  let current: Node | null;
  while ((current = walker.nextNode())) {
    value += current.textContent ?? '';
  }
  return value.trim();
}

export function articleHeadings(
  root: HTMLElement | DocumentFragment,
): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(HEADING_SELECTOR));
}

export function findHeadingElement(
  article: HTMLElement,
  title: string,
): HTMLElement | undefined {
  return articleHeadings(article).find((node) => headingTitle(node) === title);
}

export function nearestHeadingForNode(
  article: HTMLElement,
  node: Node,
): HTMLElement | null {
  const headings = articleHeadings(article);
  let match: HTMLElement | null = null;
  for (const heading of headings) {
    if (heading.contains(node)) return heading;
    const position = heading.compareDocumentPosition(node);
    if (position & Node.DOCUMENT_POSITION_FOLLOWING) {
      match = heading;
    } else {
      break;
    }
  }
  return match;
}

function closestBlockElement(node: Node, root: HTMLElement): Element | null {
  let current: Node | null = node.parentElement;
  while (current && current !== root) {
    if (current instanceof Element && current.matches(BLOCK_SELECTOR)) {
      return current;
    }
    current = current.parentElement;
  }
  return null;
}

function collectSectionSegments(
  article: HTMLElement,
  targetHeading: HTMLElement | null,
): { text: string; segments: TextSegment[] } {
  const walker = document.createTreeWalker(article, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      const parent = node.parentElement;
      if (!parent || parent.closest('[data-oryc-ui]')) {
        return NodeFilter.FILTER_REJECT;
      }
      if (!node.textContent) return NodeFilter.FILTER_SKIP;
      if (nearestHeadingForNode(article, node) !== targetHeading) {
        return NodeFilter.FILTER_SKIP;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });

  const segments: TextSegment[] = [];
  let text = '';
  let lastBlock: Element | null = null;
  let current: Node | null;
  while ((current = walker.nextNode())) {
    const textNode = current as Text;
    const block = closestBlockElement(textNode, article);
    if (segments.length > 0 && block !== lastBlock) {
      text += '\n';
    }
    lastBlock = block;
    const content = textNode.textContent ?? '';
    const start = text.length;
    const end = start + content.length;
    segments.push({ node: textNode, start, end });
    text += content;
  }
  return { text, segments };
}

function offsetInSection(
  segments: TextSegment[],
  targetNode: Node,
  targetOffset: number,
): number | null {
  for (const segment of segments) {
    if (segment.node === targetNode) {
      return segment.start + targetOffset;
    }
  }
  const range = document.createRange();
  for (const segment of segments) {
    range.setStart(segment.node, 0);
    if (range.comparePoint(targetNode, targetOffset) <= 0) {
      return segment.start;
    }
  }
  return null;
}

export function markdownSelectionFromDom(
  selection: Selection | null,
  article: HTMLElement,
  scrollContainer: HTMLElement,
): MarkdownSelectionDraft | null {
  if (!selection || selection.isCollapsed || !selection.rangeCount) return null;
  const range = selection.getRangeAt(0);
  const startElement =
    range.startContainer instanceof Element
      ? range.startContainer
      : range.startContainer.parentElement;
  if (
    !startElement ||
    !article.contains(startElement) ||
    startElement.closest('[data-oryc-ui]')
  ) {
    return null;
  }
  const quote = selection.toString().trim();
  if (!quote) return null;

  const headingEl = nearestHeadingForNode(article, range.startContainer);
  const heading = headingEl ? headingTitle(headingEl) : null;
  const { text, segments } = collectSectionSegments(article, headingEl);

  let occurrence = 1;
  const selectionStart = offsetInSection(
    segments,
    range.startContainer,
    range.startOffset,
  );
  if (selectionStart !== null) {
    let cursor = 0;
    while (cursor <= text.length) {
      const idx = text.indexOf(quote, cursor);
      if (idx === -1 || idx >= selectionStart) break;
      occurrence += 1;
      cursor = idx + 1;
    }
  }

  const rect = range.getBoundingClientRect();
  const containerRect = scrollContainer.getBoundingClientRect();
  const pillX = Math.max(
    8,
    Math.min(
      scrollContainer.clientWidth - 130,
      rect.left - containerRect.left + scrollContainer.scrollLeft,
    ),
  );
  const pillY = Math.max(
    8,
    rect.top - containerRect.top + scrollContainer.scrollTop - 36,
  );

  return {
    anchor: {
      kind: 'markdown',
      heading,
      quote,
      occurrence,
    },
    pillX,
    pillY,
  };
}

function findNthMatch(text: string, quote: string, occurrence: number): number {
  let cursor = 0;
  let seen = 0;
  while (cursor <= text.length) {
    const idx = text.indexOf(quote, cursor);
    if (idx === -1) return -1;
    if (seen === occurrence) return idx;
    seen += 1;
    cursor = idx + 1;
  }
  return -1;
}

export function applyMarkdownComments(
  article: HTMLElement,
  comments: Comment[],
  selectedId: string | null,
  onstartheading: (heading: string) => void,
  onselect: (commentId: string) => void,
): () => void {
  const createdUi: HTMLElement[] = [];
  const wrappedMarks: HTMLElement[] = [];
  const decoratedHeadings: HTMLElement[] = [];

  const visible = comments.filter(
    (c): c is MarkdownComment =>
      c.anchor.kind === 'markdown' &&
      (c.status === 'open' || c.id === selectedId),
  );

  for (const headingEl of articleHeadings(article)) {
    const title = headingTitle(headingEl);
    if (!title) continue;

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'oryc-heading-comment-btn';
    btn.dataset.orycUi = 'comment-btn';
    btn.setAttribute('aria-label', `Comment on ${title}`);
    btn.title = `Comment on ${title}`;
    btn.addEventListener('click', (event) => {
      event.preventDefault();
      event.stopPropagation();
      onstartheading(title);
    });
    headingEl.append(btn);
    createdUi.push(btn);

    const headingOnly = visible.filter(
      (c) => c.anchor.heading === title && !c.anchor.quote,
    );
    if (headingOnly.length) {
      headingEl.classList.add('oryc-comment-heading');
      decoratedHeadings.push(headingEl);
      for (const comment of headingOnly) {
        if (comment.id === selectedId) {
          headingEl.classList.add('oryc-comment-selected');
        }
        const badge = document.createElement('button');
        badge.type = 'button';
        badge.className = 'oryc-heading-comment-badge';
        if (comment.id === selectedId) badge.classList.add('selected');
        if (comment.status === 'resolved') badge.classList.add('resolved');
        badge.dataset.orycUi = 'comment-badge';
        badge.dataset.commentId = comment.id;
        badge.dataset.commentBadge = comment.id;
        badge.setAttribute('aria-label', `Comment ${comment.id}`);
        badge.title = `Comment ${comment.id}`;
        badge.addEventListener('click', (event) => {
          event.preventDefault();
          event.stopPropagation();
          onselect(comment.id);
        });
        headingEl.append(badge);
        createdUi.push(badge);
      }
    }
  }

  interface SliceWrap {
    commentId: string;
    selected: boolean;
    resolved: boolean;
    node: Text;
    startOffset: number;
    endOffset: number;
  }

  const wraps: SliceWrap[] = [];
  for (const comment of visible) {
    const quote = comment.anchor.quote;
    if (!quote) continue;
    const headingEl = comment.anchor.heading
      ? (findHeadingElement(article, comment.anchor.heading) ?? null)
      : null;
    if (comment.anchor.heading && !headingEl) continue;

    const { text, segments } = collectSectionSegments(article, headingEl);
    const occurrenceIndex = Math.max(0, (comment.anchor.occurrence ?? 1) - 1);
    let matchStart = findNthMatch(text, quote, occurrenceIndex);
    if (matchStart === -1 && occurrenceIndex > 0) {
      matchStart = text.indexOf(quote);
    }
    if (matchStart === -1) continue;
    const matchEnd = matchStart + quote.length;

    for (const segment of segments) {
      if (segment.end <= matchStart || segment.start >= matchEnd) continue;
      const startOffset = Math.max(0, matchStart - segment.start);
      const endOffset = Math.min(
        segment.end - segment.start,
        matchEnd - segment.start,
      );
      if (endOffset > startOffset) {
        wraps.push({
          commentId: comment.id,
          selected: comment.id === selectedId,
          resolved: comment.status === 'resolved',
          node: segment.node,
          startOffset,
          endOffset,
        });
      }
    }
  }

  // Group slices per text node and apply from back to front so offsets stay exact.
  const byNode = new Map<Text, SliceWrap[]>();
  for (const wrap of wraps) {
    const list = byNode.get(wrap.node) ?? [];
    list.push(wrap);
    byNode.set(wrap.node, list);
  }
  for (const slices of byNode.values()) {
    slices.sort((a, b) => b.startOffset - a.startOffset);
    let currentEnd = Number.POSITIVE_INFINITY;
    for (const slice of slices) {
      const clampedEnd = Math.min(slice.endOffset, currentEnd);
      if (clampedEnd <= slice.startOffset) continue;
      currentEnd = slice.startOffset;
      const range = document.createRange();
      range.setStart(slice.node, slice.startOffset);
      range.setEnd(slice.node, clampedEnd);
      const mark = document.createElement('mark');
      mark.className = 'oryc-comment-quote';
      if (slice.selected) mark.classList.add('selected');
      if (slice.resolved) mark.classList.add('resolved');
      mark.dataset.commentId = slice.commentId;
      mark.title = `Comment ${slice.commentId}`;
      mark.addEventListener('click', (event) => {
        event.stopPropagation();
        onselect(slice.commentId);
      });
      range.surroundContents(mark);
      wrappedMarks.push(mark);
    }
  }

  return () => {
    for (const el of createdUi) el.remove();
    for (const h of decoratedHeadings) {
      h.classList.remove('oryc-comment-heading', 'oryc-comment-selected');
    }
    for (const mark of wrappedMarks) {
      const parent = mark.parentNode;
      if (!parent) continue;
      while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
      mark.remove();
      parent.normalize();
    }
  };
}
