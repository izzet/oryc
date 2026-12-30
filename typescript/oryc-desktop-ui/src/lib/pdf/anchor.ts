// Finds a PDF comment's quoted words again after the file was rebuilt. The words
// decide where a comment is shown; its saved page and boxes are only a hint.
import { mergeScreenLineRects, unionPercentRects } from './comments';
import { marginNumbers } from './margins';
import type { CommentAnchor, PercentRect } from '../types';

type PdfAnchor = Extract<CommentAnchor, { kind: 'pdf' }>;

/** A piece of page text, in page units with the origin at the top left. */
export interface TextRun {
  text: string;
  /** Where the baseline starts, its direction, and how far the text reaches. */
  x: number;
  y: number;
  dx: number;
  dy: number;
  length: number;
  size: number;
  ascent: number;
  /** The share of `length` taken by the first `chars` characters. */
  share?: (chars: number) => number;
}

export interface PageText {
  width: number;
  height: number;
  runs: TextRun[];
}

export type Placement =
  | { state: 'found'; page: number; rect: PercentRect; rects: PercentRect[] }
  | { state: 'missing' }
  | { state: 'ambiguous'; count: number };

interface TextIndex {
  pages: PageText[];
  text: string;
  page: number[];
  run: number[];
  at: number[];
}

export interface PdfTextIndex {
  /** Without line numbers and page numbers. */
  body: TextIndex;
  /** Everything, for quotes saved with those numbers inside them. */
  full: TextIndex;
}

interface Match {
  page: number;
  rects: PercentRect[];
  context: number;
}

// Line breaks, spacing and hyphenation differ between builds of the same words.
const IGNORED = /[\s\u00ad\u2010\u2011-]/;
const MAX_MATCHES = 50;
/** Characters of surrounding text that must agree to tell two matches apart. */
const ENOUGH_CONTEXT = 12;
const CLEAR_LEAD = 8;
/** A shorter quote is too common to follow without its surroundings. */
const SHORT_QUOTE = 16;

function fold(value: string): { text: string; at: number[] } {
  let text = '';
  const at: number[] = [];
  let offset = 0;
  for (const char of value) {
    for (const folded of char.normalize('NFKC')) {
      if (IGNORED.test(folded)) continue;
      text += folded;
      for (let unit = 0; unit < folded.length; unit++) at.push(offset);
    }
    offset += char.length;
  }
  return { text, at };
}

function buildIndex(pages: PageText[]): TextIndex {
  const index: TextIndex = { pages, text: '', page: [], run: [], at: [] };
  const parts: string[] = [];
  pages.forEach((page, pageNumber) => {
    page.runs.forEach((run, runNumber) => {
      const folded = fold(run.text);
      parts.push(folded.text);
      for (const offset of folded.at) {
        index.page.push(pageNumber);
        index.run.push(runNumber);
        index.at.push(offset);
      }
    });
  });
  index.text = parts.join('');
  return index;
}

export function indexPdfText(pages: PageText[]): PdfTextIndex {
  const body = pages.map((page) => {
    const skip = marginNumbers(
      page.runs.map((run) => ({
        text: run.text,
        left: run.x,
        right: run.x + run.length * run.dx,
        top: run.y,
      })),
      page.width,
      page.height,
    );
    return { ...page, runs: page.runs.filter((_, index) => !skip.has(index)) };
  });
  return { body: buildIndex(body), full: buildIndex(pages) };
}

function runBox(page: PageText, run: TextRun, from: number, to: number) {
  const share =
    run.share ?? ((chars: number) => chars / Math.max(1, run.text.length));
  const up = { x: run.dy, y: -run.dx };
  const corners = [share(from), share(to)].flatMap((part) => {
    const x = run.x + run.dx * run.length * part;
    const y = run.y + run.dy * run.length * part;
    return [run.ascent, run.ascent - 1].map((rise) => ({
      x: x + up.x * rise * run.size,
      y: y + up.y * rise * run.size,
    }));
  });
  const xs = corners.map((corner) => corner.x);
  const ys = corners.map((corner) => corner.y);
  return {
    left: Math.max(0, Math.min(...xs)),
    top: Math.max(0, Math.min(...ys)),
    right: Math.min(page.width, Math.max(...xs)),
    bottom: Math.min(page.height, Math.max(...ys)),
  };
}

/** The boxes of a match, on the page where it starts. */
function matchBoxes(index: TextIndex, start: number, end: number) {
  const pageNumber = index.page[start]!;
  const page = index.pages[pageNumber]!;
  const spans = new Map<number, [number, number]>();
  for (let i = start; i < end && index.page[i] === pageNumber; i++) {
    const run = index.run[i]!;
    const at = index.at[i]!;
    const span = spans.get(run);
    if (span) span[1] = at + 1;
    else spans.set(run, [at, at + 1]);
  }
  const boxes = [...spans].map(([run, [from, to]]) =>
    runBox(page, page.runs[run]!, from, to),
  );
  return {
    page: pageNumber + 1,
    rects: mergeScreenLineRects(boxes).map((box) => ({
      x: (box.left / page.width) * 100,
      y: (box.top / page.height) * 100,
      width: ((box.right - box.left) / page.width) * 100,
      height: ((box.bottom - box.top) / page.height) * 100,
    })),
  };
}

function agreement(
  text: string,
  start: number,
  end: number,
  prefix: string,
  suffix: string,
): number {
  let before = 0;
  while (
    before < prefix.length &&
    text[start - 1 - before] === prefix[prefix.length - 1 - before]
  )
    before++;
  let after = 0;
  while (after < suffix.length && text[end + after] === suffix[after]) after++;
  return before + after;
}

function findMatches(
  index: TextIndex,
  quote: string,
  prefix: string,
  suffix: string,
): Match[] {
  const matches: Match[] = [];
  let start = index.text.indexOf(quote);
  while (start >= 0 && matches.length < MAX_MATCHES) {
    const end = start + quote.length;
    matches.push({
      ...matchBoxes(index, start, end),
      context: agreement(index.text, start, end, prefix, suffix),
    });
    start = index.text.indexOf(quote, end);
  }
  return matches;
}

function overlaps(a: PercentRect, b: PercentRect): boolean {
  const width = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
  const height = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
  return width > 0 && height > 0 && width * height > a.width * a.height * 0.4;
}

function savedBoxes(anchor: PdfAnchor): PercentRect[] {
  if (anchor.rects?.length) return anchor.rects;
  return anchor.rect ? [anchor.rect] : [];
}

function found(anchor: PdfAnchor, match: Match): Placement {
  const rect = unionPercentRects(match.rects);
  if (!rect) return { state: 'missing' };
  // Where the text has not moved, keep the exact boxes of the selection.
  const saved = savedBoxes(anchor);
  const old = unionPercentRects(saved);
  const unmoved =
    old !== null &&
    match.page === anchor.page &&
    (['x', 'y', 'width', 'height'] as const).every(
      (key) => Math.abs(old[key] - rect[key]) < 1,
    );
  return {
    state: 'found',
    page: match.page,
    rect: unmoved ? old : rect,
    rects: unmoved ? saved : match.rects,
  };
}

export function locateQuote(index: PdfTextIndex, anchor: PdfAnchor): Placement {
  const quote = fold(anchor.quote ?? '').text;
  if (!quote) return { state: 'missing' };
  const prefix = fold(anchor.prefix ?? '').text;
  const suffix = fold(anchor.suffix ?? '').text;
  let matches = findMatches(index.body, quote, prefix, suffix);
  if (!matches.length) matches = findMatches(index.full, quote, prefix, suffix);
  if (!matches.length) return { state: 'missing' };

  const saved = savedBoxes(anchor);
  const inPlace = matches.filter(
    (match) =>
      match.page === anchor.page &&
      match.rects.some((rect) => saved.some((old) => overlaps(rect, old))),
  );
  const only = matches.length === 1 ? matches[0]! : undefined;
  const ambiguous: Placement = { state: 'ambiguous', count: matches.length };

  if (prefix || suffix) {
    const enough = Math.min(ENOUGH_CONTEXT, prefix.length + suffix.length);
    const unchanged = inPlace.find((match) => match.context >= enough);
    if (unchanged) return found(anchor, unchanged);
    const [best, next] = [...matches].sort((a, b) => b.context - a.context);
    if (
      best!.context >= enough &&
      best!.context - (next?.context ?? 0) >= CLEAR_LEAD
    )
      return found(anchor, best!);
    if (!only) return ambiguous;
  } else {
    // No surroundings were saved: an agent's comment, or an older one.
    if (inPlace.length === 1) return found(anchor, inPlace[0]!);
    const onPage = matches.filter((match) => match.page === anchor.page);
    if (!saved.length && onPage.length === 1) return found(anchor, onPage[0]!);
    if (!only) return ambiguous;
  }
  // One match elsewhere. A short quote there may be a different passage.
  if (saved.length && !inPlace.length && quote.length < SHORT_QUOTE)
    return { state: 'missing' };
  return found(anchor, only);
}
