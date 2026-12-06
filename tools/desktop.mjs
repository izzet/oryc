import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { accessSync, mkdirSync, copyFileSync, readFileSync } from 'node:fs';
const root = fileURLToPath(new URL('..', import.meta.url));
const targetRoot = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const desktop = resolve(root, 'rust/oryc-desktop');
const [command, ...options] = process.argv.slice(2);
const packageApp = command === 'package' || command === 'install';
if (packageApp && process.platform !== 'win32') {
  throw new Error('The Oryc installer must be built on Windows.');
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
    [
      'build',
      '-p',
      'oryc-cli',
      '-p',
      'oryc-daemon',
      ...(release ? ['--release'] : []),
    ],
    { cwd: root, env, stdio: 'inherit' },
  );
  if (result.status !== 0) process.exit(result.status ?? 1);
  host = spawnSync('rustc', ['-vV'], { encoding: 'utf8' }).stdout.match(
    /^host: (.+)$/m,
  )?.[1];
  if (!host) throw new Error('Could not determine Rust target triple');
  const extension = process.platform === 'win32' ? '.exe' : '';
  const profile = resolve(targetRoot, release ? 'release' : 'debug');
  const directory = resolve(desktop, 'binaries');
  mkdirSync(directory, { recursive: true });
  for (const name of ['oryc', 'oryc-daemon']) {
    const binary = resolve(profile, `${name}${extension}`);
    copyFileSync(binary, resolve(directory, `${name}-${host}${extension}`));
  }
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
      console.log('Oryc setup completed. Open a fresh terminal to use oryc.');
    } else if (setup.status === 1) {
      console.error('Oryc setup was cancelled.');
    } else {
      console.error(
        `Oryc setup exited with code ${setup.status ?? 'unknown'}.`,
      );
    }
    process.exitCode = setup.status ?? 1;
  }
});
