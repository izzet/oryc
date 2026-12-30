import type { Comment, CommentAnchor, PercentRect } from '../types';
import { marginNumbers } from './margins';

export type PdfComment = Comment & {
  anchor: Extract<CommentAnchor, { kind: 'pdf' }>;
};

export interface ScreenRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface PdfSelectionDraft {
  anchor: Extract<CommentAnchor, { kind: 'pdf' }>;
  pillX: number;
  pillY: number;
}

function clampPercent(value: number): number {
  return Math.max(0, Math.min(100, value));
}

function normalizeRotation(rotation: number): 0 | 90 | 180 | 270 {
  const normalized = (((Math.round(rotation / 90) * 90) % 360) + 360) % 360;
  if (normalized === 90 || normalized === 180 || normalized === 270) {
    return normalized;
  }
  return 0;
}

export function percentRectToScreenInsets(
  rect: PercentRect,
  rotation: number,
): [number, number, number, number] {
  const { x, y, width, height } = rect;
  switch (normalizeRotation(rotation)) {
    case 90:
      return [100 - y - height, x, height, width];
    case 180:
      return [100 - x - width, 100 - y - height, width, height];
    case 270:
      return [y, 100 - x - width, height, width];
    default:
      return [x, y, width, height];
  }
}

/** @public Used by tools/comments.test.mjs. */
export function screenPercentToUnrotated(
  left: number,
  top: number,
  width: number,
  height: number,
  rotation: number,
): PercentRect {
  const l = clampPercent(left);
  const t = clampPercent(top);
  const r = clampPercent(left + width);
  const b = clampPercent(top + height);
  const w = Math.max(0, r - l);
  const h = Math.max(0, b - t);
  switch (normalizeRotation(rotation)) {
    case 90:
      return { x: t, y: clampPercent(100 - l - w), width: h, height: w };
    case 180:
      return {
        x: clampPercent(100 - l - w),
        y: clampPercent(100 - t - h),
        width: w,
        height: h,
      };
    case 270:
      return { x: clampPercent(100 - t - h), y: l, width: h, height: w };
    default:
      return { x: l, y: t, width: w, height: h };
  }
}

/** @public Used by tools/comments.test.mjs. */
export function unionPercentRects(rects: PercentRect[]): PercentRect | null {
  if (!rects.length) return null;
  let minX = rects[0].x;
  let minY = rects[0].y;
  let maxX = rects[0].x + rects[0].width;
  let maxY = rects[0].y + rects[0].height;
  for (const rect of rects.slice(1)) {
    minX = Math.min(minX, rect.x);
    minY = Math.min(minY, rect.y);
    maxX = Math.max(maxX, rect.x + rect.width);
    maxY = Math.max(maxY, rect.y + rect.height);
  }
  return {
    x: minX,
    y: minY,
    width: Math.max(0, maxX - minX),
    height: Math.max(0, maxY - minY),
  };
}

/** @public Used by tools/comments.test.mjs. */
export function mergeScreenLineRects(rects: ScreenRect[]): ScreenRect[] {
  const valid = rects.filter(
    (rect) => rect.right - rect.left >= 1 && rect.bottom - rect.top >= 1,
  );
  valid.sort((a, b) => a.top - b.top || a.left - b.left);
  const merged: ScreenRect[] = [];
  for (const rect of valid) {
    const previous = merged[merged.length - 1];
    if (!previous) {
      merged.push({ ...rect });
      continue;
    }
    const overlapY =
      Math.min(previous.bottom, rect.bottom) - Math.max(previous.top, rect.top);
    const minHeight = Math.min(
      previous.bottom - previous.top,
      rect.bottom - rect.top,
    );
    const closeHorizontally =
      rect.left <= previous.right + 10 && rect.right >= previous.left - 10;
    if (minHeight > 0 && overlapY >= minHeight * 0.5 && closeHorizontally) {
      previous.left = Math.min(previous.left, rect.left);
      previous.top = Math.min(previous.top, rect.top);
      previous.right = Math.max(previous.right, rect.right);
      previous.bottom = Math.max(previous.bottom, rect.bottom);
    } else {
      merged.push({ ...rect });
    }
  }
  return merged;
}

export function clientRectToUnrotatedPercentRect(
  rect: ScreenRect,
  pageBounds: { left: number; top: number; width: number; height: number },
  rotation: number,
): PercentRect | null {
  if (pageBounds.width <= 0 || pageBounds.height <= 0) return null;
  const clampedLeft = Math.max(pageBounds.left, rect.left);
  const clampedTop = Math.max(pageBounds.top, rect.top);
  const clampedRight = Math.min(pageBounds.left + pageBounds.width, rect.right);
  const clampedBottom = Math.min(
    pageBounds.top + pageBounds.height,
    rect.bottom,
  );
  if (clampedRight - clampedLeft < 1 || clampedBottom - clampedTop < 1) {
    return null;
  }
  const left = ((clampedLeft - pageBounds.left) / pageBounds.width) * 100;
  const top = ((clampedTop - pageBounds.top) / pageBounds.height) * 100;
  const width = ((clampedRight - clampedLeft) / pageBounds.width) * 100;
  const height = ((clampedBottom - clampedTop) / pageBounds.height) * 100;
  return screenPercentToUnrotated(left, top, width, height, rotation);
}

export function commentBoxes(
  anchor: Extract<CommentAnchor, { kind: 'pdf' }>,
): PercentRect[] {
  if (anchor.rects && anchor.rects.length > 0) return anchor.rects;
  if (anchor.rect) return [anchor.rect];
  return [];
}

export function primaryCommentBox(
  anchor: Extract<CommentAnchor, { kind: 'pdf' }>,
): PercentRect | null {
  return anchor.rect ?? unionPercentRects(anchor.rects ?? []);
}

/** Flags the line and page numbers in the rendered text, to leave them out. */
function markMarginNumbers(host: HTMLElement) {
  for (const page of host.querySelectorAll<HTMLElement>('.page')) {
    const spans = Array.from(
      page.querySelectorAll<HTMLElement>('.textLayer span'),
    ).filter((span) => !span.firstElementChild);
    if (!spans.length) continue;
    const bounds = page.getBoundingClientRect();
    const margins = marginNumbers(
      spans.map((span) => {
        const rect = span.getBoundingClientRect();
        return {
          text: span.textContent ?? '',
          left: rect.left - bounds.left,
          right: rect.right - bounds.left,
          top: rect.bottom - bounds.top,
        };
      }),
      bounds.width,
      bounds.height,
    );
    spans.forEach((span, index) =>
      span.toggleAttribute('data-oryc-margin', margins.has(index)),
    );
  }
}

/** A range's words as the reader sees them, without margin numbers. */
function bodyText(range: Range): string {
  const fragment = range.cloneContents();
  for (const number of fragment.querySelectorAll('[data-oryc-margin]'))
    number.remove();
  for (const end of fragment.querySelectorAll('br')) end.replaceWith('\n');
  return fragment.textContent ?? '';
}

/** The page text on either side of a selection. */
function surroundings(
  page: HTMLElement,
  range: Range,
): { prefix: string; suffix: string } {
  const layer = page.querySelector('.textLayer');
  if (!layer?.contains(range.startContainer)) return { prefix: '', suffix: '' };
  const before = document.createRange();
  before.selectNodeContents(layer);
  before.setEnd(range.startContainer, range.startOffset);
  const after = document.createRange();
  after.selectNodeContents(layer);
  after.setStart(range.endContainer, range.endOffset);
  // Count characters, not code units, so none is cut in half.
  return {
    prefix: Array.from(bodyText(before)).slice(-48).join(''),
    suffix: Array.from(bodyText(after)).slice(0, 48).join(''),
  };
}

export function pdfTextSelectionFromDom(
  selection: Selection | null,
  host: HTMLElement,
  rotation: number,
): PdfSelectionDraft | null {
  if (!selection || selection.isCollapsed || !selection.rangeCount) return null;
  const range = selection.getRangeAt(0);
  const startElement =
    range.startContainer instanceof Element
      ? range.startContainer
      : range.startContainer.parentElement;
  const pageEl = startElement?.closest<HTMLElement>('.page[data-page-number]');
  if (!pageEl || !host.contains(pageEl)) return null;
  const pageNumber = Number(pageEl.dataset.pageNumber);
  if (!Number.isFinite(pageNumber) || pageNumber < 1) return null;
  markMarginNumbers(host);
  // A selection of nothing but numbers keeps them.
  const quote = (bodyText(range).trim() || selection.toString())
    .replace(/\s+/g, ' ')
    .trim();
  if (!quote) return null;

  const pageBounds = pageEl.getBoundingClientRect();
  const hostBounds = host.getBoundingClientRect();
  const rawRects = Array.from(range.getClientRects())
    .map((r) => ({
      left: r.left,
      top: r.top,
      right: r.right,
      bottom: r.bottom,
    }))
    .filter(
      (r) =>
        r.right > pageBounds.left &&
        r.left < pageBounds.right &&
        r.bottom > pageBounds.top &&
        r.top < pageBounds.bottom,
    );
  const merged = mergeScreenLineRects(rawRects);
  const rects = merged
    .map((r) => clientRectToUnrotatedPercentRect(r, pageBounds, rotation))
    .filter((r): r is PercentRect => r !== null);
  const union = unionPercentRects(rects);
  if (!union || !rects.length) return null;

  const firstRect = merged[0];
  return {
    anchor: {
      kind: 'pdf',
      page: pageNumber,
      rect: union,
      rects,
      quote,
      ...surroundings(pageEl, range),
    },
    pillX: Math.max(
      8,
      Math.min(hostBounds.width - 130, firstRect.left - hostBounds.left),
    ),
    pillY: Math.max(
      8,
      Math.min(hostBounds.height - 38, firstRect.top - hostBounds.top - 34),
    ),
  };
}
