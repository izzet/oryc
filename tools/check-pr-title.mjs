const CONVENTIONAL =
  /^(feat|fix|perf|docs|style|refactor|test|build|ci|chore|revert)(\([a-z0-9._/, -]+\))?!?: \S/;

const headRef = process.env.HEAD_REF ?? '';
if (headRef.startsWith('release-please--')) {
  process.exit(0);
}

const title = (process.argv[2] ?? process.env.PR_TITLE ?? '').trim();
if (!title) {
  console.error(
    'Usage: node tools/check-pr-title.mjs [title] (or set PR_TITLE)',
  );
  process.exit(2);
}

if (CONVENTIONAL.test(title)) {
  console.error(
    `Pull request title must not include a Conventional Commit prefix: ${title}`,
  );
  console.error(
    'GitHub copies the PR title into the merge commit body, causing release-please to duplicate changelog entries.',
  );
  console.error(
    'Use a plain title instead (e.g. "Add reading width toggle"). Commits keep their type prefixes.',
  );
  process.exit(1);
}
