// Turns the counters the GUI tests saved into one line report of the sources.
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { SourceMap } from 'node:module';
import { join, relative } from 'node:path';

export function writeInterfaceCoverage(folder, output) {
  if (!existsSync(folder)) return;
  const maps = new Map();
  const files = new Map(); // source path -> line -> hits, over all windows
  for (const name of readdirSync(folder)) {
    if (!name.endsWith('.json')) continue;
    const window = JSON.parse(readFileSync(join(folder, name), 'utf8'));
    for (const counted of Object.values(window)) {
      const path = relative(process.cwd(), counted.path).replaceAll('\\', '/');
      if (!maps.has(path))
        maps.set(path, new SourceMap(counted.inputSourceMap));
      const map = maps.get(path);
      // A line's count is that of its busiest statement.
      const lines = new Map();
      for (const [id, { start }] of Object.entries(counted.statementMap)) {
        const entry = map.findEntry(start.line - 1, start.column);
        // Code the compiler added has no mapping on its own line.
        if (entry.generatedLine !== start.line - 1) continue;
        const line = entry.originalLine + 1;
        lines.set(line, Math.max(lines.get(line) ?? 0, counted.s[id]));
      }
      if (!files.has(path)) files.set(path, new Map());
      const total = files.get(path);
      for (const [line, hits] of lines)
        total.set(line, (total.get(line) ?? 0) + hits);
    }
  }
  if (!files.size) return;
  let report = '';
  let found = 0;
  let covered = 0;
  for (const [path, lines] of [...files].sort()) {
    report += `SF:${path}\n`;
    for (const [line, hits] of [...lines].sort((a, b) => a[0] - b[0])) {
      report += `DA:${line},${hits}\n`;
      found += 1;
      covered += hits > 0;
    }
    report += 'end_of_record\n';
  }
  writeFileSync(output, report);
  console.log(
    `Interface coverage: ${covered} of ${found} lines in ${files.size} files.`,
  );
}
