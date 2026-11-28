import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { accessSync, mkdirSync, copyFileSync, readFileSync } from 'node:fs';
const root = fileURLToPath(new URL('..', import.meta.url));
const targetRoot = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const desktop = resolve(root, 'rust/sshpdf-desktop');
const [command, ...options] = process.argv.slice(2);
const packageApp = command === 'package' || command === 'install';
if (packageApp && process.platform !== 'win32') {
  throw new Error('The SSHPDF installer must be built on Windows.');
}
const args = packageApp
  ? ['build', '--bundles', 'nsis']
  : [command, ...options].filter(Boolean);
const env = { ...process.env, CARGO_TARGET_DIR: targetRoot };
let host;
if (args[0] === 'build' || args[0] === 'dev') {
  const release = args[0] === 'build' && !args.includes('--debug');
  const result = spawnSync(
    'cargo',
    ['build', '-p', 'sshpdf-cli', ...(release ? ['--release'] : [])],
    { cwd: root, env, stdio: 'inherit' },
  );
  if (result.status !== 0) process.exit(result.status ?? 1);
  host = spawnSync('rustc', ['-vV'], { encoding: 'utf8' }).stdout.match(
    /^host: (.+)$/m,
  )?.[1];
  if (!host) throw new Error('Could not determine Rust target triple');
  const binary = resolve(
    targetRoot,
    `${release ? 'release' : 'debug'}/sshpdf${process.platform === 'win32' ? '.exe' : ''}`,
  );
  const directory = resolve(desktop, 'binaries');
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
  cwd: desktop,
  stdio: 'inherit',
  env: { ...env, TAURI_APP_PATH: root, TAURI_APP_PATH_DEPTH: '3' },
});
child.on('exit', (code) => {
  if (code !== 0 || !packageApp) {
    process.exitCode = code ?? 1;
    return;
  }
  const { productName, version } = JSON.parse(
    readFileSync(resolve(desktop, 'tauri.conf.json'), 'utf8'),
  );
  const arch = { x86_64: 'x64', aarch64: 'arm64', i686: 'x86' }[
    host.split('-')[0]
  ];
  if (!arch)
    throw new Error(`Unsupported Windows installer architecture: ${host}`);
  const installer = resolve(
    targetRoot,
    'release/bundle/nsis',
    `${productName}_${version}_${arch}-setup.exe`,
  );
  accessSync(installer);
  console.log(`Installer: ${installer}`);
  if (command === 'install') {
    const setup = spawnSync(installer, [], { stdio: 'inherit' });
    if (setup.error) throw setup.error;
    if (setup.status === 0) {
      console.log(
        'SSHPDF setup completed. Open a fresh terminal to use sshpdf.',
      );
    } else if (setup.status === 1) {
      console.error('SSHPDF setup was cancelled.');
    } else {
      console.error(
        `SSHPDF setup exited with code ${setup.status ?? 'unknown'}.`,
      );
    }
    process.exitCode = setup.status ?? 1;
  }
});
