// Check index contents, not unstaged edits. Never rewrite or re-stage a file.
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import * as prettier from 'prettier';
import { ESLint } from 'eslint';

function git(args) {
  const result = spawnSync('git', args, { encoding: 'utf8' });
  if (result.status !== 0) throw new Error(result.stderr || 'Git failed');
  return result.stdout;
}

const files = git([
  'diff',
  '--cached',
  '--name-only',
  '--diff-filter=ACMR',
  '-z',
])
  .split('\0')
  .filter(Boolean);
const eslint = new ESLint();
const lintResults = [];
let failed = false;
for (const file of files) {
  const source = git(['show', `:${file}`]);
  const info = await prettier.getFileInfo(file, {
    ignorePath: '.prettierignore',
  });
  if (!info.ignored && info.inferredParser) {
    const config = await prettier.resolveConfig(file);
    if (
      !(await prettier.check(source, { ...config, filepath: resolve(file) }))
    ) {
      console.error(
        `Formatting required: ${file} (run pnpm format, then stage your changes)`,
      );
      failed = true;
    }
  }
  if (
    /\.(?:[cm]?js|ts|svelte)$/.test(file) &&
    !(await eslint.isPathIgnored(file))
  ) {
    lintResults.push(
      ...(await eslint.lintText(source, { filePath: resolve(file) })),
    );
  }
}
if (lintResults.length) {
  const formatter = await eslint.loadFormatter('stylish');
  const output = formatter.format(lintResults);
  if (output) console.error(output);
  failed ||= lintResults.some(
    (result) => result.errorCount || result.warningCount,
  );
}
if (
  files.some(
    (file) => /^rust\/.*\.rs$/.test(file) || file === 'rust-toolchain.toml',
  )
) {
  const result = spawnSync('cargo', ['fmt', '--all', '--', '--check'], {
    stdio: 'inherit',
  });
  failed ||= result.status !== 0;
}
if (failed) process.exitCode = 1;
