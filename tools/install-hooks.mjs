import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, resolve } from 'node:path';

if (!process.env.CI && process.env.LEFTHOOK !== '0') {
  const git = spawnSync('git', ['rev-parse', '--git-dir'], { stdio: 'ignore' });
  if (git.status === 0) {
    const require = createRequire(import.meta.url);
    const manifest = require.resolve('lefthook/package.json');
    const { bin } = JSON.parse(readFileSync(manifest, 'utf8'));
    const script = resolve(
      dirname(manifest),
      typeof bin === 'string' ? bin : bin.lefthook,
    );
    const result = spawnSync(process.execPath, [script, 'install'], {
      stdio: 'inherit',
    });
    process.exitCode = result.status ?? 1;
  }
}
