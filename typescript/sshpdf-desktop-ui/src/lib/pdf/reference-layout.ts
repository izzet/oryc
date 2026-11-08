/** Geometry is in a scale-one, top-left page viewport, independent of reader zoom. */
export interface Fragment {
  text: string;
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface Line extends Fragment {
  label?: string;
}
export interface Layout {
  width: number;
  height: number;
  fragments: Fragment[];
  lines: Line[];
}
export interface ReferenceText {
  kind: 'entry' | 'excerpt';
  text: string;
  page: number;
  label: string;
  rectangles: { x: number; y: number; width: number; height: number }[];
}
export const numericLabel = (text: string): string | undefined =>
  /^\s*\[?\s*(\d{1,4})\s*[\].)]?\s*$/.exec(text)?.[1];

export function reconstructLines(
  fragments: Fragment[],
  pageWidth = Math.max(1, ...fragments.map((f) => f.x + f.width)),
): Line[] {
  const marker = /^(?:\[\d{1,3}\](?:\s|$)|\d{1,3}[.)]\s+[A-ZÀ-Þ])/;
  const columns: { x: number; height: number; count: number }[] = [];
  for (const f of [...fragments]
    .filter((f) => marker.test(f.text))
    .sort((a, b) => a.x - b.x)) {
    const column = columns.find((c) => Math.abs(c.x - f.x) < f.height * 3);
    if (column) column.count++;
    else columns.push({ x: f.x, height: f.height, count: 1 });
  }
  const established = columns.filter((c) => c.count >= 2);
  const gutters = established
    .filter((c, i) => i > 0 || c.x > pageWidth * 0.4)
    .map((c) => c.x - c.height);
  // A bibliography can begin with only two entries in the right column while
  // the left column still contains body text. Repeated full-width body lines
  // also establish the gutter, without depending on three reference markers.
  const rightStarts = fragments
    .filter(
      (f) =>
        f.x > pageWidth * 0.4 &&
        f.x < pageWidth * 0.7 &&
        f.width > pageWidth * 0.25,
    )
    .sort((a, b) => a.x - b.x);
  const rightStart = rightStarts.find(
    (f) =>
      rightStarts.filter((r) => Math.abs(r.x - f.x) < f.height * 2).length >=
        4 &&
      fragments.filter((l) => l.width > pageWidth * 0.25 && l.x + l.width < f.x)
        .length >= 4,
  );
  if (rightStart) {
    const column = established.find(
      (c) => Math.abs(c.x - rightStart.x) < rightStart.height * 4,
    );
    gutters.push(
      Math.min(column?.x ?? rightStart.x, rightStart.x) - rightStart.height,
    );
  }
  gutters.sort((a, b) => a - b);
  const columnAt = (x: number) => gutters.filter((g) => x >= g).length;
  const rows: Fragment[][] = [];
  for (const fragment of [...fragments].sort(
    (a, b) => a.y - b.y || a.x - b.x,
  )) {
    if (!fragment.text.trim()) continue;
    const row = rows.find(
      (r) =>
        Math.abs(r[0].y - fragment.y) <
        Math.min(r[0].height, fragment.height) * 0.35,
    );
    if (row) row.push(fragment);
    else rows.push([fragment]);
  }
  const lines: Line[] = [];
  for (const row of rows) {
    let line: Line | undefined;
    for (const f of row.sort((a, b) => a.x - b.x)) {
      const gap = line ? f.x - (line.x + line.width) : Infinity;
      const split =
        line &&
        (established.length || gutters.length
          ? columnAt(line.x) !== columnAt(f.x)
          : gap > Math.max(line.height, f.height) * 2.5);
      if (!line || split) {
        line = { ...f };
        lines.push(line);
      } else {
        line.text +=
          (gap > Math.min(line.height, f.height) * 0.12 ? ' ' : '') + f.text;
        line.width = Math.max(line.width, f.x + f.width - line.x);
        line.height = Math.max(line.height, f.height);
      }
    }
  }
  for (const line of lines) {
    line.text = line.text.trim();
    line.label = /^(?:\[(\d{1,3})\]\s*\S|(\d{1,3})[.)]\s+[A-ZÀ-Þ])/
      .exec(line.text)
      ?.slice(1)
      .find(Boolean);
  }
  return lines;
}

export interface NumericGroup {
  label: string;
  labels: string[];
  printed: string[];
}

/** Bound expansion before allocating entries; malformed ranges never guess. */
export function numericGroups(text: string): NumericGroup[] {
  const groups: NumericGroup[] = [];
  for (const match of text.matchAll(/\[([\d\s,–—−-]+)\]/g)) {
    const labels: string[] = [],
      printed: string[] = [];
    let valid = true;
    for (const part of match[1].split(',')) {
      const token = /^\s*(\d{1,3})(?:\s*[–—−-]\s*(\d{1,3}))?\s*$/.exec(part);
      if (!token) {
        valid = false;
        break;
      }
      const first = Number(token[1]),
        last = Number(token[2] ?? token[1]);
      if (first < 1 || last < first || last - first >= 50) {
        valid = false;
        break;
      }
      printed.push(String(first));
      if (token[2]) printed.push(String(last));
      for (let n = first; n <= last; n++)
        if (!labels.includes(String(n))) labels.push(String(n));
      if (labels.length > 50) {
        valid = false;
        break;
      }
    }
    if (valid && labels.length)
      groups.push({
        label: match[1].trim().replace(/\s+/g, ' '),
        labels,
        printed,
      });
  }
  return groups;
}

/** Join only a bracket left open at a line end to the next line in the same column. */
export function wrappedNumericGroups(
  layout: Layout,
): { lines: [Line, Line]; group: NumericGroup }[] {
  const result: { lines: [Line, Line]; group: NumericGroup }[] = [];
  for (const first of layout.lines) {
    const start = /\[([\d\s,–—−-]+)$/.exec(first.text);
    if (!start) continue;
    const next = layout.lines
      .filter(
        (line) =>
          line.y > first.y &&
          line.y - first.y <= first.height * 2 &&
          Math.abs(line.x - first.x) <= first.height * 1.5,
      )
      .sort((a, b) => a.y - b.y)[0];
    if (!next) continue;
    const end = /^\s*([\d\s,–—−-]+)\]/.exec(next.text);
    if (!end) continue;
    const group = numericGroups(`[${start[1]}${end[1]}]`)[0];
    if (group && group.labels.length > 1)
      result.push({ lines: [first, next], group });
  }
  return result;
}

/** Associate source groups with actual links in visual order, never by estimated glyph widths. */
export function matchNumericGroup(
  groups: NumericGroup[],
  links: { id: string; label: string }[],
  activeId: string,
): { group: NumericGroup; ids: string[] } | undefined {
  if (
    groups.length === 1 &&
    groups[0].labels.length > 1 &&
    links.some((l) => l.id === activeId) &&
    links.every((l) => groups[0].labels.includes(l.label))
  )
    return { group: groups[0], ids: links.map((l) => l.id) };
  const printed = groups.flatMap((g) => g.printed);
  if (
    printed.length !== links.length ||
    printed.some((label, i) => label !== links[i].label)
  )
    return;
  let offset = 0;
  for (const group of groups) {
    const ids = links
      .slice(offset, offset + group.printed.length)
      .map((l) => l.id);
    offset += group.printed.length;
    if (group.labels.length > 1 && ids.includes(activeId))
      return { group, ids };
  }
}

/** Annotation anchors can overlay only part of a larger text item. */
export function labelsAt(layout: Layout, rect: number[]): string[] {
  const [left, top, right, bottom] = rect;
  const fragments = layout.fragments
    .filter(
      (f) =>
        f.y >= top &&
        f.y <= bottom + f.height * 0.25 &&
        f.x < right &&
        f.x + f.width > left,
    )
    .sort((a, b) => a.y - b.y || a.x - b.x)
    .map((f) => f.text);
  // A PDF text item can contain a whole proportional-font line. Character-count
  // interpolation cannot safely locate a substring within that line. The target
  // anchor must disambiguate labels occurring in the overlapped text instead.
  const labels = new Set<string>();
  for (const wrapped of wrappedNumericGroups(layout)) {
    if (
      wrapped.lines.some(
        (line) =>
          line.y >= top &&
          line.y <= bottom + line.height * 0.25 &&
          line.x < right &&
          line.x + line.width > left,
      )
    )
      for (const label of wrapped.group.printed) labels.add(label);
  }
  for (const text of fragments) {
    const single = numericLabel(text);
    if (single) labels.add(single);
    for (const match of text.matchAll(/\[([\d\s,–—−-]+)\]/g)) {
      for (const token of match[1].matchAll(/\b\d{1,3}\b/g))
        labels.add(token[0]);
    }
  }
  return [...labels];
}

/** Abstain unless label, bibliography structure, and destination agree. */
export function extractReference(
  layout: Layout,
  label: string,
  page: number,
  anchor?: { x?: number; y?: number },
): ReferenceText | undefined {
  const starts = layout.lines.filter((l) => l.label);
  const candidates = starts.filter((l) => l.label === label);
  if (candidates.length !== 1) return;
  const start = candidates[0];
  const font = start.height;
  const sameColumn = (line: Line) => Math.abs(line.x - start.x) < font * 1.5;
  const columnStarts = starts.filter(sameColumn).sort((a, b) => a.y - b.y);
  const heading = layout.lines.some(
    (l) =>
      /^(references|bibliography|literature cited)\s*$/i.test(l.text) &&
      l.y < start.y,
  );
  const sequential = columnStarts.some(
    (l, i) =>
      i > 0 && Number(l.label) === Number(columnStarts[i - 1].label) + 1,
  );
  // Multiple numbered entries with sequential labels are stronger evidence than a name like cite.*.
  const bibliographicYears = layout.lines.filter(
    (l) =>
      l.x >= start.x - font &&
      l.x < start.x + font * 5 &&
      /\b(?:19|20)\d{2}[a-z]?[.,)]/.test(l.text),
  ).length;
  if (
    !heading &&
    !(columnStarts.length >= 3 && sequential && bibliographicYears >= 2)
  )
    return;
  if (!anchor && !heading && columnStarts.length < 3) return;
  if (anchor?.y !== undefined) {
    // Bibliography anchors precede the first baseline. A preceding short entry
    // can be closer in absolute distance, especially in a grouped citation.
    if (anchor.y > start.y + font * 0.01 || start.y - anchor.y > font * 3)
      return;
  }
  if (
    anchor?.x !== undefined &&
    (anchor.x < start.x - font * 3 || anchor.x > start.x + start.width)
  )
    return;
  if (
    anchor?.y !== undefined &&
    starts.some(
      (l) =>
        l !== start &&
        l.y >= anchor.y! - font * 0.01 &&
        Math.abs(l.x - start.x) < font * 1.5 &&
        Math.abs(l.y - anchor.y!) < Math.abs(start.y - anchor.y!),
    )
  )
    return;

  const next = columnStarts.find((l) => l.y > start.y + font * 0.5);
  const otherColumn = starts
    .filter((l) => l.x > start.x + font * 3)
    .sort((a, b) => a.x - b.x)[0];
  const right = otherColumn ? otherColumn.x - font : layout.width;
  const lines = layout.lines
    .filter(
      (l) =>
        l.y >= start.y - font * 0.3 &&
        (!next || l.y < next.y - font * 0.3) &&
        l.x >= start.x - font * 0.5 &&
        l.x < Math.min(right, start.x + font * 5) &&
        l.x + l.width <= right + font * 0.5,
    )
    .sort((a, b) => a.y - b.y || a.x - b.x);
  const collected: Line[] = [];
  for (const line of lines) {
    const previous = collected.at(-1);
    if (previous && (line.y - previous.y > font * 2.5 || line.label)) break;
    if (/^\d+$/.test(line.text) || /^(appendix|acknowledg)/i.test(line.text))
      break;
    collected.push(line);
    if (collected.length === 20) break;
  }
  if (!collected.length || collected[0] !== start) return;
  const last = collected.at(-1)!;
  // An end-of-column/page entry is explicitly partial. No invented continuation.
  const complete =
    !!next && next.y - last.y <= font * 3 && collected.length === lines.length;
  return {
    kind: complete ? 'entry' : 'excerpt',
    text: collected.map((l) => l.text).join('\n'),
    page,
    label,
    rectangles: collected.map((l) => ({
      x: l.x,
      y: l.y - l.height,
      width: l.width,
      height: l.height,
    })),
  };
}
