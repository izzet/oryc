// Exercises the built desktop app through its opt-in in-process test harness.
// No browser debugging listener. --remote uses the SSH host set in ORYC_E2E_REMOTE_HOST.
import { spawn, spawnSync } from 'node:child_process';
import {
  mkdirSync,
  copyFileSync,
  existsSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { resolve } from 'node:path';
import { writeInterfaceCoverage } from './ui-coverage.mjs';
const isWindows = process.platform === 'win32';
const exe = isWindows ? '.exe' : '';
const python = isWindows ? 'python' : 'python3';
const remote = process.argv.includes('--remote');
const directory = resolve(process.env.ORYC_E2E_DIR ?? '.verification/e2e');
mkdirSync(directory, { recursive: true });
function run(command, args) {
  const r = spawnSync(command, args, { stdio: 'inherit' });
  if (r.status !== 0) throw new Error(`${command} failed (${r.status})`);
}
for (const revision of [1, 2])
  run(python, [
    'tools/make_fixture.py',
    `${directory}/revision-${revision}.pdf`,
    '--revision',
    String(revision),
  ]);
for (const name of ['live.pdf', 'second.pdf'])
  copyFileSync(`${directory}/revision-1.pdf`, `${directory}/${name}`);
run(python, ['tools/make_fixture.py', `${directory}/groups.pdf`, '--groups']);
run(python, ['tools/make_fixture.py', `${directory}/live.png`, '--png']);
copyFileSync(`${directory}/live.png`, `${directory}/launch screenshot.png`);
run(python, [
  'tools/make_fixture.py',
  `${directory}/tall.png`,
  '--png',
  '--height',
  '8192',
]);
run(python, [
  'tools/make_fixture.py',
  `${directory}/revision-2.png`,
  '--png',
  '--revision',
  '2',
]);
// 60 × 40 pixels, with an edge at 20.5 that only a redrawn SVG shows sharply.
const drawing = (color, extra = '', style = '') =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="45pt" height="30pt" viewBox="0 0 90 60" style="${style}">
  <rect width="30.75" height="60" fill="${color}"/>${extra}
</svg>
`;
const label =
  '<foreignObject width="90" height="60"><p xmlns="http://www.w3.org/1999/xhtml">Label</p></foreignObject>';
mkdirSync(`${directory}/docs`, { recursive: true });
copyFileSync(`${directory}/live.png`, `${directory}/docs/inline.png`);
for (const name of ['revision-1.mmd', 'diagram.mmd'])
  writeFileSync(
    `${directory}/${name}`,
    'flowchart LR\n  Source --> Preview\n  Preview --> Comment\n',
  );
writeFileSync(`${directory}/broken.mmd`, 'flowchart LR\n  Source -> Preview\n');
writeFileSync(`${directory}/drawing.svg`, drawing('#ff0000'));
writeFileSync(
  `${directory}/revision-2.svg`,
  drawing('#0000ff', '', 'background: #00ff00'),
);
writeFileSync(`${directory}/labels.svg`, drawing('#ff0000', label));
writeFileSync(`${directory}/docs/inline.svg`, drawing('#ff0000'));
writeFileSync(
  `${directory}/docs/report.md`,
  [
    '# Local report',
    '',
    '| Check | Result |',
    '| --- | --- |',
    '| PNG | Ready |',
    '',
    '```js',
    'const result = 42;',
    'const resultCount = result + 1;',
    '```',
    '',
    '```cmake',
    'cmake_minimum_required(VERSION 3.24)',
    '```',
    '',
    '```mermaid',
    'flowchart LR',
    '  Source --> Preview',
    '```',
    '',
    '```mermaid',
    'flowchart LR',
    '  SiteA[TACC] --> SiteB[UC]',
    '  SiteB --> SiteC[NCAR]',
    '```',
    '',
    '```mermaid',
    'not valid Mermaid',
    '```',
    '',
    '![Sibling image](./inline.png)',
    '',
    '![Parent image](../live.png)',
    '',
    '![Network image](https://example.invalid/private.png)',
    '',
    '<img id="unsafe-markup" src="https://example.invalid/raw.png">',
    '',
    '[Next report](./next.md)',
    '',
    '![Drawing](./inline.svg)',
  ].join('\n'),
);
writeFileSync(
  `${directory}/docs/next.md`,
  '# Next report\n\n![Parent image](../live.png)\n',
);
writeFileSync(
  `${directory}/report.md`,
  '# SSH report\n\n![SSH image](./live.png)\n\n[Next report](./docs/next.md)\n',
);
for (const name of ['report.json', 'progress.log', 'child-report.json', 'quit'])
  rmSync(`${directory}/${name}`, { force: true });
// Settings, comments and trusted keys from the last run would change this one.
for (const name of ['home', 'runtime', 'coverage'])
  rmSync(`${directory}/${name}`, { recursive: true, force: true });
// Opening Oryc starts the bridge. This host leads nowhere, and Herdr stays off so
// that a test never connects to the real machines enabled there.
mkdirSync(`${directory}/home`, { recursive: true });
writeFileSync(
  `${directory}/home/hosts.json`,
  JSON.stringify({ hosts: ['bridge.invalid'], include_herdr_machines: false }),
);
// What the SFTP fixture serves, for the connect screen.
const shared = `${directory}/sftp`;
rmSync(shared, { recursive: true, force: true });
mkdirSync(`${shared}/docs`, { recursive: true });
for (const [from, to] of [
  ['revision-1.pdf', 'fixture.pdf'],
  ['live.png', 'live.png'],
  ['report.md', 'report.md'],
  ['docs/next.md', 'docs/next.md'],
])
  copyFileSync(`${directory}/${from}`, `${shared}/${to}`);
writeFileSync(`${shared}/notes.txt`, 'Hidden until all files are shown.\n');
run('cargo', [
  'build',
  '--locked',
  '-p',
  'oryc-core',
  '--example',
  'sftp-fixture',
]);
const sftp = spawn(
  resolve(
    process.env.CARGO_TARGET_DIR ?? 'target',
    `debug/examples/sftp-fixture${exe}`,
  ),
  [resolve(shared)],
  { stdio: ['ignore', 'pipe', 'inherit'], windowsHide: true },
);
// However the run ends, this stops it. It is unref'd below so that it can.
process.on('exit', () => sftp.kill());
const [sftpPort, sftpFingerprint] = await new Promise((done, failed) => {
  let output = '';
  sftp.on('error', failed);
  sftp.on('exit', (code) => failed(new Error(`SFTP fixture exited (${code})`)));
  sftp.stdout.on('data', (chunk) => {
    output += chunk;
    if (output.includes('\n')) done(output.trim().split(' '));
  });
});
sftp.unref();
sftp.stdout.unref();
writeFileSync(`${directory}/fingerprint.txt`, sftpFingerprint);
const remoteHost = process.env.ORYC_E2E_REMOTE_HOST ?? '';
const remoteDir = (process.env.ORYC_E2E_REMOTE_DIR ?? '').replace(/\/+$/, '');
if (remote && (!remoteHost || !remoteDir)) {
  throw new Error(
    'Remote E2E requires ORYC_E2E_REMOTE_HOST and ORYC_E2E_REMOTE_DIR to be set',
  );
}
const remoteFixture = `${remoteDir}/fixture.pdf`;
const remoteNextFixture = `${remoteDir}/fixture-next.pdf`;
const remotePath = `${remoteHost}:${remoteFixture}`;
if (
  readFileSync(`${directory}/revision-1.pdf`).length !==
  readFileSync(`${directory}/revision-2.pdf`).length
)
  throw new Error('Remote verification requires equal-size fixtures');
const timestamp = [
  '-o',
  'BatchMode=yes',
  remoteHost,
  `python3 -c "import os; os.utime(${JSON.stringify(remoteFixture)}, (1700000000,1700000000))"`,
];
if (remote) {
  run('scp', [
    '-o',
    'BatchMode=yes',
    `${directory}/revision-1.pdf`,
    remotePath,
  ]);
  run('ssh', timestamp);
}
// Killing the app would lose its coverage data, so ask it to quit and kill only
// what does not.
async function quit() {
  const running = (pid) => {
    try {
      process.kill(pid, 0);
      return true;
    } catch {
      return false;
    }
  };
  let child;
  if (existsSync(`${directory}/child-report.json`))
    child = JSON.parse(
      readFileSync(`${directory}/child-report.json`, 'utf8'),
    ).process_id;
  const pids = [app.pid, child === app.pid ? undefined : child].filter(Boolean);
  const alive = () =>
    pids.filter((pid) =>
      pid === app.pid
        ? app.exitCode === null && app.signalCode === null
        : running(pid),
    );
  writeFileSync(`${directory}/quit`, '');
  for (let attempt = 0; attempt < 100 && alive().length; attempt++)
    await new Promise((resolve) => setTimeout(resolve, 100));
  for (const pid of alive()) {
    console.warn(`Oryc process ${pid} did not quit; killing it.`);
    try {
      process.kill(pid);
    } catch {
      // It may have exited in the meantime.
    }
  }
  // Windows the CLI opened quit too; give them time to exit.
  await new Promise((resolve) => setTimeout(resolve, 500));
}
const app = spawn(
  resolve(process.env.CARGO_TARGET_DIR ?? 'target', `debug/oryc-desktop${exe}`),
  [],
  {
    stdio: 'inherit',
    windowsHide: true,
    env: {
      ...process.env,
      ORYC_TEST_DATA_DIR: directory,
      ORYC_E2E_REMOTE: remote ? '1' : '0',
      ORYC_E2E_REMOTE_HOST: remoteHost,
      ORYC_E2E_REMOTE_DIR: remoteDir,
      ORYC_E2E_FIXTURE_PORT: sftpPort,
    },
  },
);
const launcher = resolve(
  process.env.CARGO_TARGET_DIR ?? 'target',
  `debug/oryc${exe}`,
);
// The app starts the bridge, which outlives it. However the run ends, stop it.
process.on('exit', () =>
  spawnSync(launcher, ['bridge', 'stop'], {
    timeout: 15000,
    windowsHide: true,
    env: { ...process.env, ORYC_TEST_DATA_DIR: directory },
  }),
);
let replaced = false;
const deadline = Date.now() + 180000;
while (!existsSync(`${directory}/report.json`) && Date.now() < deadline) {
  if (
    remote &&
    !replaced &&
    existsSync(`${directory}/progress.log`) &&
    readFileSync(`${directory}/progress.log`, 'utf8').includes(
      'Remote PDF ready for same-metadata rebuild',
    )
  ) {
    run('scp', [
      '-o',
      'BatchMode=yes',
      `${directory}/revision-2.pdf`,
      `${remoteHost}:${remoteNextFixture}`,
    ]);
    run('ssh', [
      '-o',
      'BatchMode=yes',
      remoteHost,
      `python3 -c "import os; p=${JSON.stringify(remoteNextFixture)}; os.utime(p,(1700000000,1700000000)); os.replace(p,${JSON.stringify(remoteFixture)})"`,
    ]);
    replaced = true;
  }
  await new Promise((resolve) => setTimeout(resolve, 250));
}
if (!existsSync(`${directory}/report.json`)) {
  app.kill();
  throw new Error('Built-app verification timed out');
}
const report = JSON.parse(readFileSync(`${directory}/report.json`, 'utf8'));
console.log(JSON.stringify(report, null, 2));
try {
  if (report.passed) {
    const cli = (...args) => {
      const result = spawnSync(launcher, args, {
        encoding: 'utf8',
        // Longer than the CLI's own limits, so that its error is the one shown.
        timeout: 75000,
        windowsHide: true,
        env: {
          ...process.env,
          ORYC_DESKTOP_PATH: resolve(launcher, '..', `oryc-desktop${exe}`),
          ORYC_TEST_DATA_DIR: directory,
        },
      });
      if (result.error || result.status !== 0)
        throw new Error(
          result.stderr || result.error || `Oryc exited ${result.status}`,
        );
      return result.stdout;
    };
    const bridge = JSON.parse(cli('bridge', 'status', '--json'));
    if (!bridge.running || bridge.hosts[0]?.alias !== 'bridge.invalid')
      throw new Error(
        `Expected opening Oryc to start the bridge, got: ${JSON.stringify(bridge)}`,
      );
    cli('bridge', 'stop');
    cli('bridge', 'remove', 'bridge.invalid');
    if (JSON.parse(cli('bridge', 'status', '--json')).running)
      throw new Error('Expected the bridge to stay stopped until it is needed');
    cli('open', '--id', 'original', `${directory}/launch screenshot.png`);
    const before = JSON.parse(cli('list', '--json'));
    if (
      before.length !== 2 ||
      !before.every((row) =>
        row.target.path.endsWith('launch screenshot.png'),
      ) ||
      !before.some((row) => row.id === 'original') ||
      !before.some((row) => row.id === 'screenshot')
    ) {
      throw new Error(
        'Expected separate IDs for two windows showing the same image',
      );
    }
    cli('open', '--id', 'replacement', `${directory}/live.png`);
    const afterDifferentId = JSON.parse(cli('ls', '--json'));
    if (
      afterDifferentId.length !== 3 ||
      !afterDifferentId.some(
        (row) =>
          row.id === 'replacement' && row.target.path.endsWith('live.png'),
      ) ||
      !afterDifferentId.some((row) => row.id === 'original') ||
      !afterDifferentId.some((row) => row.id === 'screenshot')
    ) {
      throw new Error(
        'Expected a distinct --id to open a separate window without replacing original',
      );
    }
    cli('open', '--id', 'original', `${directory}/live.pdf`);
    const afterSameId = JSON.parse(cli('list', '--json'));
    if (
      afterSameId.length !== 3 ||
      !afterSameId.some(
        (row) => row.id === 'original' && row.target.path.endsWith('live.pdf'),
      )
    ) {
      throw new Error(
        'Expected reopening with the same --id to replace its existing window document',
      );
    }
    cli('open', `${directory}/second.pdf`);
    const withUnnamed = JSON.parse(cli('list', '--json'));
    const unnamedRow = withUnnamed.find((row) =>
      row.target.path.endsWith('second.pdf'),
    );
    if (
      withUnnamed.length !== 4 ||
      !unnamedRow ||
      !/^secondpd-[0-9a-hjkmnpqrstvwxyz]{13}$/.test(unnamedRow.id)
    ) {
      throw new Error(
        'Expected unnamed open to create a deterministic hash-ID window',
      );
    }
    cli('open', `${directory}/second.pdf`);
    const afterRepeatUnnamed = JSON.parse(cli('list', '--json'));
    if (
      afterRepeatUnnamed.length !== 4 ||
      !afterRepeatUnnamed.some((row) => row.id === unnamedRow.id)
    ) {
      throw new Error(
        'Expected repeating an unnamed open to focus/reuse its deterministic hash-ID window',
      );
    }
    cli('close', '--id', unnamedRow.id);
    const rendered = JSON.parse(
      cli('inspect', '--id', 'replacement', '--wait', '--json'),
    );
    const inspected = JSON.parse(
      cli('inspect', '--id', 'replacement', '--json'),
    );
    if (
      !rendered.ready ||
      rendered.rendered_revision !== 1 ||
      inspected.rendered_revision !== rendered.rendered_revision ||
      inspected.rendered?.size?.width !== 48
    ) {
      throw new Error(
        'Expected inspection to return the rendered image revision',
      );
    }
    cli('annotate', '--id', 'replacement', '--rect', '1,1,8,8');
    copyFileSync(`${directory}/launch screenshot.png`, `${directory}/live.png`);
    const revisionDeadline = Date.now() + 10000;
    for (;;) {
      const state = JSON.parse(cli('inspect', '--id', 'replacement', '--json'));
      if (state.rendered_revision === 2) break;
      if (Date.now() >= revisionDeadline)
        throw new Error(
          'Inspection did not observe the second rendered revision',
        );
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    console.log(
      'Distinct --id opened an isolated window, same --id replaced its existing window, and replacement accepted an annotation.',
    );
    const addedComment = JSON.parse(
      cli(
        'comment',
        'add',
        '--id',
        'replacement',
        '--rect',
        '2,2,10,8',
        '--message',
        'Check CLI comment lifecycle',
        '--author',
        'user',
        '--json',
      ),
    );
    const awaited = JSON.parse(
      cli('comment', 'list', '--id', 'replacement', '--wait', '--json'),
    );
    if (awaited.length !== 1 || awaited[0].id !== 'c1') {
      throw new Error(
        'Expected oryc comment list --wait to return the user comment',
      );
    }
    if (addedComment.id !== 'c1' || addedComment.status !== 'open') {
      throw new Error('Expected oryc comment add to return open comment c1');
    }
    const inspectWithComment = JSON.parse(
      cli('inspect', '--id', 'replacement', '--json'),
    );
    if (inspectWithComment.open_comments !== 1) {
      throw new Error(
        `Expected inspect open_comments to equal 1, got ${inspectWithComment.open_comments}`,
      );
    }
    cli(
      'comment',
      'reply',
      '--id',
      'replacement',
      '--comment',
      'c1',
      '--message',
      'Agent reply recorded',
    );
    cli('comment', 'resolve', '--id', 'replacement', '--comment', 'c1');
    const resolvedComments = JSON.parse(
      cli(
        'comment',
        'list',
        '--id',
        'replacement',
        '--status',
        'resolved',
        '--json',
      ),
    );
    if (
      resolvedComments.length !== 1 ||
      resolvedComments[0].replies.length !== 1
    ) {
      throw new Error('Expected resolved comment thread with 1 reply');
    }
    cli('comment', 'reopen', '--id', 'replacement', '--comment', 'c1');
    cli('comment', 'delete', '--id', 'replacement', '--comment', 'c1');
    const inspectAfterDelete = JSON.parse(
      cli('inspect', '--id', 'replacement', '--json'),
    );
    if (inspectAfterDelete.open_comments !== 0) {
      throw new Error(
        `Expected inspect open_comments to return to 0, got ${inspectAfterDelete.open_comments}`,
      );
    }
    console.log(
      'Verified CLI comment add, inspect count, reply, resolve, reopen, and delete.',
    );
    cli('focus', '--id', 'screenshot');
    cli('close', '--id', 'screenshot');
    const closeDeadline = Date.now() + 10000;
    for (;;) {
      const remaining = JSON.parse(cli('list', '--json'));
      if (
        remaining.length === 2 &&
        !remaining.some((row) => row.id === 'screenshot')
      )
        break;
      if (Date.now() >= closeDeadline)
        throw new Error('Closing the named window did not retire its ID');
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    console.log(
      'Focused and closed the named window without closing its sibling.',
    );
    for (const badArgs of [
      ['open', '--new-window', `${directory}/second.pdf`],
      ['open', '--id', 'missing-path'],
    ]) {
      let rejected = false;
      try {
        cli(...badArgs);
      } catch {
        rejected = true;
      }
      if (!rejected) {
        throw new Error(
          `Expected CLI to reject invalid invocation: ${badArgs.join(' ')}`,
        );
      }
    }
    cli('open', '--id', 'pending', `${directory}/pending.png`);
    try {
      cli('inspect', '--id', 'pending', '--wait', '--timeout', '1');
      throw new Error('Wait succeeded before a preview rendered');
    } catch (error) {
      if (
        !String(error).includes(
          'Timed out waiting for Oryc to render the document',
        )
      )
        throw error;
    }
    for (const id of ['original', 'replacement', 'pending']) {
      cli('close', '--id', id);
    }
    const oneshotPdf = `${directory}/cli-oneshot.pdf`;
    cli('export', `${directory}/docs/report.md`, '-o', oneshotPdf);
    const oneshotBytes = readFileSync(oneshotPdf);
    if (
      oneshotBytes.length <= 1000 ||
      !oneshotBytes.subarray(0, 5).equals(Buffer.from('%PDF-'))
    ) {
      throw new Error('Expected one-shot oryc export to write a valid PDF');
    }
    cli('open', '--id', 'md-export', `${directory}/docs/report.md`);
    const byIdPdf = `${directory}/cli-by-id.pdf`;
    cli('export', '--id', 'md-export', '-o', byIdPdf);
    const byIdBytes = readFileSync(byIdPdf);
    if (
      byIdBytes.length <= 1000 ||
      !byIdBytes.subarray(0, 5).equals(Buffer.from('%PDF-'))
    ) {
      throw new Error('Expected oryc export --id to write a valid PDF');
    }
    cli('close', '--id', 'md-export');
    console.log(
      'Verified CLI Markdown PDF export (one-shot headless and --id).',
    );
    if (JSON.parse(cli('bridge', 'status', '--json')).running)
      throw new Error('Expected no bridge while it has no hosts');
    cli('bridge', 'add', 'bridge.invalid');
    if (!JSON.parse(cli('bridge', 'status', '--json')).running)
      throw new Error('Expected adding a host to start the bridge');
    cli('bridge', 'remove', 'bridge.invalid');
    if (isWindows) {
      cli('bridge', 'add', 'wsl-sample', '--wsl', 'Ubuntu');
      const bridgeListOut = cli('bridge', 'list');
      if (!bridgeListOut.includes('wsl-sample [wsl:Ubuntu]')) {
        throw new Error(
          `Expected wsl:Ubuntu entry in bridge list, got: ${bridgeListOut}`,
        );
      }
      cli('bridge', 'remove', 'wsl-sample');
      cli('bridge', 'add', 'wsl-missing', '--wsl', 'NoSuchDistro');
      let missingDistroErr = '';
      try {
        cli('bridge', 'reconnect', 'wsl-missing');
      } catch (error) {
        missingDistroErr = String(error);
      }
      if (!missingDistroErr || missingDistroErr.includes('\u0000')) {
        throw new Error(
          `Expected readable error for missing WSL distro, got: ${missingDistroErr}`,
        );
      }
      cli('bridge', 'remove', 'wsl-missing');
    } else {
      cli('bridge', 'add', 'openssh-sample', '--openssh');
      const bridgeListOut = cli('bridge', 'list');
      if (!bridgeListOut.includes('openssh-sample [openssh]')) {
        throw new Error(
          `Expected openssh entry in bridge list, got: ${bridgeListOut}`,
        );
      }
      cli('bridge', 'remove', 'openssh-sample');
      let wslErr = '';
      try {
        cli('bridge', 'add', 'bad-wsl', '--wsl');
      } catch (error) {
        wslErr = String(error);
      }
      if (!wslErr.includes('--openssh')) {
        throw new Error(
          `Expected --wsl rejection mentioning --openssh, got: ${wslErr}`,
        );
      }
    }
    console.log(
      'Inspected rendered revisions and verified the readiness timeout.',
    );
  }
} finally {
  await quit();
  // Only a build instrumented with ORYC_UI_COVERAGE leaves anything here.
  writeInterfaceCoverage(
    `${directory}/coverage`,
    `${directory}/interface.lcov`,
  );
}
if (!report.passed) process.exit(1);
