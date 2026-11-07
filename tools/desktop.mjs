import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { mkdirSync, copyFileSync } from 'node:fs';
const root = fileURLToPath(new URL('..', import.meta.url));
const targetRoot = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const args = process.argv.slice(2);
if (args[0] === 'build' || args[0] === 'dev') {
  const release = args[0] === 'build' && !args.includes('--debug');
  const result = spawnSync(
    'cargo',
    ['build', '-p', 'sshpdf-cli', ...(release ? ['--release'] : [])],
    { cwd: root, stdio: 'inherit' },
  );
  if (result.status !== 0) process.exit(result.status ?? 1);
  const host = spawnSync('rustc', ['-vV'], { encoding: 'utf8' }).stdout.match(
    /^host: (.+)$/m,
  )?.[1];
  if (!host) throw new Error('Could not determine Rust target triple');
  const binary = resolve(
    targetRoot,
    `${release ? 'release' : 'debug'}/sshpdf${process.platform === 'win32' ? '.exe' : ''}`,
  );
  const directory = resolve(root, 'rust/sshpdf-desktop/binaries');
  mkdirSync(directory, { recursive: true });
  copyFileSync(
    binary,
    resolve(
      directory,
      `sshpdf-${host}${process.platform === 'win32' ? '.exe' : ''}`,
    ),
  );
}
const cli = resolve(root, 'node_modules/@tauri-apps/cli/tauri.js');
const child = spawn(process.execPath, [cli, ...args], {
  cwd: resolve(root, 'rust/sshpdf-desktop'),
  stdio: 'inherit',
  env: { ...process.env, TAURI_APP_PATH: root, TAURI_APP_PATH_DEPTH: '3' },
});
child.on('exit', (code) => process.exit(code ?? 1));
