/** Where a piece of text sits on its page. */
export interface Placed {
  text: string;
  left: number;
  right: number;
  top: number;
}

/**
 * The pieces that are not part of the running text: line numbers, which count
 * up a column, and page numbers at the top or bottom. They fall in the middle
 * of sentences and change from one build to the next.
 */
export function marginNumbers(
  pieces: Placed[],
  width: number,
  height: number,
): Set<number> {
  const numbers = pieces.flatMap((piece, index) =>
    /^\s*\d{1,5}\s*$/.test(piece.text)
      ? [{ ...piece, index, value: Number(piece.text) }]
      : [],
  );
  const found = new Set(
    numbers
      .filter(({ top }) => top < height * 0.08 || top > height * 0.9)
      .map(({ index }) => index),
  );
  // Line numbers align on one side, which side depends on their margin.
  for (const edge of ['left', 'right'] as const) {
    const sorted = [...numbers].sort((a, b) => a.value - b.value);
    const columns: (typeof sorted)[] = [];
    for (const number of sorted) {
      const column = columns.find((entries) => {
        const last = entries[entries.length - 1]!;
        return (
          Math.abs(last[edge] - number[edge]) < width * 0.005 &&
          number.value === last.value + 1 &&
          number.top > last.top
        );
      });
      if (column) column.push(number);
      else columns.push([number]);
    }
    for (const column of columns)
      if (column.length >= 3) for (const { index } of column) found.add(index);
  }
  return found;
}
