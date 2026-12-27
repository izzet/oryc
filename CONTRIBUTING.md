# Contributing

Bug reports and small fixes are welcome. Please open an issue before starting a
larger change, so we can agree on the direction first.

## Report a bug

Include your Oryc version (`oryc --version`), your operating system, the kind of
file, and whether it was local or opened over SSH. Remove private hostnames,
paths and document contents first.

Report security problems [privately](SECURITY.md), not in an issue.

## Set up

You need Rust, Node.js 24, pnpm 10 and [just](https://just.systems). On Windows, also
install the Rust MSVC toolchain, the Visual Studio C++ build tools and WebView2.

```sh
git clone https://github.com/izzet/oryc.git
cd oryc
pnpm install --frozen-lockfile
pnpm dev
```

The desktop app builds on Windows today. The core library, interface checks and
website also work on macOS and Linux.

## Before you open a pull request

- Run `pnpm validate`.
- Start commit messages with a type, such as `fix(ssh): retry after a timeout`.
- Leave the type out of the pull request title.

[Tooling](docs/tooling.md) explains the checks and releases.
[Architecture](docs/architecture.md) explains how the parts fit together.
