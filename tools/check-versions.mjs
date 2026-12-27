// Checks that every file release-please bumps carries the released version.
import { readFileSync } from 'node:fs';

const read = (path) => readFileSync(path, 'utf8').replaceAll('\r\n', '\n');
const json = (path) => JSON.parse(read(path));

const version = json('.release-please-manifest.json')['.'];
const { 'extra-files': files } = json('release-please-config.json').packages[
  '.'
];

function versionIn({ type, path, jsonpath }) {
  if (type === 'json') return json(path).version;
  const crate = /@\.name\.value=='([^']+)'/.exec(jsonpath)?.[1];
  const table = /^\$\.(.+)\.version$/.exec(jsonpath)?.[1];
  // Start at the crate's lock entry or the named table, else at the top.
  const start = crate
    ? `name = "${crate}"\n`
    : table && !crate
      ? `[${table}]\n`
      : '';
  const text = read(path);
  const from = text.indexOf(start);
  if (from < 0) return undefined;
  return /^version = "([^"]+)"/m.exec(text.slice(from + start.length))?.[1];
}

for (const file of files) {
  const found = versionIn(file);
  if (found === version) continue;
  const where = file.jsonpath ? `${file.path} (${file.jsonpath})` : file.path;
  console.error(`${where}: version is ${found}, expected ${version}`);
  process.exitCode = 1;
}
