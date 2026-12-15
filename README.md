<h1>
  <img src="rust/oryc-desktop/icons/oryc.png" width="80" height="80" alt="" />
  <br />
  Oryc
</h1>

A Windows viewer for local and SSH/SFTP PDFs, images, and Markdown, with live reload that
preserves the current view.

```powershell
oryc
oryc "C:\papers\main.pdf"
oryc iit-ares:/home/iyildirim/projects/sshpdf/main.pdf
oryc --remote iit-ares "/home/iyildirim/papers with spaces/main.pdf"
oryc devbox:/tmp/screenshot.png
oryc devbox:/project/docs/report.md --root /project
```

Every file opens in its own viewer window identified by `--id` or a deterministic hash of its path; reopening the same path focuses and updates that window. Bare `oryc` (or `oryc open`) and **Tasks → New window** open a blank Home window.

```powershell
oryc open "C:\papers\main.pdf"
oryc open "C:\scratch\screenshot.png"
oryc open --remote devbox /work/output/chart.png
```

`oryc.exe` is the console launcher.
Keep the launcher beside the graphical executable, `oryc-desktop.exe`.
Credentials and host-key decisions appear in the app. No remote daemon or filesystem mount is required.

PNG, JPEG, and WebP open at **1:1** when the whole image fits at actual size.
Larger images open in **Fit image** so the whole image is visible. Reopening an
image restores any saved zoom. Use **Ctrl+wheel** to zoom, **Space+drag**
to pan, **left-click** to pin a color, and **right-drag** to measure a region in
source pixels. Open **Inspector** to copy colors or the sample history, and
press **F11** for fullscreen.

Markdown has **Preview** and **Source** modes, with tables, highlighted fenced
code, and offline Mermaid diagrams. Inline PNG, JPEG, and WebP images load from
relative paths on the document's source. Use `--root` to allow sibling folders
inside a project, such as `../assets` from `docs/report.md`. Relative links to
supported files open in Oryc. HTTP and HTTPS links open in your browser when
clicked, and inline images from websites are skipped.

## Use Oryc with coding agents

Install the [Oryc skill](skills/oryc/SKILL.md) for your agent, then ask it to
“open the artifact you just generated in Oryc.” The agent needs access to a
Windows shell with Oryc installed to open the viewer directly.

```powershell
oryc open --id failed-payment "C:\scratch\failed.png"
oryc list
oryc ls --json
oryc annotate --id failed-payment --rect '120,80,300,160' --message 'Payment failed here'
oryc focus --id failed-payment
oryc close --id failed-payment
```

Each open document window has an Oryc ID: choose one with `open --id` or inspect
the generated path-hash ID with `list` (`ls`). IDs are case-sensitive and expire
when the window closes. Reopening the same `--id` replaces/reloads that window;
opening the same file with a distinct `--id` creates a separate window.

An annotation highlights one image region, PDF page or region, or Markdown
heading. Image rectangles use source pixels from the top-left. With `--page`,
rectangles use percentages of the unrotated PDF page from the top-left.
Markdown headings use exact visible text. A new highlight replaces the previous
one in that window and clears when a new revision renders.

```powershell
oryc annotate --id paper --page 4 --rect '10,20,40,15' --message 'Check this figure'
oryc annotate --id notes --heading 'Setup' --message 'Start here'
oryc annotate --id paper --clear
```

Use `show` to navigate using the same locations while keeping any existing
highlight in place.

```powershell
oryc show --id paper --page 4
oryc show --id notes --heading 'Setup'
oryc show --id failed-payment --rect '120,80,300,160'
```

`inspect` reports the current document status and its last rendered revision.
`wait --ready` waits for the first rendered preview. If a rebuild fails after
that, `inspect` reports the error alongside the previous rendered revision.

```powershell
oryc inspect --id paper --json
oryc wait --id paper --ready --timeout 30
```

`export` renders a Markdown file to PDF on Windows—either headlessly in one shot
or from an already-open Oryc window:

```powershell
oryc export docs/notes.md -o notes.pdf
oryc export --id notes -o notes.pdf
```

```powershell
npx skills add izzet/oryc --skill oryc -g
```

For Herdr running on Windows, install the **Open in Oryc** action:

```powershell
herdr plugin install izzet/oryc/integrations/herdr
```

Add this binding to your Herdr config, then reload the config:

```toml
[[keys.command]]
key = "prefix+o"
type = "plugin_action"
command = "oryc.open"
description = "Open in Oryc"
```

Select a full Windows path or an SSH target such as
`devbox:/work/output/chart.png` in the focused pane, then press `prefix+o`.
When the terminal renders a clickable Oryc artifact link, Ctrl-click it to
open the file with mouse capture enabled. This also works for output from an
SSH shell inside a Windows-hosted Herdr session. If the agent's interface
displays the path as plain text, use the selection binding.

To let a remote Linux/macOS machine call `oryc` directly (including inside
`herdr machine` or `herdr --remote` sessions) and show artifacts on your local
Windows desktop:

1. Install Oryc on Windows (`just install` or the NSIS installer). Setup installs
   `oryc-bridge.exe` beside `oryc.exe`, registers it to run silently at Windows
   logon, and starts it in the background. It automatically bridges enabled
   `herdr machine` entries and any SSH host aliases added with
   `oryc bridge add <alias>` (check state with `oryc bridge status`).
   - For hosts that use password/MFA auth, ProxyJump, or need persistent Linux
     `ControlMaster`/`ControlPersist` keepalives, register them with WSL
     transport via `oryc bridge add <alias> --wsl` (or `--wsl <distro>`), and
     when `oryc bridge status` reports `auth_needed`, run
     `oryc bridge auth <alias>` once to establish a persistent WSL master socket
     shared by both the bridge and Oryc's SFTP viewer.
2. Install the Herdr plugin on the remote host as well if you want `prefix+o`
   and Ctrl-click `oryc://` links inside remote Herdr sessions:

   ```sh
   herdr plugin install izzet/oryc/integrations/herdr
   ```

3. On the remote host, run `oryc open`, `oryc list`, `oryc inspect`,
   `oryc wait`, `oryc annotate`, `oryc show`, `oryc focus`, or `oryc close`
   normally (installed at `~/.local/bin/oryc`)—paths on that remote machine are
   mapped automatically to your SSH alias while Oryc fetches and watches the
   files over SFTP from Windows.

## Development on Windows

Install the Rust MSVC toolchain, Visual Studio C++ build tools, WebView2, Node.js,
pnpm and Windows OpenSSH. Python 3 is used for test fixtures. This development
machine uses Rust 1.98.1, Node 24.20.0 and pnpm 10.19.0.

From the repository root:

```powershell
pnpm install --frozen-lockfile
pnpm dev
```

Build the desktop app and companion launcher with embedded frontend assets:

```powershell
pnpm build
& .\target\debug\oryc.exe --help
& .\target\debug\oryc.exe iit-ares:/home/iyildirim/projects/sshpdf/fixture.pdf
```

The debug build puts the executables under `target/debug/`. It does not add
them to PATH. For the current terminal, optionally use:

```powershell
$env:PATH = "$PWD\target\debug;$env:PATH"
oryc --help
```

The launcher looks for the desktop executable beside itself. `ORYC_DESKTOP_PATH`
can select another desktop executable during development.

## Install on Windows

Run `just setup` after cloning, then use `just install` to build the release
installer and run it interactively. `just package` (or `pnpm package`) builds and
prints the installer path without running setup. Use `just` to see all recipes.

The installer adds Oryc to Start and puts `oryc.exe` on your user PATH.
Open a new terminal to run `oryc`. Restart Herdr if its panes still inherit the
old PATH. Uninstall through Windows Settings → Installed apps.

The installer also adds Oryc to File Explorer's **Open with** options for
PDF, Markdown, PNG, JPEG, and WebP. Windows keeps your current default apps.
Opening a file through Oryc's association focuses its existing window or opens a
new window for that file.

## Quality checks and Git hooks

`pnpm install` installs Lefthook in a Git checkout. Before a commit, it checks the
staged versions of supported files with Prettier/ESLint and checks Rust formatting
when Rust files change. It never rewrites files or stages unstaged edits. Before
a push, it runs the full fast validation suite.

```powershell
pnpm format          # apply formatting
pnpm lint:fix        # apply supported ESLint fixes
pnpm validate        # format + lint + types + Rustfmt + core tests
pnpm hooks:install   # reinstall hooks if necessary
```

CI runs these checks on PRs, plus Windows builds, Clippy with warnings denied, and
local-only WebView2 tests. `CI gate` is the aggregate merge check; failed, skipped,
or cancelled prerequisites cannot turn it green. See [tooling](docs/tooling.md).

## Built-app tests

```powershell
pnpm build
pnpm rust:lint
pnpm e2e
```

Built-app tests compile the explicit Cargo `e2e` feature and exercise the actual
Windows WebView2 app. They test rendering/text layers, retained page/zoom/scroll,
invalid-update fallback, the New window launch, and recent-file reopening.
Reports and temporary data are under `.verification/e2e/`. Normal builds disable
the fixture-writing and test-launch commands.

An optional, explicit test uses the authorized Ares experiment directory:

```powershell
pnpm e2e --remote
```

This overwrites only test fixtures under `/home/iyildirim/projects/sshpdf`, opens
one over native SFTP, then atomically replaces it with different content with the
same size and mtime to test forced verification. It does not require TeX. Do not
run this option against a host/directory you have not authorized for experiments.
Default tests make no personal remote connections.

## Current behavior

- Home with native local opening, SSH profiles/custom host, and removable recents.
- Continuous PDF.js viewer with selectable text, search, outline, navigation,
  zoom/fit, rotation and Original/Dark/Invert page modes.
- Local directory watching with polling fallback, remote metadata polling and
  periodic content verification, bounded transfers and immutable snapshots.
- Native SSH keys, Windows agent, password and keyboard-interactive support;
  asynchronous trust/credential prompts; no persisted secrets.
- SFTP browsing/direct paths and direct CLI/recent reopening.
- A Windows Jump List for reopening recent PDFs, images, and Markdown files.

Known limits include advanced OpenSSH routing/certificates/GSSAPI, modal focus and
accessibility polish, external PDF links (disabled), large-document benchmarks,
and full clean-machine validation. The real latexmk
workflow remains untested because TeX tools were absent on the experiment host.
See the [SSH matrix](docs/ssh-support-matrix.md) for supported versus tested paths.

See [architecture](docs/architecture.md), [UX flows](docs/ux.md),
[security boundaries](docs/security.md), and [verification](docs/verification.md).
The original experiments remain under `tools/`; they are not the production app.
