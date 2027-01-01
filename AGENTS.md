# Working on Oryc

- Before you commit or open a pull request, read
  [Commits, pull requests and releases](docs/tooling.md#commits-pull-requests-and-releases).
  The titles of `feat` and `fix` commits are the changelog, so write them for the people
  who use Oryc.
- Pull request titles have no type prefix.
- Update a branch by rebasing it on `main`. Pull requests are merged with merge commits,
  never squashed.
- Run `pnpm validate` before you push.
- [Architecture](docs/architecture.md) explains how the parts fit together.
