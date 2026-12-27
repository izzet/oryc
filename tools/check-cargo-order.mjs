// Keeps the dependency tables in every Cargo.toml in alphabetical order.
// Pass --fix to sort them.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';

const header = /^\[(.+\.)?(dev-|build-)?dependencies\]$/;
const entryStart = /^([\w-]+)(\.[\w-]+)?\s*=/;

function sortTables(text) {
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  const lines = text.split(eol);
  const unsorted = [];
  for (let start = 0; start < lines.length; start++) {
    if (!header.test(lines[start])) continue;
    let end = start + 1;
    while (end < lines.length && lines[end] && !lines[end].startsWith('['))
      end++;

    // An entry is its key line, the lines that continue it and the comments
    // above it.
    const entries = [];
    let comments = [];
    for (const line of lines.slice(start + 1, end)) {
      const name = entryStart.exec(line)?.[1];
      if (name) {
        entries.push({ name, lines: [...comments, line] });
        comments = [];
      } else if (line.startsWith('#')) {
        comments.push(line);
      } else {
        entries.at(-1).lines.push(line);
      }
    }

    const sorted = [...entries].sort((a, b) => (a.name < b.name ? -1 : 1));
    if (sorted.some((entry, index) => entry !== entries[index])) {
      unsorted.push(lines[start]);
      lines.splice(
        start + 1,
        end - start - 1,
        ...sorted.flatMap((entry) => entry.lines),
        ...comments,
      );
    }
  }
  return { text: lines.join(eol), unsorted };
}

const fix = process.argv.includes('--fix');
const files = execFileSync('git', ['ls-files', 'Cargo.toml', '*/Cargo.toml'], {
  encoding: 'utf8',
})
  .split('\n')
  .filter(Boolean);
for (const file of files) {
  const { text, unsorted } = sortTables(readFileSync(file, 'utf8'));
  if (!unsorted.length) continue;
  if (fix) {
    writeFileSync(file, text);
  } else {
    console.error(`${file}: not in alphabetical order: ${unsorted.join(', ')}`);
    process.exitCode = 1;
  }
}
