// Packs the built programs into the Microsoft Store package. Run it after
// `pnpm package`, or after `pnpm build` with --debug.
import { spawnSync } from 'node:child_process';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.platform !== 'win32') {
  throw new Error('The Store package must be built on Windows.');
}
const root = fileURLToPath(new URL('..', import.meta.url));
const targetRoot = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const profile = resolve(
  targetRoot,
  process.argv.includes('--debug') ? 'debug' : 'release',
);
const work = resolve(targetRoot, 'msix');
const staging = resolve(work, 'package');
const assets = resolve(staging, 'Assets');
const output = resolve(profile, 'Oryc-windows-x64.msix');

function run(command, args) {
  const result = spawnSync(command, args, { encoding: 'utf8' });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`${command} failed:\n${result.stdout}${result.stderr}`);
  }
}

// makeappx and makepri come with the newest installed Windows SDK.
function sdkDirectory() {
  const bin = join(
    process.env['ProgramFiles(x86)'] ?? 'C:/Program Files (x86)',
    'Windows Kits/10/bin',
  );
  const versions = existsSync(bin) ? readdirSync(bin) : [];
  const newest = versions
    .filter((name) => existsSync(join(bin, name, 'x64/makeappx.exe')))
    .sort((a, b) => a.localeCompare(b, 'en', { numeric: true }))
    .at(-1);
  if (!newest) throw new Error('Install the Windows SDK to build the package.');
  return join(bin, newest, 'x64');
}

// The ICO files hold PNGs, with a separate drawing for the small sizes.
function iconImages(path) {
  const ico = readFileSync(resolve(root, path));
  const images = new Map();
  for (let index = 0; index < ico.readUInt16LE(4); index += 1) {
    const entry = 6 + 16 * index;
    const length = ico.readUInt32LE(entry + 8);
    const offset = ico.readUInt32LE(entry + 12);
    images.set(ico[entry] || 256, ico.subarray(offset, offset + length));
  }
  return images;
}

function writeSizes(name, path, suffixes) {
  const images = iconImages(path);
  for (const size of [16, 20, 24, 32, 40, 48, 64, 256]) {
    const image = images.get(size);
    if (!image) throw new Error(`${path} has no ${size}px image`);
    for (const suffix of suffixes) {
      writeFileSync(
        join(assets, `${name}.targetsize-${size}${suffix}.png`),
        image,
      );
    }
  }
  writeFileSync(join(assets, `${name}.png`), images.get(48));
}

function writeAssets() {
  mkdirSync(assets, { recursive: true });
  writeSizes('Square44x44Logo', 'brand/icon/oryc.ico', [
    '',
    '_altform-unplated',
    '_altform-lightunplated',
  ]);
  writeSizes('FilePdf', 'brand/file-icons/pdf.ico', ['']);
  writeSizes('FileMarkdown', 'brand/file-icons/markdown.ico', ['']);
  writeSizes('FileImage', 'brand/file-icons/image.ico', ['']);

  // Sizes the ICO does not hold are drawn from the SVG.
  const logos = { StoreLogo: 50, Square44x44Logo: 44, Square150x150Logo: 150 };
  const rendered = resolve(work, 'rendered');
  run(process.execPath, [
    resolve(root, 'node_modules/@tauri-apps/cli/tauri.js'),
    'icon',
    resolve(root, 'brand/icon/oryc-icon.svg'),
    '--output',
    rendered,
    '--png',
    Object.values(logos)
      .flatMap((size) => [size, size * 2])
      .join(','),
  ]);
  for (const [name, size] of Object.entries(logos)) {
    for (const [suffix, pixels] of [
      ['', size],
      ['.scale-200', size * 2],
    ]) {
      renameSync(
        join(rendered, `${pixels}x${pixels}.png`),
        join(assets, `${name}${suffix}.png`),
      );
    }
  }
}

const { version } = JSON.parse(
  readFileSync(resolve(root, 'rust/oryc-desktop/tauri.conf.json'), 'utf8'),
);

rmSync(work, { recursive: true, force: true });
mkdirSync(staging, { recursive: true });
for (const name of ['oryc.exe', 'oryc-desktop.exe', 'oryc-bridge.exe']) {
  copyFileSync(resolve(profile, name), join(staging, name));
}
copyFileSync(resolve(root, 'LICENSE'), join(staging, 'LICENSE'));
writeAssets();
const manifest = join(staging, 'AppxManifest.xml');
writeFileSync(
  manifest,
  readFileSync(
    resolve(root, 'packaging/msix/AppxManifest.xml.tmpl'),
    'utf8',
    // The Store keeps the fourth part of the version for itself.
  ).replace('__VERSION__', `${version}.0`),
);

// resources.pri is what lets Windows choose between the logo sizes.
const sdk = sdkDirectory();
const makepri = join(sdk, 'makepri.exe');
const config = join(work, 'priconfig.xml');
run(makepri, ['createconfig', '/cf', config, '/dq', 'en-US', '/o']);
// One resources.pri, not one for each scale.
writeFileSync(
  config,
  readFileSync(config, 'utf8').replace(/<packaging>.*?<\/packaging>/s, ''),
);
run(makepri, [
  'new',
  '/pr',
  staging,
  '/cf',
  config,
  '/mn',
  manifest,
  '/of',
  join(staging, 'resources.pri'),
  '/o',
]);
run(join(sdk, 'makeappx.exe'), ['pack', '/d', staging, '/p', output, '/o']);
console.log(`Store package ${version}.0: ${output}`);
console.log(`To try it unpacked: Add-AppxPackage -Register "${manifest}"`);
