# Development tooling and CI

Use Node 24 (also recorded in `.node-version`), pnpm 10.19.0 from `packageManager`,
and the Rust version and Rustfmt/Clippy components pinned in `rust-toolchain.toml`.
Commit the root Cargo and pnpm lockfiles. Installs in CI use frozen lockfiles;
generated lockfiles are not rewritten by Prettier.

## Local commands

| Command                                   | Purpose                                                                                              |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `pnpm format`                             | Apply Prettier to supported source, config, and documentation files                                  |
| `pnpm format:check`                       | Check formatting without changing files                                                              |
| `pnpm lint` / `pnpm lint:fix`             | ESLint for production Svelte/TypeScript and Node helpers                                             |
| `pnpm syncpack:check`                     | Check that `package.json` files are sorted and agree on versions                                     |
| `pnpm knip`                               | Find unused files, dependencies and exports                                                          |
| `pnpm cargo:order`                        | Check that Cargo dependencies are in alphabetical order                                              |
| `pnpm version:check`                      | Check that versioned files agree with the released version                                           |
| `pnpm design-tokens:generate`             | Rewrite the color files from `design-tokens.jsonc`                                                   |
| `pnpm design-tokens:check`                | Check those files are current and no stylesheet or Rust file types its own color                     |
| `pnpm check`                              | Svelte/TypeScript diagnostics                                                                        |
| `pnpm rust:fmt`                           | Rustfmt check across the production Rust workspace                                                   |
| `pnpm test`                               | Locked core Rust unit/integration tests; no SSH host required                                        |
| `pnpm test:citations`                     | Local PDF citation extraction and lifecycle regression tests; requires Python and no network         |
| `pnpm website:dev` / `pnpm website:build` | Preview or build the website                                                                         |
| `pnpm validate`                           | All of the fast checks above                                                                         |
| `pnpm build`                              | Build the desktop app, command line and embedded frontend                                            |
| `pnpm rust:lint`                          | Clippy across all workspace targets/features, denying warnings; build frontend/launcher assets first |
| `pnpm e2e`                                | Build and exercise the actual WebView2 app with local fixture PDFs                                   |
| `pnpm media`                              | Retake every picture below (Windows, with Chrome installed)                                          |
| `pnpm media:screenshots`                  | Retake the website and README screenshots                                                            |
| `pnpm media:store`                        | Make the Microsoft Store screenshots, captions, icon and hero art in `target/media/store`            |

`.editorconfig` and `.gitattributes` establish UTF-8, LF line endings, and normal
indentation across platforms. Executables, generated PDF.js assets, build outputs,
and test data stay out of commits.

## Website

`typescript/website/` is an [Astro](https://astro.build) site. It publishes `usage.md`,
`agents.md`, `ssh-support-matrix.md`, `security.md` and `privacy.md` from this folder, so
edit those files here. The privacy policy is at `/privacy/`, the address the Store
listing gives, so keep it there. The website workflow deploys to GitHub Pages when `typescript/website/`,
`docs/`, `brand/` or `design-tokens.jsonc` changes on `main`. It is skipped while the
repository is private.

Its screenshots, and the one in the README, come from `pnpm media:screenshots`. It
overwrites the images, so check them before committing.

## Pictures

The scripts in `tools/media/` draw demo files with made-up data, open them in a debug
build with a throwaway profile under `.verification/`, add the comments and capture the
windows. They wait for what a picture should show and stop if it does not appear, so a
renamed button or a broken feature fails instead of ending up in a picture. CI makes
the Store pictures on every pull request to keep the scripts working. Set `CHROME_PATH`
if Chrome is not in its usual folder.

Each Store screenshot has a label above the app. Microsoft asks for no marketing messages
or added logos on screenshots, so a label only says what the picture shows. Leave the
labels out with `pnpm media:store --plain`.

## Colors

Every color of the app and the website is written once, in `design-tokens.jsonc`,
as is the contrast of night mode.
Shared colors are under `palette`, and each side names what it uses them for. A
token takes one value, or a `dark` and a `light` one, and `$print` where printing
needs another. Comments in the file say what the less obvious ones are for.

The app's tokens come in three parts: the colors a theme chooses, the ones that are
the same in every theme, and tints computed from either as `{app.name}` with an
`$alpha`.

After editing it, run `pnpm design-tokens:generate`. That writes a `tokens.css` and a
`tokens.ts` for the app and for the website, and the window colors in `index.html`,
`tauri.conf.json` and the desktop crate's `colors.rs`. Commit the results. The SVG and icon files in `brand/` are
artwork and keep their own colors.

## Lefthook

Root installation runs `prepare`, installing hooks when Git is available. CI and
`LEFTHOOK=0` skip installation. `pnpm hooks:install` explicitly reinstalls them.

- **Pre-commit:** read added/modified staged blobs directly from Git; run Prettier
  and applicable ESLint rules against those contents. For production Rust changes,
  also run workspace Rustfmt. Files with spaces are passed as structured process
  arguments. No automatic rewriting, `git add`, or partial-staging surprises.
- **Pre-push:** run `pnpm validate` over the worktree. Desktop compilation and GUI
  tests stay in CI rather than making every local push rebuild the application.

Run `pnpm lefthook run pre-commit` to diagnose the staged checks. Fix any reported
issues, deliberately re-stage the intended changes, and retry. CI repeats the
checks so local hook installation is not the sole enforcement mechanism.

## Commits, pull requests and releases

Start every commit message with a Conventional Commit type, as in
`feat(markdown): add reading width toggle`. CI checks the commits of a pull
request with `tools/check-commit-msg.mjs`, ignoring merge commits.

Leave the type out of pull request titles, as in `Add a reading width toggle`.
GitHub copies the title into the merge commit's message, and release-please reads
a typed title there as a second commit, so the change would appear twice in the
changelog. CI enforces this with `tools/check-pr-title.mjs`, exempting
`release-please` release pull requests. If that check fails, correct the title and
choose **Re-run failed jobs**; the skipped jobs then run too.

### Write for the changelog

Each `feat`, `fix`, `perf` or `revert` commit becomes a line in the changelog, word for
word. We use merge commits, so release-please cannot correct that line later from the
pull request. Get it right before merging:

1. Say what changed for the person using Oryc, not how the code changed. Write
   `fix(bridge): stop "oryc bridge stop" from reporting a false error`, not
   `fix(bridge): ignore the denied read while the bridge file is deleted`.
2. Use `fix` only for a bug that was in a release. Work on something not released yet
   is part of its `feat`, or a `refactor`.
3. Make one such commit for each change people would notice. Use `refactor`, `test`,
   `docs`, `build`, `ci` or `chore` for the rest, which the changelog leaves out.
4. Tidy the commits on your branch before it is merged, so that a correction to your
   own work does not get its own line.

Mark a breaking change with `!` after the type, and say in a `BREAKING CHANGE:` footer
what people have to do. release-please's own guide covers
[the format](https://github.com/googleapis/release-please#how-should-i-write-my-commits),
but ignore its advice to squash.

### Releases

release-please reads the commits on `main` and keeps one release pull request
open with the next version and its changelog. Merging that pull request creates
the tag and the GitHub Release, and then builds and attaches the installer. Do not
edit the version files or `CHANGELOG.md` by hand.

CI does not start by itself on the release pull request, because a workflow opened
it. Open the pull request and choose **Approve workflows to run**, again after each
time release-please updates it.

## Names and versions

| Item          | Form                                                          |
| ------------- | ------------------------------------------------------------- |
| Version       | `X.Y.Z`, the same for the app, command line and Herdr plugin  |
| Tag and title | `vX.Y.Z`                                                      |
| Release files | `Oryc-<os>-<arch>` plus `-setup` for an installer, no version |
| Checksums     | The file's name plus `.sha256`                                |
| Release notes | `.github/release-install.md`, then the changelog              |

release-please sets the version in every file listed under `extra-files` in
`release-please-config.json`, and `pnpm version:check` fails if one differs. Add
any new versioned file to that list. Do not rename a published release file: the
package managers record its address.

## Package managers

Each release carries the Windows installer, portable zip and Store package, the macOS
Apple Silicon and Intel disk images, the Linux `.deb`, and their checksums. The release workflow then
publishes to these:

| Manager    | Uses      | Needs                                                                                  |
| ---------- | --------- | -------------------------------------------------------------------------------------- |
| winget     | Installer | `WINGET_TOKEN` secret: a classic token with `public_repo`                              |
| Chocolatey | Installer | `CHOCOLATEY_API_KEY` secret                                                            |
| Scoop      | Zip       | Nothing here. [izzet/scoop-bucket](https://github.com/izzet/scoop-bucket) polls GitHub |
| Homebrew   | DMGs      | `HOMEBREW_TAP_TOKEN` secret with push access to `izzet/homebrew-tap`                   |

A job whose secret is missing passes with a warning. After adding the secret, re-run
that job from the release's workflow run.

`tools/smoke-deb.sh` installs the `.deb` on bare Ubuntu 24.04 and Debian 13
containers and checks that the app renders a PDF. CI runs it on every pull request,
and the release workflow runs it on the release build before uploading.

The winget job only updates a listed package. Submit the first version by hand with
`komac new Izzet.Oryc` and the installer's URL. New packages on winget and
Chocolatey are reviewed before they can be installed.

## Microsoft Store

`pnpm package:msix` packs the programs that `pnpm package` built into
`Oryc-windows-x64.msix`, using `packaging/msix/AppxManifest.xml.tmpl`, the icons in
`brand/` and the Windows SDK. Releases carry the package, and CI builds one from the
debug programs so a broken manifest fails a pull request.

Oryc is [in the Store](https://apps.microsoft.com/detail/9P8J3G1J5K0W), but each release
must be submitted by hand: download the package from the release and upload it in
Partner Center. The Store signs it, so it cannot be installed straight from GitHub.
The manifest's identity must match what Partner Center shows for the app, whose
Store ID is `9P8J3G1J5K0W`. The package version is the release version plus `.0`, and
each submission needs a higher one.

To try a build, turn on Developer Mode in Windows and register the unpacked
package:

```powershell
oryc bridge stop
pnpm package
pnpm package:msix
Add-AppxPackage -Register target\msix\package\AppxManifest.xml
# afterwards
Get-AppxPackage IzzetYildirim.Oryc | Remove-AppxPackage
```

The package and the installer's copy share `.oryc`, so run only one of their bridges
at a time.

The manifest does the installer's work, so change them together:

| Installer (`installer/hooks.nsh`) | Store package                         |
| --------------------------------- | ------------------------------------- |
| Adds `oryc` to `PATH`             | An app execution alias for `oryc.exe` |
| Adds Oryc to **Open with**        | File type associations                |

## GitHub Actions

The workflow runs on PRs, pushes to `main`, merge-queue groups, and manual dispatch.
It cancels superseded runs and uses read-only repository permissions. Action
references are pinned to reviewed commit SHAs; pnpm and Cargo caches reduce repeat
build time without turning pull-request caches into trusted main-branch caches.

The jobs run in three stages, from cheapest to most expensive, and a stage starts only
if the one before it passed:

1. **Commit messages and PR title:** only on pull requests.
2. **Quality and core tests.**
3. **The Windows, Linux and macOS builds**, at the same time.

**CI gate** comes last. What each job does:

- **Commit messages and PR title:** the rules under
  [Commits, pull requests and releases](#commits-pull-requests-and-releases).
- **Quality and core tests (Ubuntu):** formatting, ESLint, design tokens,
  Svelte/TypeScript, Rustfmt, frontend build, portable core tests, and Clippy on
  the CLI and bridge as built for Linux.
- **Windows build and GUI tests:** build the normal executables, run Clippy with
  all targets/features and warnings denied, run every Rust test in the workspace,
  then execute local-only WebView2 scenarios. Test reports are retained for seven
  days, even on failure when reports were produced.
- **Linux build and GUI tests:** build the desktop app, CLI and bridge, run
  Clippy with all targets/features and warnings denied, package the `.deb`, run
  every Rust test in the workspace, then execute local-only WebKitGTK scenarios
  on a virtual display.
- **macOS build and GUI tests:** build the macOS executables, run Clippy with all
  targets/features and warnings denied, run workspace Rust tests, then execute
  local-only WKWebView scenarios.
- **CI gate:** always evaluate all prerequisite results and succeed only when
  every check succeeded, so skipped builds fail it. Configure this stable name as the required main-branch check.

All GUI test jobs build with coverage instrumentation and upload a Rust report to
[Codecov](https://codecov.io/gh/izzet/oryc) that counts the Rust tests and the GUI
tests together. A process that is killed writes no coverage, so the GUI test runner
asks the app to quit instead.

The test builds also count which lines of the interface run, when
`ORYC_UI_COVERAGE=1`. Each window saves its counters once a second, and the runner
turns them into `.verification/e2e/interface.lcov`, uploaded under the `interface`
flag. This covers what the GUI tests reach; the Node tests are not counted.

No private hosts or VPN access, personal SSH credentials, signing keys, release publication,
or installer execution is part of PR CI. The explicit `--remote` experiment option
is never invoked by this workflow. The native GUI test build is not distributed
as a production artifact.

For local validation while an existing preview is running, set
`CARGO_TARGET_DIR` to a separate directory before `pnpm build` / `pnpm e2e`.
The helper scripts honor it so validation does not overwrite a running desktop
executable. The default remains `target/`.

Making `CI gate` a required check is a repository setting. The workflow cannot enforce it.
