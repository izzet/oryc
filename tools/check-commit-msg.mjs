import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const CONVENTIONAL =
  /^(feat|fix|perf|docs|style|refactor|test|build|ci|chore|revert)(\([a-z0-9._/, -]+\))?!?: \S/;
const GIT_GENERATED = /^(Merge |Revert ")/;

function isValidSubject(subject) {
  return CONVENTIONAL.test(subject) || GIT_GENERATED.test(subject);
}

function usageHint() {
  console.error(
    'Expected Conventional Commits format: <type>(<optional-scope>): <description>',
  );
  console.error(
    'Allowed types: feat, fix, perf, docs, style, refactor, test, build, ci, chore, revert',
  );
  console.error('Example: feat(markdown): add reading width toggle');
}

const args = process.argv.slice(2);
if (args[0] === '--range') {
  const [, base, head] = args;
  if (!base || !head) {
    console.error(
      'Usage: node tools/check-commit-msg.mjs --range <base> <head>',
    );
    process.exit(2);
  }
  const result = spawnSync(
    'git',
    ['log', '--no-merges', '--format=%H\t%s', `${base}..${head}`],
    { encoding: 'utf8' },
  );
  if (result.status !== 0) {
    console.error(result.stderr || 'Failed to read commit range');
    process.exit(result.status ?? 1);
  }
  const invalid = [];
  for (const line of result.stdout.split(/\r?\n/).filter(Boolean)) {
    const tab = line.indexOf('\t');
    const sha = line.slice(0, tab);
    const subject = line.slice(tab + 1);
    if (!isValidSubject(subject))
      invalid.push({ sha: sha.slice(0, 7), subject });
  }
  if (invalid.length) {
    console.error('Invalid commit message(s) in pull request:');
    for (const item of invalid) {
      console.error(`  ${item.sha}  ${item.subject}`);
    }
    usageHint();
    process.exit(1);
  }
} else if (args[0]) {
  const content = readFileSync(args[0], 'utf8');
  const subject = content
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find((line) => line && !line.startsWith('#'));
  if (!subject || !isValidSubject(subject)) {
    console.error(`Invalid commit message: ${subject ?? '(empty)'}`);
    usageHint();
    process.exit(1);
  }
} else {
  console.error(
    'Usage: node tools/check-commit-msg.mjs <message-file> | --range <base> <head>',
  );
  process.exit(2);
}
