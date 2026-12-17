import { articleHeadings, headingTitle } from './comments';

export interface MarkdownOutlineItem {
  id: string;
  title: string;
  level: number;
  index: number;
}

interface TextSegment {
  node: Text;
  start: number;
  end: number;
}

export interface FindTextIndex {
  haystack: string;
  segments: TextSegment[];
}

const BLOCK_TAGS = new Set([
  'P',
  'LI',
  'BLOCKQUOTE',
  'PRE',
  'H1',
  'H2',
  'H3',
  'H4',
  'H5',
  'H6',
  'TD',
  'TH',
  'DT',
  'DD',
]);
const HIGHLIGHT_ALL = 'oryc-find';
const HIGHLIGHT_CURRENT = 'oryc-find-current';
const HIGHLIGHT_CODE_MATCH = 'oryc-code-match';
const WORD_CHAR = /[A-Za-z0-9_$]/;
const WORD_ONLY = /^[A-Za-z0-9_$]+$/;

export interface CodeTextIndex {
  text: string;
  segments: TextSegment[];
}

export function extractMarkdownOutline(
  root: HTMLElement | DocumentFragment,
): MarkdownOutlineItem[] {
  const headings = articleHeadings(root);
  const items: MarkdownOutlineItem[] = [];
  for (const [index, heading] of headings.entries()) {
    const title = headingTitle(heading);
    if (!title) continue;
    items.push({
      id: heading.id,
      title,
      level: Number(heading.tagName.slice(1)) || 1,
      index,
    });
  }
  return items;
}

function isIgnoredUiElement(element: Element): boolean {
  return (
    element.hasAttribute('data-oryc-ui') ||
    element.hasAttribute('data-oryc-copy') ||
    element.hasAttribute('data-oryc-expand') ||
    element.classList.contains('markdown-image-loading')
  );
}

function closestBlockElement(node: Node, root: HTMLElement): Element | null {
  let current: Element | null = node.parentElement;
  while (current && current !== root) {
    if (BLOCK_TAGS.has(current.tagName)) {
      return current;
    }
    current = current.parentElement;
  }
  return null;
}

export function buildFindIndex(container: HTMLElement): FindTextIndex {
  const walker = document.createTreeWalker(
    container,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
    {
      acceptNode(node) {
        if (node instanceof Element) {
          return isIgnoredUiElement(node)
            ? NodeFilter.FILTER_REJECT
            : NodeFilter.FILTER_SKIP;
        }
        return node.textContent
          ? NodeFilter.FILTER_ACCEPT
          : NodeFilter.FILTER_SKIP;
      },
    },
  );

  const segments: TextSegment[] = [];
  let text = '';
  let lastBlock: Element | null = null;
  let current: Node | null;
  while ((current = walker.nextNode())) {
    const textNode = current as Text;
    const block = closestBlockElement(textNode, container);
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

  return { haystack: text.toLowerCase(), segments };
}

export function searchFindIndex(
  index: FindTextIndex,
  rawQuery: string,
  limit = 2000,
): Range[] {
  const needle = rawQuery.toLowerCase();
  if (!needle || !index.segments.length) return [];

  const { haystack, segments } = index;
  const ranges: Range[] = [];
  let cursor = 0;
  let segIndex = 0;

  while (cursor <= haystack.length - needle.length && ranges.length < limit) {
    const matchStart = haystack.indexOf(needle, cursor);
    if (matchStart === -1) break;
    const matchEnd = matchStart + needle.length;
    cursor = matchStart + Math.max(1, needle.length);

    while (
      segIndex < segments.length &&
      segments[segIndex]!.end <= matchStart
    ) {
      segIndex += 1;
    }
    if (segIndex >= segments.length) break;

    const startSeg = segments[segIndex]!;
    if (startSeg.start > matchStart) continue;

    let endSegIndex = segIndex;
    while (
      endSegIndex < segments.length &&
      segments[endSegIndex]!.end < matchEnd
    ) {
      endSegIndex += 1;
    }
    if (endSegIndex >= segments.length) break;

    const endSeg = segments[endSegIndex]!;
    const startOffset = matchStart - startSeg.start;
    const endOffset = Math.min(
      endSeg.node.length,
      Math.max(0, matchEnd - endSeg.start),
    );
    const range = document.createRange();
    range.setStart(startSeg.node, startOffset);
    range.setEnd(endSeg.node, endOffset);
    ranges.push(range);
  }

  return ranges;
}

export function collectFindRanges(
  container: HTMLElement,
  rawQuery: string,
  limit = 2000,
): Range[] {
  if (!rawQuery) return [];
  return searchFindIndex(buildFindIndex(container), rawQuery, limit);
}

export function clearFindHighlights(): void {
  if (typeof CSS === 'undefined' || !('highlights' in CSS)) return;
  CSS.highlights.delete(HIGHLIGHT_ALL);
  CSS.highlights.delete(HIGHLIGHT_CURRENT);
}

export function updateActiveFindHighlight(
  ranges: Range[],
  activeIndex: number,
): void {
  if (
    typeof CSS === 'undefined' ||
    !('highlights' in CSS) ||
    typeof Highlight === 'undefined'
  ) {
    return;
  }
  const active =
    activeIndex >= 0 && activeIndex < ranges.length
      ? ranges[activeIndex]
      : undefined;
  if (active) {
    CSS.highlights.set(HIGHLIGHT_CURRENT, new Highlight(active));
  } else {
    CSS.highlights.delete(HIGHLIGHT_CURRENT);
  }
}

export function applyFindHighlights(
  ranges: Range[],
  activeIndex: number,
): void {
  if (
    typeof CSS === 'undefined' ||
    !('highlights' in CSS) ||
    typeof Highlight === 'undefined'
  ) {
    return;
  }
  if (!ranges.length) {
    clearFindHighlights();
    return;
  }
  CSS.highlights.set(HIGHLIGHT_ALL, new Highlight(...ranges));
  updateActiveFindHighlight(ranges, activeIndex);
}

export function scrollRangeIntoView(
  range: Range,
  scrollContainer: HTMLElement,
): void {
  const rect = range.getBoundingClientRect();
  if (!rect.width && !rect.height) return;
  const containerRect = scrollContainer.getBoundingClientRect();
  const targetTop =
    scrollContainer.scrollTop +
    (rect.top - containerRect.top) -
    scrollContainer.clientHeight / 2 +
    rect.height / 2;
  scrollContainer.scrollTop = Math.max(0, targetTop);
}

export function buildCodeTextIndex(codeEl: HTMLElement): CodeTextIndex {
  const walker = document.createTreeWalker(codeEl, NodeFilter.SHOW_TEXT);
  const segments: TextSegment[] = [];
  let text = '';
  let current: Node | null;
  while ((current = walker.nextNode())) {
    const node = current as Text;
    const content = node.textContent ?? '';
    if (!content) continue;
    const start = text.length;
    const end = start + content.length;
    segments.push({ node, start, end });
    text += content;
  }
  return { text, segments };
}

function offsetInSegments(
  segments: TextSegment[],
  node: Node,
  offset: number,
): number | null {
  for (const seg of segments) {
    if (seg.node === node) return seg.start + offset;
  }
  const probe = document.createRange();
  for (const seg of segments) {
    probe.setStart(seg.node, 0);
    if (probe.comparePoint(node, offset) <= 0) {
      return seg.start;
    }
  }
  return segments.length ? segments[segments.length - 1]!.end : null;
}

export function matchCodeSelection(
  index: CodeTextIndex,
  selection: Selection | null,
  codeEl: HTMLElement,
  limit = 500,
): { total: number; others: Range[] } {
  if (!selection || selection.isCollapsed || !selection.rangeCount) {
    return { total: 0, others: [] };
  }
  const range = selection.getRangeAt(0);
  if (
    !codeEl.contains(range.startContainer) ||
    !codeEl.contains(range.endContainer)
  ) {
    return { total: 0, others: [] };
  }
  const raw = selection.toString();
  if (!raw || /[\r\n]/.test(raw)) return { total: 0, others: [] };
  const needle = raw.trim();
  if (!needle || needle.length > 120) return { total: 0, others: [] };

  const rawStart = offsetInSegments(
    index.segments,
    range.startContainer,
    range.startOffset,
  );
  const rawEnd = offsetInSegments(
    index.segments,
    range.endContainer,
    range.endOffset,
  );
  const leadingTrim = raw.indexOf(needle);
  const selStart = rawStart !== null ? rawStart + Math.max(0, leadingTrim) : -1;
  const selEnd =
    selStart >= 0 ? selStart + needle.length : rawEnd !== null ? rawEnd : -1;

  const { text, segments } = index;
  const isWordSelection =
    WORD_ONLY.test(needle) &&
    (selStart <= 0 || !WORD_CHAR.test(text[selStart - 1] ?? '')) &&
    (selEnd < 0 ||
      selEnd >= text.length ||
      !WORD_CHAR.test(text[selEnd] ?? ''));

  const others: Range[] = [];
  let total = 0;
  let cursor = 0;
  let segIndex = 0;

  while (cursor <= text.length - needle.length && others.length < limit) {
    const matchStart = text.indexOf(needle, cursor);
    if (matchStart === -1) break;
    const matchEnd = matchStart + needle.length;
    cursor = matchStart + Math.max(1, needle.length);

    if (isWordSelection) {
      if (matchStart > 0 && WORD_CHAR.test(text[matchStart - 1] ?? '')) {
        continue;
      }
      if (matchEnd < text.length && WORD_CHAR.test(text[matchEnd] ?? '')) {
        continue;
      }
    }

    total += 1;
    if (selStart >= 0 && matchStart < selEnd && matchEnd > selStart) {
      continue;
    }

    while (
      segIndex < segments.length &&
      segments[segIndex]!.end <= matchStart
    ) {
      segIndex += 1;
    }
    if (segIndex >= segments.length) break;
    const startSeg = segments[segIndex]!;
    if (startSeg.start > matchStart) continue;

    let endSegIndex = segIndex;
    while (
      endSegIndex < segments.length &&
      segments[endSegIndex]!.end < matchEnd
    ) {
      endSegIndex += 1;
    }
    if (endSegIndex >= segments.length) break;

    const endSeg = segments[endSegIndex]!;
    const matchRange = document.createRange();
    matchRange.setStart(startSeg.node, matchStart - startSeg.start);
    matchRange.setEnd(
      endSeg.node,
      Math.min(endSeg.node.length, Math.max(0, matchEnd - endSeg.start)),
    );
    others.push(matchRange);
  }

  return { total, others };
}

export function clearCodeMatchHighlights(): void {
  if (typeof CSS === 'undefined' || !('highlights' in CSS)) return;
  CSS.highlights.delete(HIGHLIGHT_CODE_MATCH);
}

export function applyCodeMatchHighlights(ranges: Range[]): void {
  if (
    typeof CSS === 'undefined' ||
    !('highlights' in CSS) ||
    typeof Highlight === 'undefined'
  ) {
    return;
  }
  if (!ranges.length) {
    clearCodeMatchHighlights();
    return;
  }
  CSS.highlights.set(HIGHLIGHT_CODE_MATCH, new Highlight(...ranges));
}
