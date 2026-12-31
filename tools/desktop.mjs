import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import {
  accessSync,
  copyFileSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
} from 'node:fs';
const root = fileURLToPath(new URL('..', import.meta.url));
const targetRoot = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const desktop = resolve(root, 'rust/oryc-desktop');
const [command, ...options] = process.argv.slice(2);
const packageApp = command === 'package' || command === 'install';
const bundleTarget = { win32: 'nsis', darwin: 'app', linux: 'deb' }[
  process.platform
];
if (packageApp && !bundleTarget) {
  throw new Error(
    'The Oryc installer must be built on Windows, macOS or Linux.',
  );
}
const args = packageApp
  ? ['build', '--bundles', bundleTarget]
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
      'oryc-bridge',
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
  for (const name of ['oryc', 'oryc-bridge']) {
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
  if (process.platform === 'win32') {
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
    return;
  }
  if (process.platform === 'linux') {
    const debArch = { x86_64: 'amd64', aarch64: 'arm64' }[host.split('-')[0]];
    if (!debArch)
      throw new Error(`Unsupported Linux package architecture: ${host}`);
    const debDir = resolve(targetRoot, 'release/bundle/deb');
    const debName = readdirSync(debDir).find((name) =>
      name.endsWith(`_${version}_${debArch}.deb`),
    );
    if (!debName)
      throw new Error(`No ${version} ${debArch} package found in ${debDir}`);
    const deb = resolve(debDir, debName);
    console.log(`Package: ${deb}`);
    if (command === 'install') {
      const setup = spawnSync(
        'sudo',
        ['apt-get', 'install', '-y', '--reinstall', deb],
        { stdio: 'inherit' },
      );
      if (setup.error) throw setup.error;
      process.exitCode = setup.status ?? 1;
    }
    return;
  }
  const dmgArch = { x86_64: 'x64', aarch64: 'aarch64' }[host.split('-')[0]];
  if (!dmgArch)
    throw new Error(`Unsupported macOS bundle architecture: ${host}`);
  const dmgDir = resolve(targetRoot, 'release/bundle/dmg');
  const dmg = resolve(dmgDir, `${productName}_${version}_${dmgArch}.dmg`);
  const appBundle = resolve(
    targetRoot,
    'release/bundle/macos',
    `${productName}.app`,
  );
  accessSync(appBundle);
  mkdirSync(dmgDir, { recursive: true });
  // Build the compressed DMG directly via hdiutil instead of Tauri's Finder-scripted
  // bundle_dmg.sh, which frequently fails to detach under Spotlight or headless CI.
  const staging = mkdtempSync(join(tmpdir(), 'oryc-dmg-'));
  try {
    cpSync(appBundle, join(staging, `${productName}.app`), {
      recursive: true,
      verbatimSymlinks: true,
    });
    symlinkSync('/Applications', join(staging, 'Applications'));
    const hdiutil = spawnSync(
      'hdiutil',
      [
        'create',
        '-volname',
        productName,
        '-srcfolder',
        staging,
        '-ov',
        '-format',
        'UDZO',
        dmg,
      ],
      { stdio: 'inherit' },
    );
    if (hdiutil.error) throw hdiutil.error;
    if (hdiutil.status !== 0) {
      throw new Error(
        `hdiutil exited with code ${hdiutil.status ?? 'unknown'}`,
      );
    }
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
  accessSync(dmg);
  console.log(`Disk image: ${dmg}`);
  console.log(`App bundle: ${appBundle}`);
  if (command === 'install') {
    const destination = `/Applications/${productName}.app`;
    rmSync(destination, { recursive: true, force: true });
    cpSync(appBundle, destination, { recursive: true, verbatimSymlinks: true });
    console.log(`Installed ${destination}.`);
    console.log(
      `To add \`oryc\` to PATH: ln -sf "${destination}/Contents/MacOS/oryc" /usr/local/bin/oryc`,
    );
  }
});
