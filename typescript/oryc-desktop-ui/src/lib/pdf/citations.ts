import type { PDFDocumentProxy, PDFPageProxy } from 'pdfjs-dist';
import {
  extractReference,
  labelsAt,
  numericGroups,
  matchNumericGroup,
  reconstructLines,
  wrappedNumericGroups,
} from './reference-layout';
import type { Fragment, Layout, ReferenceText } from './reference-layout';

type Destination = string | unknown[];
interface Annotation {
  id: string;
  annotationType: number;
  rect: number[];
  dest?: Destination;
}
export interface CitationEntry {
  label: string;
  reference?: ReferenceText;
  destination?: Destination;
}
export interface CitationGroup {
  key: string;
  label: string;
  annotationIds: string[];
  entries: CitationEntry[];
}
export interface Citation {
  destination: Destination;
  reference: ReferenceText;
  group?: CitationGroup;
}
export interface CitationPreview {
  id: number;
  anchor: { left: number; top: number; right: number; bottom: number };
  citation: Citation;
}

export async function pageLayout(page: PDFPageProxy): Promise<Layout> {
  const viewport = page.getViewport({ scale: 1 });
  const content = await page.getTextContent();
  const unit = Math.hypot(viewport.transform[0], viewport.transform[1]);
  const fragments: Fragment[] = [];
  for (const item of content.items) {
    if (!('str' in item) || !item.str.trim() || item.dir !== 'ltr') continue;
    const [x, y] = viewport.convertToViewportPoint(
      item.transform[4],
      item.transform[5],
    );
    const [dx, dy] = viewport.convertToViewportPoint(
      item.transform[4] + item.transform[0],
      item.transform[5] + item.transform[1],
    );
    // Unsupported writing directions should abstain instead of producing bad geometry.
    if (dx <= x || Math.abs(dy - y) > Math.abs(dx - x) * 0.1) continue;
    const height = item.height * unit;
    if (!height || !item.width) continue;
    fragments.push({ text: item.str, x, y, width: item.width * unit, height });
  }
  return {
    width: viewport.width,
    height: viewport.height,
    fragments,
    lines: reconstructLines(fragments, viewport.width),
  };
}

/** One resolver belongs to one immutable PDF scene. No app settings or filesystem access. */
export class CitationResolver {
  private layouts = new Map<number, Promise<Layout>>();
  private annotations = new Map<number, Promise<Annotation[]>>();
  private results = new Map<string, Promise<Citation | undefined>>();
  private singles = new Map<string, Promise<Citation | undefined>>();
  private groups = new Map<string, Promise<CitationGroup>>();
  private destinations = new Map<string, Promise<unknown[] | null>>();
  private disposed = false;
  private active = 0;
  private queue: ((acquired: boolean) => void)[] = [];
  constructor(private pdf: PDFDocumentProxy) {}

  private lruGet<K, V>(map: Map<K, V>, key: K): V | undefined {
    const value = map.get(key);
    if (value !== undefined) {
      map.delete(key);
      map.set(key, value);
    }
    return value;
  }

  private lruSet<K, V>(map: Map<K, V>, key: K, value: V, max: number): void {
    if (map.has(key)) map.delete(key);
    map.set(key, value);
    if (map.size > max) map.delete(map.keys().next().value!);
  }

  private async limited<T>(
    work: () => Promise<T>,
    highPriority = false,
  ): Promise<T> {
    if (this.disposed) throw new Error('Citation scene disposed');
    if (this.active >= 2) {
      if (
        !(await new Promise<boolean>((resolve) => {
          if (highPriority) this.queue.unshift(resolve);
          else this.queue.push(resolve);
        }))
      )
        throw new Error('Citation scene disposed');
    } else this.active++;
    try {
      if (this.disposed) throw new Error('Citation scene disposed');
      return await work();
    } finally {
      // Transfer the reserved slot to a waiter without briefly exposing a free
      // slot to another caller before that waiter's microtask resumes.
      const wake = this.queue.shift();
      if (wake) wake(true);
      else this.active--;
    }
  }

  private layout(page: number, highPriority = false): Promise<Layout> {
    const cached = this.lruGet(this.layouts, page);
    if (cached) return cached;
    const result = this.limited(
      async () => pageLayout(await this.pdf.getPage(page)),
      highPriority,
    );
    this.lruSet(this.layouts, page, result, 32);
    return result;
  }

  inspect(
    page: number,
    id: string,
    highPriority = true,
  ): Promise<Citation | undefined> {
    if (this.disposed) return Promise.resolve(undefined);
    const key = `${page}:${id}`;
    let result = this.lruGet(this.results, key);
    if (!result) {
      result = this.single(page, id, highPriority).then(async (citation) => {
        if (!citation || this.disposed) return;
        const group = await this.group(page, id, citation, highPriority).catch(
          () => undefined,
        );
        return this.disposed ? undefined : { ...citation, group };
      });
      this.lruSet(this.results, key, result, 512);
    }
    return result;
  }

  private single(
    page: number,
    id: string,
    highPriority = false,
  ): Promise<Citation | undefined> {
    const key = `${page}:${id}`;
    let result = this.lruGet(this.singles, key);
    if (!result) {
      result = this.resolve(page, id, highPriority).catch(() => undefined);
      this.lruSet(this.singles, key, result, 512);
    }
    return result;
  }

  private async group(
    pageNumber: number,
    id: string,
    citation: Citation,
    highPriority = false,
  ): Promise<CitationGroup | undefined> {
    const values = await this.lruGet(this.annotations, pageNumber);
    if (!values || this.disposed) return;
    const source = values.find((a) => a.id === id);
    if (!source) return;
    const page = await this.pdf.getPage(pageNumber);
    if (this.disposed || page.rotate % 360 !== 0) return;
    const viewport = page.getViewport({ scale: 1 });
    const normalizedRect = (a: Annotation) => {
      const p1 = viewport.convertToViewportPoint(a.rect[0], a.rect[1]);
      const p2 = viewport.convertToViewportPoint(a.rect[2], a.rect[3]);
      return {
        left: Math.min(p1[0], p2[0]),
        right: Math.max(p1[0], p2[0]),
        top: Math.min(p1[1], p2[1]),
        bottom: Math.max(p1[1], p2[1]),
      };
    };
    const rect = normalizedRect(source);
    const layout = await this.layout(pageNumber, highPriority);
    if (this.disposed) return;
    const line = layout.lines.find(
      (l) =>
        l.y >= rect.top &&
        l.y <= rect.bottom + l.height * 0.25 &&
        l.x < rect.right &&
        l.x + l.width > rect.left &&
        numericGroups(l.text).some(
          (g) =>
            g.labels.length > 1 && g.labels.includes(citation.reference.label),
        ),
    );
    const wrapped = line
      ? undefined
      : wrappedNumericGroups(layout).find(
          (candidate) =>
            candidate.group.labels.includes(citation.reference.label) &&
            candidate.lines.some(
              (l) =>
                l.y >= rect.top &&
                l.y <= rect.bottom + l.height * 0.25 &&
                l.x < rect.right &&
                l.x + l.width > rect.left,
            ),
        );
    if (!line && !wrapped) return;
    const lines = line ? [line] : wrapped!.lines;
    const tokens = line ? numericGroups(line.text) : [wrapped!.group];
    const neighbors = values
      .filter((a) => {
        if (a.annotationType !== 2 || !a.dest || !Array.isArray(a.rect))
          return false;
        const r = normalizedRect(a);
        return lines.some(
          (line) =>
            line.y >= r.top &&
            line.y <= r.bottom + line.height * 0.25 &&
            r.left < line.x + line.width &&
            r.right > line.x,
        );
      })
      .sort(
        (a, b) =>
          lines.findIndex(
            (l) =>
              l.y >= normalizedRect(a).top &&
              l.y <= normalizedRect(a).bottom + l.height * 0.25,
          ) -
            lines.findIndex(
              (l) =>
                l.y >= normalizedRect(b).top &&
                l.y <= normalizedRect(b).bottom + l.height * 0.25,
            ) || normalizedRect(a).left - normalizedRect(b).left,
      );
    const links = (
      await Promise.all(
        neighbors.map(async (a) => ({
          id: a.id,
          citation: await this.single(pageNumber, a.id, highPriority),
        })),
      )
    ).filter((l): l is { id: string; citation: Citation } => !!l.citation);
    if (this.disposed) return;
    const matched = matchNumericGroup(
      tokens,
      links.map((l) => ({ id: l.id, label: l.citation.reference.label })),
      id,
    );
    if (!matched) return;
    const key = `${pageNumber}:${matched.ids.join(',')}:${matched.group.label}`;
    let pending = this.lruGet(this.groups, key);
    if (!pending) {
      pending = this.expandGroup(
        key,
        matched.group.label,
        matched.group.labels,
        matched.ids,
        links.filter((l) => matched.ids.includes(l.id)).map((l) => l.citation),
        highPriority,
      );
      this.lruSet(this.groups, key, pending, 128);
    }
    return pending;
  }

  private async expandGroup(
    key: string,
    label: string,
    labels: string[],
    annotationIds: string[],
    linked: Citation[],
    highPriority = false,
  ): Promise<CitationGroup> {
    const entries = new Map<string, CitationEntry>();
    for (const c of linked)
      entries.set(c.reference.label, {
        label: c.reference.label,
        reference: c.reference,
        destination: c.destination,
      });
    // Search the endpoint pages first, then neighboring bibliography pages. Do
    // not scan the whole document or enumerate all named destinations.
    const first = Math.min(...linked.map((c) => c.reference.page));
    const last = Math.max(...linked.map((c) => c.reference.page));
    const pages = [...new Set(linked.map((c) => c.reference.page))]
      .sort((a, b) => a - b)
      .slice(0, 8);
    for (let p = first; p <= last && pages.length < 8; p++)
      if (!pages.includes(p)) pages.push(p);
    for (
      let distance = 1;
      pages.length < 8 && distance <= this.pdf.numPages;
      distance++
    ) {
      if (last + distance <= this.pdf.numPages) pages.push(last + distance);
      if (pages.length < 8 && first - distance >= 1)
        pages.push(first - distance);
      if (last + distance > this.pdf.numPages && first - distance < 1) break;
    }
    const found = new Map<string, CitationEntry[]>();
    for (const pageNumber of pages) {
      if (this.disposed) break;
      const layout = await this.layout(pageNumber, highPriority);
      if (this.disposed) break;
      for (const number of labels) {
        if (entries.has(number)) continue;
        const reference = extractReference(layout, number, pageNumber);
        if (!reference) continue;
        const page = await this.pdf.getPage(pageNumber);
        if (this.disposed) break;
        const bounds = reference.rectangles[0];
        const point = page
          .getViewport({ scale: 1 })
          .convertToPdfPoint(bounds.x, bounds.y);
        const candidates = found.get(number) ?? [];
        candidates.push({
          label: number,
          reference,
          destination: [
            pageNumber - 1,
            { name: 'XYZ' },
            point[0],
            point[1],
            null,
          ],
        });
        found.set(number, candidates);
      }
      if (labels.every((number) => entries.has(number) || found.has(number)))
        break;
    }
    for (const [number, candidates] of found)
      if (candidates.length === 1) entries.set(number, candidates[0]);
    return {
      key,
      label,
      annotationIds,
      entries: labels.map((number) => entries.get(number) ?? { label: number }),
    };
  }

  private async resolve(
    sourcePage: number,
    id: string,
    highPriority = false,
  ): Promise<Citation | undefined> {
    let annotations = this.lruGet(this.annotations, sourcePage);
    if (!annotations) {
      annotations = this.limited(
        async () =>
          (await this.pdf.getPage(sourcePage)).getAnnotations({
            intent: 'display',
          }) as Promise<Annotation[]>,
        highPriority,
      );
      this.lruSet(this.annotations, sourcePage, annotations, 64);
    }
    const values = await annotations;
    if (this.disposed) return;
    const annotation = values.find((a) => a.id === id);
    if (
      !annotation ||
      annotation.annotationType !== 2 ||
      !annotation.dest ||
      !Array.isArray(annotation.rect)
    )
      return;
    const destination = annotation.dest;
    let explicit: unknown;
    if (typeof destination === 'string') {
      let pending = this.lruGet(this.destinations, destination);
      if (!pending) {
        pending = this.pdf.getDestination(destination);
        this.lruSet(this.destinations, destination, pending, 256);
      }
      explicit = await pending;
    } else explicit = destination;
    if (this.disposed || !Array.isArray(explicit) || explicit.length < 2)
      return;
    const ref = explicit[0];
    const index =
      typeof ref === 'number'
        ? ref
        : ref && typeof ref === 'object' && 'num' in ref && 'gen' in ref
          ? await this.pdf.getPageIndex(ref as { num: number; gen: number })
          : -1;
    if (
      this.disposed ||
      !Number.isInteger(index) ||
      index < 0 ||
      index >= this.pdf.numPages
    )
      return;
    const mode = explicit[1]?.name;
    if (!['XYZ', 'FitH', 'FitBH', 'Fit'].includes(mode)) return;
    const source = await this.pdf.getPage(sourcePage);
    if (this.disposed) return;
    const sourceViewport = source.getViewport({ scale: 1 });
    const rect = [
      ...sourceViewport.convertToViewportPoint(
        annotation.rect[0],
        annotation.rect[1],
      ),
      ...sourceViewport.convertToViewportPoint(
        annotation.rect[2],
        annotation.rect[3],
      ),
    ];
    const normalized = [
      Math.min(rect[0], rect[2]),
      Math.min(rect[1], rect[3]),
      Math.max(rect[0], rect[2]),
      Math.max(rect[1], rect[3]),
    ];
    const labels = labelsAt(
      await this.layout(sourcePage, highPriority),
      normalized,
    );
    if (this.disposed || !labels.length) return;
    const page = index + 1;
    const target = await this.pdf.getPage(page);
    if (this.disposed) return;
    const viewport = target.getViewport({ scale: 1 });
    const x =
      mode === 'XYZ' && Number.isFinite(explicit[2])
        ? (explicit[2] as number)
        : undefined;
    const yValue =
      mode === 'XYZ'
        ? explicit[3]
        : mode === 'FitH' || mode === 'FitBH'
          ? explicit[2]
          : undefined;
    const y = Number.isFinite(yValue) ? (yValue as number) : undefined;
    // Missing coordinates are page-only, never silently interpreted as zero.
    const point =
      x !== undefined || y !== undefined
        ? viewport.convertToViewportPoint(
            x ?? target.view[0],
            y ?? target.view[3],
          )
        : undefined;
    // The coordinate axes swap on intrinsically rotated pages. Abstain on coordinate
    // destinations there until a corpus establishes reliable entry-anchor matching.
    if (point && target.rotate % 360 !== 0) return;
    const layout = await this.layout(page, highPriority);
    const references = labels
      .map((label) =>
        extractReference(
          layout,
          label,
          page,
          point
            ? {
                x: x === undefined ? undefined : point[0],
                y: y === undefined ? undefined : point[1],
              }
            : undefined,
        ),
      )
      .filter((r): r is ReferenceText => !!r);
    const reference = references.length === 1 ? references[0] : undefined;
    if (!reference || this.disposed) return;
    return { destination, reference };
  }

  dispose() {
    this.disposed = true;
    this.layouts.clear();
    this.annotations.clear();
    this.results.clear();
    this.singles.clear();
    this.groups.clear();
    this.destinations.clear();
    // Wake queued requests so they settle without calling the destroyed document.
    for (const wake of this.queue.splice(0)) wake(false);
  }
}
